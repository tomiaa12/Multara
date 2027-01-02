use std::{
    cell::RefCell,
    collections::{hash_map::Entry, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::{Child, ChildStdin},
    sync::{atomic::AtomicBool, mpsc::Sender, Arc, Mutex, MutexGuard},
    time::Duration,
};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use tauri::{AppHandle, Manager};

pub struct ActiveRun {
    pub child: Arc<Mutex<Child>>,
    /// `spawn_run` 线程还在。线程退出（包括 panic）后变为 false，轮询线程负责收尸。
    pub supervisor_alive: Arc<AtomicBool>,
    pub session_id: String,
    pub agent_id: String,
    pub provider: String,
    pub stdin: Arc<Mutex<Option<ChildStdin>>>,
    pub permissions: Arc<Mutex<HashMap<String, Sender<String>>>>,
}

pub struct AppState {
    pub db: Mutex<Connection>,
    pub active_runs: Mutex<HashMap<String, ActiveRun>>,
    pub project_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

pub fn open(app: &AppHandle) -> Result<AppState, String> {
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&data_dir).map_err(|error| error.to_string())?;
    crate::diag::init(&data_dir);
    let path: PathBuf = data_dir.join("multara.sqlite3");
    let connection = open_file(&path)?;
    recover_interrupted_runs(&connection).map_err(|error| error.to_string())?;
    Ok(AppState {
        db: Mutex::new(connection),
        active_runs: Mutex::new(HashMap::new()),
        project_locks: Mutex::new(HashMap::new()),
    })
}

pub fn open_file(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open(path).map_err(|error| error.to_string())?;
    apply_pragmas(&connection).map_err(|error| error.to_string())?;
    migrate(&connection).map_err(|error| error.to_string())?;
    seed(&connection).map_err(|error| error.to_string())?;
    // 0x10002：长连接在打开时只分析确实缺统计信息的表，代价有上限。
    let _ = connection.execute_batch("PRAGMA optimize=0x10002;");
    Ok(connection)
}

/// CLI 用：库已由应用迁移到当前版本时不再 migrate / seed；版本落后才走完整打开。
pub fn open_file_light(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open(path).map_err(|error| error.to_string())?;
    apply_pragmas(&connection).map_err(|error| error.to_string())?;
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|error| error.to_string())?;
    if version >= SCHEMA_VERSION {
        return Ok(connection);
    }
    drop(connection);
    open_file(path)
}

/// 每次给 `migrate` 加了结构变化都要加一，否则 CLI 的轻量打开会跳过新迁移。
const SCHEMA_VERSION: i64 = 12;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
/// 负数表示 KiB。
const CACHE_SIZE_KIB: i64 = 16 * 1024;
const JOURNAL_SIZE_LIMIT_BYTES: i64 = 64 * 1024 * 1024;

fn apply_pragmas(db: &Connection) -> rusqlite::Result<()> {
    db.busy_timeout(BUSY_TIMEOUT)?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.pragma_update(None, "cache_size", -CACHE_SIZE_KIB)?;
    db.pragma_update(None, "temp_store", "MEMORY")?;
    db.pragma_update(None, "journal_size_limit", JOURNAL_SIZE_LIMIT_BYTES)?;
    db.pragma_update(None, "foreign_keys", "ON")?;
    Ok(())
}

/// 长时间运行时定期调用，让查询规划器的统计信息跟上数据增长。
pub fn optimize(db: &Connection) {
    let _ = db.execute_batch("PRAGMA optimize;");
}

impl AppState {
    #[track_caller]
    pub fn lock_db(&self) -> Result<MutexGuard<'_, Connection>, String> {
        crate::diag::lock_mutex(&self.db, "db")
    }
}

pub(crate) fn migrate(db: &Connection) -> rusqlite::Result<()> {
    let previous_version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    db.execute_batch(
        "
        PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS projects (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          note TEXT NOT NULL DEFAULT '',
          created_at TEXT NOT NULL,
          opened_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS project_memories (
          project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
          name TEXT NOT NULL,
          content TEXT NOT NULL,
          revision TEXT NOT NULL,
          PRIMARY KEY(project_id, name)
        );
        CREATE TABLE IF NOT EXISTS workspaces (
          id TEXT PRIMARY KEY,
          project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
          name TEXT NOT NULL,
          kind TEXT NOT NULL CHECK(kind IN ('git', 'folder')),
          source_path TEXT NOT NULL,
          work_path TEXT NOT NULL,
          branch TEXT,
          isolation_mode TEXT NOT NULL CHECK(isolation_mode IN ('worktree', 'copy', 'direct')),
          created_at TEXT NOT NULL,
          UNIQUE(project_id, work_path)
        );
        CREATE INDEX IF NOT EXISTS idx_workspaces_project ON workspaces(project_id);
        CREATE TABLE IF NOT EXISTS agents (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          avatar TEXT NOT NULL,
          description TEXT NOT NULL,
          instructions TEXT NOT NULL,
          runtime_id TEXT NOT NULL,
          model TEXT NOT NULL DEFAULT 'auto',
          max_concurrent_tasks INTEGER NOT NULL DEFAULT 1 CHECK(max_concurrent_tasks BETWEEN 1 AND 6),
          system_key TEXT
        );
        CREATE TABLE IF NOT EXISTS runtime_settings (
          runtime_id TEXT PRIMARY KEY,
          max_concurrent INTEGER NOT NULL CHECK(max_concurrent BETWEEN 1 AND 6)
        );
        CREATE TABLE IF NOT EXISTS custom_runtimes (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          command TEXT NOT NULL,
          args_json TEXT NOT NULL DEFAULT '[]'
        );
        CREATE TABLE IF NOT EXISTS agent_resources (
          agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
          resource_id TEXT NOT NULL,
          kind TEXT NOT NULL CHECK(kind IN ('skill', 'mcp')),
          PRIMARY KEY (agent_id, resource_id)
        );
        -- Miku 默认拥有全部 Skill / MCP。这里只记下用户后来关掉的，避免下次扫描又打开。
        CREATE TABLE IF NOT EXISTS miku_resource_off (
          resource_id TEXT PRIMARY KEY
        );
        CREATE TABLE IF NOT EXISTS squads (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          description TEXT NOT NULL,
          leader_agent_id TEXT NOT NULL REFERENCES agents(id),
          instructions TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS squad_members (
          squad_id TEXT NOT NULL REFERENCES squads(id) ON DELETE CASCADE,
          agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
          PRIMARY KEY (squad_id, agent_id)
        );
        CREATE TABLE IF NOT EXISTS chat_sessions (
          id TEXT PRIMARY KEY,
          project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
          title TEXT NOT NULL,
          target_type TEXT NOT NULL CHECK(target_type IN ('agent', 'squad')),
          target_id TEXT NOT NULL,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          default_mode TEXT NOT NULL DEFAULT 'auto'
        );
        CREATE TABLE IF NOT EXISTS tasks (
          id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL UNIQUE,
          title TEXT NOT NULL,
          description TEXT NOT NULL,
          agent_id TEXT NOT NULL,
          status TEXT NOT NULL CHECK(status IN (
            'backlog', 'todo', 'in_progress', 'done', 'blocked', 'cancelled'
          )),
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          default_mode TEXT NOT NULL DEFAULT 'auto'
        );
        CREATE TABLE IF NOT EXISTS messages (
          id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
          role TEXT NOT NULL,
          content TEXT NOT NULL,
          run_id TEXT,
          failure_reason TEXT,
          elapsed_ms INTEGER,
          message_kind TEXT NOT NULL DEFAULT 'message',
          quick_actions_json TEXT NOT NULL DEFAULT '[]',
          created_at TEXT NOT NULL,
          requested_mode TEXT
        );
        CREATE TABLE IF NOT EXISTS message_attachments (
          id TEXT PRIMARY KEY,
          message_id TEXT NOT NULL,
          session_id TEXT NOT NULL,
          name TEXT NOT NULL,
          path TEXT NOT NULL,
          mime_type TEXT NOT NULL,
          size INTEGER NOT NULL,
          created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS agent_runs (
          id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
          agent_id TEXT NOT NULL REFERENCES agents(id),
          runtime_id TEXT NOT NULL,
          parent_run_id TEXT REFERENCES agent_runs(id),
          assignment TEXT NOT NULL,
          status TEXT NOT NULL,
          created_at TEXT NOT NULL,
          started_at TEXT,
          completed_at TEXT
        );
        CREATE TABLE IF NOT EXISTS run_events (
          id TEXT PRIMARY KEY,
          run_id TEXT NOT NULL,
          session_id TEXT NOT NULL,
          seq INTEGER NOT NULL,
          event_type TEXT NOT NULL CHECK(event_type IN (
            'text', 'thinking', 'tool_use', 'tool_result', 'error', 'permission',
            'mode_change', 'plan', 'todo', 'agent_start', 'agent_end', 'plan_action'
          )),
          call_id TEXT,
          tool TEXT,
          content TEXT,
          input_json TEXT,
          output TEXT,
          created_at TEXT NOT NULL,
          UNIQUE(run_id, seq)
        );
        CREATE INDEX IF NOT EXISTS idx_run_events_run_seq ON run_events(run_id, seq);
        CREATE INDEX IF NOT EXISTS idx_run_events_session ON run_events(session_id, run_id, seq);
        CREATE INDEX IF NOT EXISTS idx_message_attachments_message ON message_attachments(message_id);
        CREATE TABLE IF NOT EXISTS canvases (
          id TEXT NOT NULL,
          scope TEXT NOT NULL,
          owner_id TEXT NOT NULL,
          dir TEXT NOT NULL,
          title TEXT NOT NULL,
          description TEXT NOT NULL DEFAULT '',
          manifest TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          PRIMARY KEY (scope, owner_id, id)
        );
        CREATE TABLE IF NOT EXISTS canvas_instances (
          instance_id TEXT NOT NULL,
          session_id TEXT NOT NULL,
          canvas_id TEXT NOT NULL,
          scope TEXT NOT NULL,
          owner_id TEXT NOT NULL,
          title TEXT NOT NULL,
          status TEXT NOT NULL DEFAULT '',
          input TEXT NOT NULL DEFAULT 'null',
          context TEXT,
          context_at TEXT,
          created_by_run TEXT,
          created_by_agent TEXT,
          visible INTEGER NOT NULL DEFAULT 1,
          pinned INTEGER NOT NULL DEFAULT 0,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          PRIMARY KEY (session_id, instance_id)
        );
        CREATE INDEX IF NOT EXISTS idx_canvas_instances_session ON canvas_instances(session_id);
        CREATE TABLE IF NOT EXISTS automations (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
          target_type TEXT NOT NULL CHECK(target_type IN ('agent', 'squad')),
          target_id TEXT NOT NULL,
          prompt TEXT NOT NULL,
          trigger_type TEXT NOT NULL CHECK(trigger_type IN ('manual', 'interval', 'event')),
          interval_minutes INTEGER,
          event_name TEXT,
          enabled INTEGER NOT NULL DEFAULT 1,
          last_run_at TEXT,
          created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS app_settings (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS ui_state (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS channel_installations (
          id TEXT PRIMARY KEY,
          channel_type TEXT NOT NULL,
          name TEXT NOT NULL,
          target_type TEXT NOT NULL CHECK(target_type IN ('agent', 'squad')),
          target_id TEXT NOT NULL,
          project_id TEXT,
          config_json TEXT NOT NULL DEFAULT '{}',
          secret_ref TEXT,
          enabled INTEGER NOT NULL DEFAULT 1,
          status TEXT NOT NULL DEFAULT 'disconnected',
          last_error TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS channel_allowed_users (
          installation_id TEXT NOT NULL,
          channel_user_id TEXT NOT NULL,
          display_name TEXT,
          role TEXT NOT NULL DEFAULT 'owner',
          created_at TEXT NOT NULL,
          target_type TEXT,
          target_id TEXT,
          PRIMARY KEY (installation_id, channel_user_id)
        );
        CREATE TABLE IF NOT EXISTS channel_groups (
          installation_id TEXT NOT NULL,
          chat_id TEXT NOT NULL,
          display_name TEXT,
          note TEXT,
          target_type TEXT,
          target_id TEXT,
          permissions_json TEXT,
          created_at TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          PRIMARY KEY (installation_id, chat_id)
        );
        CREATE TABLE IF NOT EXISTS channel_session_bindings (
          id TEXT PRIMARY KEY,
          installation_id TEXT NOT NULL,
          route_key TEXT NOT NULL,
          chat_id TEXT NOT NULL,
          chat_type TEXT NOT NULL,
          thread_id TEXT,
          session_id TEXT NOT NULL,
          retired_at TEXT,
          created_at TEXT NOT NULL
        );
        CREATE UNIQUE INDEX IF NOT EXISTS idx_channel_binding_active
          ON channel_session_bindings(installation_id, route_key) WHERE retired_at IS NULL;
        CREATE TABLE IF NOT EXISTS channel_inbound_dedup (
          installation_id TEXT NOT NULL,
          message_id TEXT NOT NULL,
          received_at TEXT NOT NULL,
          PRIMARY KEY (installation_id, message_id)
        );
        CREATE TABLE IF NOT EXISTS channel_run_deliveries (
          run_id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL,
          binding_id TEXT NOT NULL,
          installation_id TEXT NOT NULL,
          chat_id TEXT NOT NULL,
          chat_type TEXT NOT NULL,
          reply_to_message_id TEXT,
          thread_id TEXT,
          sender_id TEXT,
          typing_reaction_id TEXT,
          state TEXT NOT NULL DEFAULT 'pending',
          attempts INTEGER NOT NULL DEFAULT 0,
          last_error TEXT,
          created_at TEXT NOT NULL,
          delivered_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_channel_deliveries_session
          ON channel_run_deliveries(session_id, state);
        CREATE TABLE IF NOT EXISTS channel_outbound_messages (
          installation_id TEXT NOT NULL,
          message_id TEXT NOT NULL,
          run_id TEXT,
          kind TEXT NOT NULL,
          created_at TEXT NOT NULL,
          PRIMARY KEY (installation_id, message_id)
        );
        CREATE TABLE IF NOT EXISTS automation_triggers (
          id TEXT PRIMARY KEY,
          automation_id TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
          kind TEXT NOT NULL CHECK(kind IN ('schedule', 'webhook', 'api')),
          enabled INTEGER NOT NULL DEFAULT 1,
          cron_expression TEXT,
          timezone TEXT,
          next_run_at TEXT,
          last_fired_at TEXT,
          webhook_token TEXT UNIQUE,
          signing_secret TEXT,
          event_name TEXT,
          created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS automation_runs (
          id TEXT PRIMARY KEY,
          automation_id TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
          trigger_id TEXT REFERENCES automation_triggers(id) ON DELETE SET NULL,
          source TEXT NOT NULL CHECK(source IN ('schedule', 'manual', 'webhook', 'api')),
          status TEXT NOT NULL CHECK(status IN ('pending', 'running', 'skipped', 'completed', 'failed')),
          planned_at TEXT,
          triggered_at TEXT NOT NULL,
          completed_at TEXT,
          failure_reason TEXT,
          reason_code TEXT,
          trigger_payload TEXT,
          UNIQUE(trigger_id, planned_at)
        );
        CREATE TABLE IF NOT EXISTS webhook_deliveries (
          id TEXT PRIMARY KEY,
          trigger_id TEXT NOT NULL REFERENCES automation_triggers(id) ON DELETE CASCADE,
          dedupe_key TEXT NOT NULL,
          event TEXT,
          status TEXT NOT NULL CHECK(status IN ('queued', 'dispatched', 'rejected', 'ignored', 'failed')),
          automation_run_id TEXT REFERENCES automation_runs(id) ON DELETE SET NULL,
          reason_code TEXT,
          created_at TEXT NOT NULL,
          UNIQUE(trigger_id, dedupe_key)
        );
        CREATE INDEX IF NOT EXISTS idx_automation_runs_rule
          ON automation_runs(automation_id, triggered_at DESC);
        CREATE INDEX IF NOT EXISTS idx_automation_triggers_due
          ON automation_triggers(enabled, kind, next_run_at);
        CREATE TABLE IF NOT EXISTS agent_turns (
          id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL,
          seq INTEGER NOT NULL,
          user_message_id TEXT NOT NULL,
          status TEXT NOT NULL CHECK(status IN ('running', 'completed', 'failed', 'cancelled')),
          created_at TEXT NOT NULL,
          completed_at TEXT,
          UNIQUE(session_id, seq)
        );
        CREATE TABLE IF NOT EXISTS session_workspaces (
          session_id TEXT NOT NULL,
          workspace_id TEXT NOT NULL,
          source_workspace_id TEXT NOT NULL,
          PRIMARY KEY(session_id, workspace_id)
        );
        CREATE TABLE IF NOT EXISTS session_projects (
          session_id TEXT NOT NULL,
          project_id TEXT NOT NULL,
          sort_order INTEGER NOT NULL,
          PRIMARY KEY(session_id, project_id),
          UNIQUE(session_id, sort_order)
        );
        CREATE INDEX IF NOT EXISTS idx_session_projects_project
          ON session_projects(project_id, session_id);
        CREATE INDEX IF NOT EXISTS idx_turns_session ON agent_turns(session_id, seq);
        CREATE TABLE IF NOT EXISTS turn_file_snapshots (
          id TEXT NOT NULL PRIMARY KEY,
          message_id TEXT NOT NULL,
          session_id TEXT NOT NULL,
          workspace_id TEXT NOT NULL,
          file_path TEXT NOT NULL,
          content BLOB NOT NULL,
          content_hash TEXT NOT NULL,
          snapshot_at INTEGER NOT NULL,
          UNIQUE(message_id, workspace_id, file_path)
        );
        CREATE INDEX IF NOT EXISTS idx_tfs_session ON turn_file_snapshots(session_id, snapshot_at);
        CREATE INDEX IF NOT EXISTS idx_tfs_message ON turn_file_snapshots(message_id);
        CREATE INDEX IF NOT EXISTS idx_tfs_file ON turn_file_snapshots(workspace_id, file_path);
        CREATE TABLE IF NOT EXISTS diff_chunk_states (
          id TEXT NOT NULL PRIMARY KEY,
          message_id TEXT NOT NULL,
          session_id TEXT NOT NULL,
          workspace_id TEXT NOT NULL,
          file_path TEXT NOT NULL,
          chunk_key TEXT NOT NULL,
          status TEXT NOT NULL DEFAULT 'pending',
          updated_at INTEGER NOT NULL,
          UNIQUE(message_id, workspace_id, file_path, chunk_key)
        );
        CREATE INDEX IF NOT EXISTS idx_dcs_session ON diff_chunk_states(session_id);
        CREATE INDEX IF NOT EXISTS idx_dcs_message ON diff_chunk_states(message_id, workspace_id, file_path);
        CREATE TABLE IF NOT EXISTS file_review_baselines (
          workspace_id TEXT NOT NULL,
          file_path TEXT NOT NULL,
          content BLOB NOT NULL,
          updated_at INTEGER NOT NULL,
          absent INTEGER NOT NULL DEFAULT 0,
          PRIMARY KEY (workspace_id, file_path)
        );
        ",
    )?;
    let columns = ColumnCache::new(db);
    ensure_column(&columns, "channel_allowed_users", "note", "TEXT")?;
    // 按用户绑定智能体/小队：旧版目标挂在安装上，升级时把已有授权用户回填到用户行。
    let users_had_target = columns.load("channel_allowed_users")?.contains("target_id");
    ensure_column(&columns, "channel_allowed_users", "target_type", "TEXT")?;
    ensure_column(&columns, "channel_allowed_users", "target_id", "TEXT")?;
    ensure_column(
        &columns,
        "channel_allowed_users",
        "permissions_json",
        "TEXT",
    )?;
    if !users_had_target {
        db.execute_batch(
            "UPDATE channel_allowed_users
             SET target_type = (
                   SELECT target_type FROM channel_installations
                   WHERE id = channel_allowed_users.installation_id
                 ),
                 target_id = (
                   SELECT target_id FROM channel_installations
                   WHERE id = channel_allowed_users.installation_id
                 )
             WHERE IFNULL(target_id, '') = ''
               AND EXISTS (
                 SELECT 1 FROM channel_installations
                 WHERE id = channel_allowed_users.installation_id
                   AND IFNULL(target_id, '') != ''
               );",
        )?;
    }
    ensure_column(&columns, "agent_runs", "started_at", "TEXT")?;
    ensure_column(&columns, "agent_runs", "completed_at", "TEXT")?;
    ensure_column(
        &columns,
        "agent_runs",
        "input_tokens",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(
        &columns,
        "agent_runs",
        "output_tokens",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(
        &columns,
        "agent_runs",
        "cache_read_tokens",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(
        &columns,
        "agent_runs",
        "cache_write_tokens",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(
        &columns,
        "agent_runs",
        "cost_usd",
        "REAL NOT NULL DEFAULT 0",
    )?;
    ensure_column(&columns, "agent_runs", "usage_model", "TEXT")?;
    ensure_column(&columns, "messages", "run_id", "TEXT")?;
    ensure_column(&columns, "messages", "failure_reason", "TEXT")?;
    ensure_column(&columns, "messages", "elapsed_ms", "INTEGER")?;
    ensure_column(
        &columns,
        "messages",
        "message_kind",
        "TEXT NOT NULL DEFAULT 'message'",
    )?;
    ensure_column(
        &columns,
        "messages",
        "quick_actions_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )?;
    ensure_column(&columns, "run_events", "call_id", "TEXT")?;
    ensure_column(
        &columns,
        "file_review_baselines",
        "absent",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    // 归档时间；NULL 表示未归档。
    ensure_column(&columns, "projects", "archived_at", "TEXT")?;
    crate::merge_flow::migrate(db)?;
    crate::ops::cli_session::migrate(db)?;
    ensure_column(&columns, "workspaces", "session_id", "TEXT")?;
    ensure_column(&columns, "workspaces", "source_workspace_id", "TEXT")?;
    // 同一仓库的多个 Worktree 共用 source_path，唯一约束要落在检出目录上。
    migrate_workspace_checkout_key(db)?;
    // 远程访问：发起者主体（`device:<id>` / `channel:<installation>:<sender>`），NULL 表示本机。
    crate::remote::store::migrate(db)?;
    ensure_column(
        &columns,
        "remote_devices",
        "kind",
        "TEXT NOT NULL DEFAULT 'app'",
    )?;
    ensure_column(
        &columns,
        "remote_devices",
        "user_agent",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column(
        &columns,
        "remote_devices",
        "avatar",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column(&columns, "chat_sessions", "origin_principal", "TEXT")?;
    ensure_column(&columns, "agent_runs", "origin_principal", "TEXT")?;
    ensure_column(
        &columns,
        "agent_runs",
        "need_reply",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(&columns, "workspaces", "origin_principal", "TEXT")?;
    ensure_column(&columns, "messages", "turn_id", "TEXT")?;
    ensure_column(&columns, "messages", "agent_id", "TEXT")?;
    ensure_column(&columns, "messages", "audience_type", "TEXT")?;
    ensure_column(&columns, "messages", "audience_id", "TEXT")?;
    ensure_column(&columns, "messages", "target_type", "TEXT")?;
    ensure_column(&columns, "messages", "target_id", "TEXT")?;
    ensure_column(&columns, "messages", "source_type", "TEXT")?;
    ensure_column(&columns, "messages", "source_meta_json", "TEXT")?;
    ensure_column(&columns, "agent_runs", "turn_id", "TEXT")?;
    ensure_column(
        &columns,
        "agent_runs",
        "kind",
        "TEXT NOT NULL DEFAULT 'user'",
    )?;
    ensure_column(&columns, "agent_runs", "delegation_id", "TEXT")?;
    ensure_column(&columns, "agent_runs", "root_run_id", "TEXT")?;
    ensure_column(&columns, "agent_runs", "batch_id", "TEXT")?;
    db.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS delegations (
          id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL,
          turn_id TEXT,
          root_run_id TEXT NOT NULL,
          batch_id TEXT NOT NULL,
          parent_id TEXT,
          kind TEXT NOT NULL DEFAULT 'task',
          from_agent_id TEXT NOT NULL,
          to_agent_id TEXT,
          brief TEXT NOT NULL,
          after_id TEXT,
          status TEXT NOT NULL,
          result TEXT,
          delivered_run_id TEXT,
          participants TEXT,
          max_turns INTEGER,
          turns_used INTEGER NOT NULL DEFAULT 0,
          next_agent_id TEXT,
          created_at TEXT NOT NULL,
          finished_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_delegations_batch ON delegations(batch_id, status);
        CREATE TABLE IF NOT EXISTS message_mentions (
          message_id TEXT NOT NULL,
          kind TEXT NOT NULL,
          target_id TEXT NOT NULL,
          intent TEXT NOT NULL DEFAULT 'auto',
          outcome TEXT,
          reason TEXT,
          PRIMARY KEY (message_id, kind, target_id)
        );
        ",
    )?;
    db.execute(
        "UPDATE agent_runs SET root_run_id=id WHERE root_run_id IS NULL OR root_run_id=''",
        [],
    )?;
    db.execute(
        "UPDATE agent_runs SET batch_id=id WHERE batch_id IS NULL OR batch_id=''",
        [],
    )?;
    if previous_version < 10 {
        // 旧派活链无法迁到新模型：未结束的旧 run 直接取消，历史消息仍可显示。
        db.execute(
            "UPDATE agent_runs SET status='cancelled', completed_at=COALESCE(completed_at, created_at)
             WHERE status IN ('queued', 'running')",
            [],
        )?;
    }
    ensure_column(
        &columns,
        "chat_sessions",
        "project_id",
        "TEXT REFERENCES projects(id) ON DELETE CASCADE",
    )?;
    ensure_column(&columns, "agents", "system_key", "TEXT")?;
    ensure_column(
        &columns,
        "squads",
        "instructions",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "provider",
        "TEXT NOT NULL DEFAULT 'custom'",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "protocol",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "api_url",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "api_key",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "models_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "env_json",
        "TEXT NOT NULL DEFAULT '{}'",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "kind",
        "TEXT NOT NULL DEFAULT 'profile'",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "description",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "wire_api",
        "TEXT NOT NULL DEFAULT 'responses'",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "api_format",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "key_style",
        "TEXT NOT NULL DEFAULT 'bearer'",
    )?;
    ensure_column(
        &columns,
        "custom_runtimes",
        "gateway_options_json",
        "TEXT NOT NULL DEFAULT '{}'",
    )?;
    db.execute(
        "UPDATE custom_runtimes
         SET api_format = CASE provider
           WHEN 'claude' THEN 'anthropic'
           WHEN 'codex' THEN CASE WHEN wire_api = 'chat' THEN 'chat' ELSE 'responses' END
           WHEN 'gemini' THEN 'gemini'
           ELSE 'chat'
         END
         WHERE TRIM(api_format) = ''",
        [],
    )?;
    db.execute(
        "UPDATE custom_runtimes
         SET kind = 'gateway'
         WHERE kind = 'profile' AND (TRIM(api_url) != '' OR TRIM(api_key) != '')",
        [],
    )?;
    db.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_agents_system_key
         ON agents(system_key) WHERE system_key IS NOT NULL;",
    )?;
    db.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS session_runtime_chats (
          session_id TEXT NOT NULL,
          agent_id TEXT NOT NULL,
          runtime_id TEXT NOT NULL,
          conversation_id TEXT NOT NULL,
          updated_at TEXT NOT NULL,
          PRIMARY KEY (session_id, agent_id, runtime_id)
        );
        ",
    )?;
    db.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS inbox_items (
          id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL UNIQUE,
          project_id TEXT,
          task_id TEXT,
          title TEXT NOT NULL,
          preview TEXT NOT NULL,
          status TEXT NOT NULL,
          read INTEGER NOT NULL DEFAULT 0,
          read_message_id TEXT,
          created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS message_feishu_recipients (
          message_id TEXT NOT NULL,
          position INTEGER NOT NULL,
          installation_id TEXT NOT NULL,
          open_id TEXT NOT NULL,
          label TEXT NOT NULL,
          PRIMARY KEY (message_id, position)
        );
        CREATE TABLE IF NOT EXISTS feishu_send_allowances (
          root_run_id TEXT NOT NULL,
          handle TEXT NOT NULL,
          installation_id TEXT NOT NULL,
          open_id TEXT NOT NULL,
          label TEXT NOT NULL,
          PRIMARY KEY (root_run_id, handle)
        );
        CREATE TABLE IF NOT EXISTS feishu_sends (
          id TEXT PRIMARY KEY,
          root_run_id TEXT NOT NULL,
          actor_run_id TEXT NOT NULL,
          seq INTEGER NOT NULL,
          handle TEXT NOT NULL,
          installation_id TEXT NOT NULL,
          open_id TEXT NOT NULL,
          label TEXT NOT NULL,
          body TEXT NOT NULL,
          status TEXT NOT NULL CHECK(status IN ('sent', 'failed')),
          error TEXT,
          feishu_message_id TEXT,
          chat_id TEXT,
          inbox_session_id TEXT,
          created_at TEXT NOT NULL,
          UNIQUE(root_run_id, seq)
        );
        CREATE INDEX IF NOT EXISTS idx_feishu_sends_actor ON feishu_sends(actor_run_id);
        CREATE INDEX IF NOT EXISTS idx_feishu_sends_handle ON feishu_sends(root_run_id, handle, status);
        ",
    )?;
    ensure_column(&columns, "inbox_items", "read_message_id", "TEXT")?;
    ensure_column(&columns, "inbox_items", "archived_at", "TEXT")?;
    ensure_column(&columns, "run_events", "parent_call_id", "TEXT")?;
    ensure_column(&columns, "run_events", "status", "TEXT")?;
    // MCP Apps：工具的原始 CallToolResult（方案 §7.2）
    ensure_column(&columns, "run_events", "output_json", "TEXT")?;
    ensure_column(&columns, "messages", "feedback", "TEXT")?;
    ensure_column(&columns, "messages", "requested_mode", "TEXT")?;
    ensure_column(&columns, "agent_runs", "model_override", "TEXT")?;
    ensure_column(&columns, "agent_runs", "mode", "TEXT")?;
    ensure_column(&columns, "agent_runs", "effort", "TEXT")?;
    ensure_column(&columns, "chat_sessions", "compact_summary", "TEXT")?;
    ensure_column(&columns, "chat_sessions", "compact_message_id", "TEXT")?;
    ensure_column(
        &columns,
        "chat_sessions",
        "default_mode",
        "TEXT NOT NULL DEFAULT 'auto'",
    )?;
    migrate_task_statuses(db)?;
    ensure_column(&columns, "tasks", "parent_task_id", "TEXT")?;
    ensure_column(&columns, "tasks", "archived_at", "TEXT")?;
    ensure_column(
        &columns,
        "tasks",
        "labels_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )?;
    ensure_column(
        &columns,
        "tasks",
        "default_mode",
        "TEXT NOT NULL DEFAULT 'auto'",
    )?;
    ensure_column(&columns, "tasks", "result_run_id", "TEXT")?;
    ensure_column(&columns, "tasks", "result_kind", "TEXT")?;
    ensure_column(
        &columns,
        "tasks",
        "result_reason",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    ensure_column(
        &columns,
        "tasks",
        "changed_file_count",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(
        &columns,
        "tasks",
        "changed_files_json",
        "TEXT NOT NULL DEFAULT '[]'",
    )?;
    ensure_column(&columns, "tasks", "review", "TEXT")?;
    migrate_task_work_unit(db)?;
    // 普通会话（无 task）里派出的子任务：记录来源会话/负责人，任务收口后据此桥接回复并唤醒。
    ensure_column(&columns, "tasks", "origin_session_id", "TEXT")?;
    ensure_column(&columns, "tasks", "origin_agent_id", "TEXT")?;
    ensure_column(&columns, "tasks", "followup_reported_at", "TEXT")?;
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_tasks_origin
           ON tasks(origin_session_id, origin_agent_id, status);
         UPDATE tasks SET followup_reported_at=updated_at
           WHERE parent_task_id IS NOT NULL AND parent_task_id != ''
             AND status IN ('done', 'cancelled')
             AND followup_reported_at IS NULL;",
    )?;
    // 每次运行实际执行的命令行与完整 prompt，供会话原始数据查看器回看；旧运行没有记录时为 NULL。
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS run_invocations (
          run_id TEXT PRIMARY KEY REFERENCES agent_runs(id) ON DELETE CASCADE,
          session_id TEXT NOT NULL,
          runtime_id TEXT NOT NULL,
          program TEXT NOT NULL,
          args_json TEXT NOT NULL DEFAULT '[]',
          cwd TEXT NOT NULL DEFAULT '',
          delivery TEXT NOT NULL DEFAULT 'arg',
          resume_id TEXT,
          user_message_id TEXT,
          prompt_text TEXT,
          prompt_chars INTEGER NOT NULL DEFAULT 0,
          prompt_truncated INTEGER NOT NULL DEFAULT 0,
          created_at TEXT NOT NULL
        );
         CREATE INDEX IF NOT EXISTS idx_run_invocations_session
           ON run_invocations(session_id, created_at);",
    )?;
    migrate_optional_automation_project(db)?;
    migrate_diff_chunk_keys(db)?;
    migrate_run_event_types(db)?;
    migrate_automation_workflow_target(db)?;
    crate::workflow::migrate(db)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS session_message_queue (
          id TEXT PRIMARY KEY,
          session_id TEXT NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
          position INTEGER NOT NULL,
          content TEXT NOT NULL,
          attachments_json TEXT NOT NULL DEFAULT '[]',
          requested_mode TEXT,
          priority INTEGER NOT NULL DEFAULT 0,
          immediate INTEGER NOT NULL DEFAULT 0,
          source_json TEXT,
          feishu_recipients_json TEXT,
          created_at TEXT NOT NULL
        );
         CREATE INDEX IF NOT EXISTS idx_session_message_queue_session
           ON session_message_queue(session_id, position);
         CREATE INDEX IF NOT EXISTS idx_messages_session_created ON messages(session_id, created_at);
         CREATE INDEX IF NOT EXISTS idx_messages_run ON messages(run_id);
         CREATE INDEX IF NOT EXISTS idx_agent_runs_session ON agent_runs(session_id);
         CREATE INDEX IF NOT EXISTS idx_agent_runs_status ON agent_runs(status);
         CREATE INDEX IF NOT EXISTS idx_agent_runs_agent_created ON agent_runs(agent_id, created_at);
         CREATE INDEX IF NOT EXISTS idx_agent_runs_turn ON agent_runs(turn_id);
         CREATE INDEX IF NOT EXISTS idx_turns_user_message ON agent_turns(user_message_id);
         CREATE INDEX IF NOT EXISTS idx_tasks_status_updated ON tasks(status, updated_at);
         CREATE INDEX IF NOT EXISTS idx_inbox_archived_created ON inbox_items(archived_at, created_at);
         CREATE INDEX IF NOT EXISTS idx_chat_sessions_updated_project
           ON chat_sessions(updated_at, project_id);
         CREATE TABLE IF NOT EXISTS extensions (
           id TEXT PRIMARY KEY,
           version TEXT NOT NULL,
           state TEXT NOT NULL,
           dir TEXT NOT NULL,
           enabled INTEGER NOT NULL DEFAULT 1,
           source_url TEXT,
           ref TEXT,
           resolved_commit TEXT,
           sha256 TEXT,
           pinned INTEGER NOT NULL DEFAULT 1,
           previous_dir TEXT,
           previous_version TEXT,
           granted_permissions_json TEXT NOT NULL DEFAULT '[]',
           disabled_items_json TEXT NOT NULL DEFAULT '[]',
           installed_at TEXT NOT NULL,
           updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS extension_overrides (
           ext_id TEXT NOT NULL,
           item_kind TEXT NOT NULL,
           item_id TEXT NOT NULL,
           patch_json TEXT NOT NULL,
           stale INTEGER NOT NULL DEFAULT 0,
           updated_at TEXT NOT NULL,
           PRIMARY KEY (ext_id, item_kind, item_id)
         );",
    )?;
    db.execute(
        "INSERT OR IGNORE INTO session_projects (session_id, project_id, sort_order)
         SELECT id, project_id, 0 FROM chat_sessions WHERE project_id IS NOT NULL",
        [],
    )?;
    drop_legacy_review_tables(db)?;
    backfill_file_review_baselines(db)?;
    crate::snapshot_db::cleanup_old_snapshots(db).ok();
    // 旧自动化只建了隐藏会话；补成任务和收件箱，重启后就能在看板里看到。
    crate::ops::automation::backfill_results(db).ok();
    db.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

/// Runs only when the desktop app starts. CLI connections must not call this:
/// it would mark a live run as failed while the agent process is still going.
pub(crate) fn recover_interrupted_runs(db: &Connection) -> rusqlite::Result<()> {
    let now = Utc::now().to_rfc3339();
    let interrupted: Vec<(String, String, String)> = {
        let mut statement = db.prepare(
            "SELECT id, session_id, COALESCE(agent_id, '') FROM agent_runs WHERE status = 'running'",
        )?;
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    // 启动时在 app_locale::set_current 之前执行，tr! 还拿不到语言，直接读设置
    let locale = crate::app_locale::from_db(db);
    let reason = crate::i18n::tr_in(locale, "Multara 退出时这次运行还没写完，已中断。");
    for (run_id, session_id, agent_id) in interrupted {
        // 先把已流式落库的 run_events 收成 messages，否则重启后任务详情只剩标题/描述。
        let text = salvage_run_text(db, &run_id).unwrap_or_default();
        let content = if text.trim().is_empty() {
            reason.clone()
        } else {
            text
        };
        let _ = db.execute(
            "INSERT INTO messages
             (id, session_id, role, content, run_id, agent_id, audience_type,
              failure_reason, message_kind, quick_actions_json, created_at)
             VALUES (?1, ?2, 'assistant', ?3, ?4, ?5, 'user', ?6, 'message', '[]', ?7)
             ON CONFLICT(id) DO UPDATE SET
               content=excluded.content,
               failure_reason=excluded.failure_reason",
            params![
                format!("run:{run_id}"),
                session_id,
                content,
                run_id,
                agent_id,
                reason,
                now
            ],
        );
        db.execute(
            "UPDATE agent_runs SET status='failed', completed_at=?1
             WHERE id=?2 AND status='running'",
            params![now, run_id],
        )?;
        let _ = crate::ops::delegation::on_run_finished(
            db,
            &run_id,
            "failed",
            &content,
            Some(&reason),
            &now,
        );
        let _ = crate::ops::task::sync_from_run(db, &session_id, "failed", &now);
    }
    db.execute(
        "UPDATE agent_runs SET status='failed', completed_at=?1
         WHERE status='queued' AND session_id LIKE 'automation-run:%'",
        [&now],
    )?;
    db.execute(
        "UPDATE automation_runs SET status='failed', completed_at=?1,
         reason_code='app_restarted', failure_reason=?2
         WHERE status IN ('pending', 'running')",
        params![now, crate::i18n::tr_in(locale, "Multara 在任务完成前退出")],
    )?;
    Ok(())
}

fn salvage_run_text(db: &Connection, run_id: &str) -> rusqlite::Result<String> {
    let mut statement = db.prepare(
        "SELECT content FROM run_events
         WHERE run_id=?1 AND event_type='text' AND content IS NOT NULL AND trim(content) != ''
         ORDER BY seq",
    )?;
    let parts = statement
        .query_map([run_id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // 流式 text 多为替换而非追加；拼起来会碎句重复，取最长一条更接近最终可见正文。
    Ok(parts
        .into_iter()
        .max_by_key(|text| text.chars().count())
        .unwrap_or_default())
}

/// 旧数据只有按消息存的快照。每个仍待审阅的文件取最早一份，作为跟文件走的 baseline。
fn backfill_file_review_baselines(db: &Connection) -> rusqlite::Result<()> {
    let count: i64 = db.query_row("SELECT COUNT(*) FROM file_review_baselines", [], |row| {
        row.get(0)
    })?;
    if count > 0 {
        return Ok(());
    }
    let Ok(rows) = crate::snapshot_db::load_active_snapshots(db) else {
        return Ok(());
    };
    for row in rows {
        if crate::snapshot_db::ensure_review_baseline(
            db,
            &row.workspace_id,
            &row.file_path,
            &row.content,
        )
        .is_err()
        {
            continue;
        }
    }
    Ok(())
}

fn drop_legacy_review_tables(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "DROP TABLE IF EXISTS turn_file_baselines;
         DROP TABLE IF EXISTS pending_tool_edits;
         DROP TABLE IF EXISTS review_bases;
         DROP TABLE IF EXISTS review_actions;
         DROP TABLE IF EXISTS checkpoint_snapshots;
         DROP TABLE IF EXISTS snapshot_entries;
         DROP TABLE IF EXISTS snapshots;
         DROP TABLE IF EXISTS content_objects;
         DROP TABLE IF EXISTS change_reviews;
         DROP TABLE IF EXISTS change_hunk_reviews;
         DROP TABLE IF EXISTS change_blocks;
         DROP TABLE IF EXISTS edit_operations;
         DROP TABLE IF EXISTS edit_sessions;
         DROP TABLE IF EXISTS checkpoints;
         DROP TABLE IF EXISTS checkpoint_git_commits;
         DROP TABLE IF EXISTS turn_file_changes;
         DELETE FROM app_settings WHERE key='reviewEngine';",
    )
}

fn migrate_diff_chunk_keys(db: &Connection) -> rusqlite::Result<()> {
    if !table_has_column(db, "diff_chunk_states", "chunk_index")? {
        return Ok(());
    }
    rebuild_in_transaction(
        db,
        "DROP TABLE IF EXISTS diff_chunk_states;
         CREATE TABLE diff_chunk_states (
           id TEXT NOT NULL PRIMARY KEY,
           message_id TEXT NOT NULL,
           session_id TEXT NOT NULL,
           workspace_id TEXT NOT NULL,
           file_path TEXT NOT NULL,
           chunk_key TEXT NOT NULL,
           status TEXT NOT NULL DEFAULT 'pending',
           updated_at INTEGER NOT NULL,
           UNIQUE(message_id, workspace_id, file_path, chunk_key)
         );
         CREATE INDEX IF NOT EXISTS idx_dcs_session ON diff_chunk_states(session_id);
         CREATE INDEX IF NOT EXISTS idx_dcs_message ON diff_chunk_states(message_id, workspace_id, file_path);",
    )
}

fn table_has_column(db: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut statement = db.prepare(&format!("PRAGMA table_info({table})"))?;
    let exists = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .iter()
        .any(|name| name == column);
    Ok(exists)
}

fn migrate_workspace_checkout_key(db: &Connection) -> rusqlite::Result<()> {
    let schema: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='workspaces'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if !schema
        .as_deref()
        .is_some_and(|sql| sql.contains("UNIQUE(project_id, source_path)"))
    {
        return Ok(());
    }
    rebuild_without_foreign_keys(
        db,
        "CREATE TABLE workspaces_checkout_key (
           id TEXT PRIMARY KEY,
           project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
           name TEXT NOT NULL,
           kind TEXT NOT NULL CHECK(kind IN ('git', 'folder')),
           source_path TEXT NOT NULL,
           work_path TEXT NOT NULL,
           branch TEXT,
           isolation_mode TEXT NOT NULL CHECK(isolation_mode IN ('worktree', 'copy', 'direct')),
           created_at TEXT NOT NULL,
           session_id TEXT,
           source_workspace_id TEXT,
           UNIQUE(project_id, work_path)
         );
         INSERT INTO workspaces_checkout_key
           (id, project_id, name, kind, source_path, work_path, branch, isolation_mode,
            created_at, session_id, source_workspace_id)
         SELECT id, project_id, name, kind, source_path, work_path, branch, isolation_mode,
                created_at, session_id, source_workspace_id
         FROM workspaces;
         DROP TABLE workspaces;
         ALTER TABLE workspaces_checkout_key RENAME TO workspaces;
         CREATE INDEX IF NOT EXISTS idx_workspaces_project ON workspaces(project_id);",
    )
}

/// 审核中不再是任务状态。已有的审核中改成已完成，并先标成待检查，随后按文件快照收掉没有改动的。
fn migrate_task_work_unit(db: &Connection) -> rusqlite::Result<()> {
    let sql: String = db
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='tasks'",
            [],
            |row| row.get(0),
        )
        .unwrap_or_default();
    if !sql.contains("'in_review'") {
        return Ok(());
    }
    rebuild_in_transaction(
        db,
        "ALTER TABLE tasks RENAME TO tasks_legacy;
         CREATE TABLE tasks (
           id TEXT PRIMARY KEY,
           session_id TEXT NOT NULL UNIQUE,
           title TEXT NOT NULL,
           description TEXT NOT NULL,
           agent_id TEXT NOT NULL,
           status TEXT NOT NULL CHECK(status IN (
             'backlog', 'todo', 'in_progress', 'done', 'blocked', 'cancelled'
           )),
           created_at TEXT NOT NULL,
           updated_at TEXT NOT NULL,
           parent_task_id TEXT,
           labels_json TEXT NOT NULL DEFAULT '[]',
           default_mode TEXT NOT NULL DEFAULT 'auto',
           result_run_id TEXT,
           result_kind TEXT,
           result_reason TEXT NOT NULL DEFAULT '',
           changed_file_count INTEGER NOT NULL DEFAULT 0,
           changed_files_json TEXT NOT NULL DEFAULT '[]',
           review TEXT
         );
         INSERT INTO tasks
           (id, session_id, title, description, agent_id, status, created_at, updated_at,
            parent_task_id, labels_json, default_mode, result_run_id, result_kind, result_reason,
            changed_file_count, changed_files_json, review)
         SELECT id, session_id, title, description, agent_id,
           CASE status WHEN 'in_review' THEN 'done' ELSE status END,
           created_at, updated_at, parent_task_id,
           COALESCE(labels_json, '[]'), COALESCE(default_mode, 'auto'),
           result_run_id, result_kind, COALESCE(result_reason, ''),
           COALESCE(changed_file_count, 0), COALESCE(changed_files_json, '[]'),
           CASE WHEN status = 'in_review' THEN 'pending' ELSE review END
         FROM tasks_legacy;
         DROP TABLE tasks_legacy;",
    )?;
    crate::ops::task::refine_migrated_reviews(db)
        .map_err(|error| rusqlite::Error::InvalidParameterName(error))?;
    Ok(())
}

fn migrate_task_statuses(db: &Connection) -> rusqlite::Result<()> {
    let schema: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='tasks'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if schema
        .as_deref()
        .map(|sql| sql.contains("'backlog'"))
        .unwrap_or(true)
    {
        return Ok(());
    }
    rebuild_in_transaction(
        db,
        "ALTER TABLE tasks RENAME TO tasks_legacy;
         CREATE TABLE tasks (
           id TEXT PRIMARY KEY,
           session_id TEXT NOT NULL UNIQUE,
           title TEXT NOT NULL,
           description TEXT NOT NULL,
           agent_id TEXT NOT NULL,
           status TEXT NOT NULL CHECK(status IN (
             'backlog', 'todo', 'in_progress', 'done', 'blocked', 'cancelled'
           )),
           created_at TEXT NOT NULL,
           updated_at TEXT NOT NULL
         );
         INSERT INTO tasks
           (id, session_id, title, description, agent_id, status, created_at, updated_at)
         SELECT id, session_id, title, description, agent_id,
           CASE status WHEN 'canceled' THEN 'cancelled' ELSE status END,
           created_at, updated_at
         FROM tasks_legacy;
         DROP TABLE tasks_legacy;",
    )
}

/// 已有库里 automations.project_id 是 NOT NULL。SQLite 不能直接去掉非空，重建表后允许不关联需求。
fn migrate_optional_automation_project(db: &Connection) -> rusqlite::Result<()> {
    let notnull: Option<i64> = db
        .query_row(
            "SELECT \"notnull\" FROM pragma_table_info('automations') WHERE name = 'project_id'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if notnull != Some(1) {
        return Ok(());
    }
    rebuild_without_foreign_keys(
        db,
        "CREATE TABLE automations_optional_project (
           id TEXT PRIMARY KEY,
           name TEXT NOT NULL,
           project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
           target_type TEXT NOT NULL CHECK(target_type IN ('agent', 'squad')),
           target_id TEXT NOT NULL,
           prompt TEXT NOT NULL,
           trigger_type TEXT NOT NULL CHECK(trigger_type IN ('manual', 'interval', 'event')),
           interval_minutes INTEGER,
           event_name TEXT,
           enabled INTEGER NOT NULL DEFAULT 1,
           last_run_at TEXT,
           created_at TEXT NOT NULL
         );
         INSERT INTO automations_optional_project
           (id, name, project_id, target_type, target_id, prompt, trigger_type,
            interval_minutes, event_name, enabled, last_run_at, created_at)
         SELECT id, name, project_id, target_type, target_id, prompt, trigger_type,
                interval_minutes, event_name, enabled, last_run_at, created_at
         FROM automations;
         DROP TABLE automations;
         ALTER TABLE automations_optional_project RENAME TO automations;",
    )
}

/// 自动化可以触发工作流：target_type 放开 'workflow'，并加入参映射列。CHECK 改不了，只能按现有结构重建。
fn migrate_automation_workflow_target(db: &Connection) -> rusqlite::Result<()> {
    let has_inputs: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('automations') WHERE name = 'inputs_template')",
        [],
        |row| row.get(0),
    )?;
    if !has_inputs {
        db.execute_batch(
            "ALTER TABLE automations ADD COLUMN inputs_template TEXT NOT NULL DEFAULT ''",
        )?;
    }
    let sql: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'automations'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let Some(sql) = sql else {
        return Ok(());
    };
    if sql.contains("'workflow'") {
        return Ok(());
    }
    let pattern =
        regex::Regex::new(r"CHECK\s*\(\s*target_type\s+IN\s*\(\s*'agent'\s*,\s*'squad'\s*\)\s*\)")
            .expect("valid regex");
    if !pattern.is_match(&sql) {
        return Ok(());
    }
    let replaced = pattern
        .replace(&sql, "CHECK(target_type IN ('agent', 'squad', 'workflow'))")
        .to_string();
    let create = regex::Regex::new(r#"^CREATE TABLE\s+("?)automations("?)"#)
        .expect("valid regex")
        .replace(&replaced, "CREATE TABLE automations_with_workflow")
        .to_string();
    let columns: Vec<String> = {
        let mut statement = db.prepare("SELECT name FROM pragma_table_info('automations')")?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    let list = columns
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    rebuild_without_foreign_keys(
        db,
        &format!(
            "{create};
             INSERT INTO automations_with_workflow ({list}) SELECT {list} FROM automations;
             DROP TABLE automations;
             ALTER TABLE automations_with_workflow RENAME TO automations;"
        ),
    )
}

/// SQLite 不能修改 CHECK；保留全部旧类型并一次放开规范事件。
fn migrate_run_event_types(db: &Connection) -> rusqlite::Result<()> {
    let schema: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='run_events'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if schema
        .as_deref()
        .map_or(true, |sql| sql.contains("'plan_action'"))
    {
        return Ok(());
    }
    rebuild_in_transaction(
        db,
        "CREATE TABLE run_events_event_types (
           id TEXT PRIMARY KEY,
           run_id TEXT NOT NULL,
           session_id TEXT NOT NULL,
           seq INTEGER NOT NULL,
           event_type TEXT NOT NULL CHECK(event_type IN (
             'text', 'thinking', 'tool_use', 'tool_result', 'error', 'permission',
             'mode_change', 'plan', 'todo', 'agent_start', 'agent_end', 'plan_action'
           )),
           call_id TEXT,
           tool TEXT,
           content TEXT,
           input_json TEXT,
           output TEXT,
           created_at TEXT NOT NULL,
           parent_call_id TEXT,
           status TEXT,
           UNIQUE(run_id, seq)
         );
         INSERT INTO run_events_event_types
           (id, run_id, session_id, seq, event_type, call_id, tool, content, input_json,
            output, created_at, parent_call_id, status)
         SELECT id, run_id, session_id, seq, event_type, call_id, tool, content, input_json,
                output, created_at, parent_call_id, status
         FROM run_events;
         DROP TABLE run_events;
         ALTER TABLE run_events_event_types RENAME TO run_events;
         CREATE INDEX IF NOT EXISTS idx_run_events_run_seq ON run_events(run_id, seq);
         CREATE INDEX IF NOT EXISTS idx_run_events_session ON run_events(session_id, run_id, seq);",
    )
}

/// 中途失败整体回滚，不会留下删了旧表、新表还没改名的半成品。
fn rebuild_in_transaction(db: &Connection, sql: &str) -> rusqlite::Result<()> {
    let transaction = db.unchecked_transaction()?;
    transaction.execute_batch(sql)?;
    transaction.commit()
}

/// `PRAGMA foreign_keys` 在事务内不生效，必须在事务外关、事务后无论成败都开回来。
/// 关掉是为了 DROP 旧表时不触发其它表的 ON DELETE CASCADE。
fn rebuild_without_foreign_keys(db: &Connection, sql: &str) -> rusqlite::Result<()> {
    db.pragma_update(None, "foreign_keys", "OFF")?;
    let rebuilt = rebuild_in_transaction(db, sql);
    let restored = db.pragma_update(None, "foreign_keys", "ON");
    rebuilt.and(restored)
}

/// 每张表只查一次 `PRAGMA table_info`。重建过的表要在重建之后才第一次查询。
struct ColumnCache<'a> {
    db: &'a Connection,
    tables: RefCell<HashMap<String, HashSet<String>>>,
}

impl<'a> ColumnCache<'a> {
    fn new(db: &'a Connection) -> Self {
        Self {
            db,
            tables: RefCell::default(),
        }
    }

    fn load(&self, table: &str) -> rusqlite::Result<HashSet<String>> {
        let mut statement = self.db.prepare(&format!("PRAGMA table_info({table})"))?;
        let names = statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect();
        names
    }
}

fn ensure_column(
    columns: &ColumnCache<'_>,
    table: &str,
    column: &str,
    definition: &str,
) -> rusqlite::Result<()> {
    let mut tables = columns.tables.borrow_mut();
    let known = match tables.entry(table.to_string()) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => entry.insert(columns.load(table)?),
    };
    if !known.contains(column) {
        columns.db.execute_batch(&format!(
            "ALTER TABLE {table} ADD COLUMN {column} {definition}"
        ))?;
        known.insert(column.to_string());
    }
    Ok(())
}

pub(crate) fn seed(db: &Connection) -> rusqlite::Result<()> {
    for (key, value) in [
        ("language", "system"),
        ("theme", "dark"),
        ("fileIconTheme", "material-icon-theme"),
        ("gitExecutable", "git"),
        ("isolationRoot", "~/.multara"),
        ("autoUpdate", "true"),
        ("shareDiagnostics", "false"),
        ("runTimeoutMinutes", "0"),
        ("webhookPort", "43127"),
        ("stickyScroll", "true"),
        ("wordWrap", "false"),
        ("autoSaveOnFocusLoss", "false"),
    ] {
        db.execute(
            "INSERT OR IGNORE INTO app_settings (key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
    }
    // 旧默认 30 会掐长任务；一次性迁到 0（不限）。用户之后若再设 30 会保留。
    let migrated = db.execute(
        "INSERT OR IGNORE INTO app_settings (key, value) VALUES ('migratedRunTimeoutUnlimited', '1')",
        [],
    )?;
    if migrated > 0 {
        db.execute(
            "UPDATE app_settings SET value = '0' WHERE key = 'runTimeoutMinutes' AND value = '30'",
            [],
        )?;
    }
    let has_miku: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)",
        [crate::builtin_agents::MIKU_ID],
        |row| row.get(0),
    )?;
    // 检测运行时要起登录 shell 和逐个 --version，只有首次建 Miku 才需要。
    if !has_miku {
        db.execute(
            "INSERT OR IGNORE INTO agents
             (id, name, avatar, description, instructions, runtime_id, model, max_concurrent_tasks, system_key)
             VALUES (?1, ?2, ?3, ?4, '', ?5, 'auto', ?6, ?7)",
            params![
                crate::builtin_agents::MIKU_ID,
                crate::builtin_agents::MIKU_DEFAULT_NAME,
                crate::builtin_agents::MIKU_AVATAR,
                crate::builtin_agents::MIKU_DESCRIPTION,
                crate::runtime::seed_runtime_id(),
                crate::builtin_agents::MIKU_MAX_CONCURRENT_TASKS,
                crate::builtin_agents::MIKU_SYSTEM_KEY,
            ],
        )?;
    }
    db.execute(
        "UPDATE agents SET system_key=?1 WHERE id=?2 AND system_key IS NULL",
        params![
            crate::builtin_agents::MIKU_SYSTEM_KEY,
            crate::builtin_agents::MIKU_ID
        ],
    )?;
    // 仍是旧默认 emoji 时，升级为内置像素头像（用户自定义过的不覆盖）
    db.execute(
        "UPDATE agents SET avatar=?1 WHERE id=?2 AND avatar IN ('🦄', '🤖')",
        params![
            crate::builtin_agents::MIKU_AVATAR,
            crate::builtin_agents::MIKU_ID
        ],
    )?;
    let locale = crate::app_locale::from_db(db);
    let now = chrono::Utc::now().to_rfc3339();
    db.execute(
        "INSERT OR IGNORE INTO chat_sessions
         (id, project_id, title, target_type, target_id, created_at, updated_at)
         VALUES (?1, NULL, ?2, 'agent', ?3, ?4, ?4)",
        params![
            crate::builtin_agents::MIKU_WELCOME_SESSION_ID,
            crate::builtin_agents::welcome_title(locale),
            crate::builtin_agents::MIKU_ID,
            now
        ],
    )?;
    db.execute(
        "INSERT OR IGNORE INTO messages
         (id, session_id, role, content, message_kind, quick_actions_json, created_at, agent_id, audience_type)
         VALUES ('welcome-opening', ?1, 'assistant', ?2, 'message', ?3, ?4, ?5, 'user')",
        params![
            crate::builtin_agents::MIKU_WELCOME_SESSION_ID,
            crate::builtin_agents::welcome_opening(crate::builtin_agents::MIKU_DEFAULT_NAME, locale),
            crate::builtin_agents::welcome_quick_actions_json(locale),
            now,
            crate::builtin_agents::MIKU_ID,
        ],
    )?;
    // 首次安装写入简单 / 中等 / 复杂三套示例；用户删光后不会再塞回。
    crate::workflow::templates::seed_example_workflows(db, &now)
        .map_err(|error| rusqlite::Error::InvalidParameterName(error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::migrate;
    use rusqlite::Connection;

    #[test]
    fn migrates_in_review_tasks_to_done_without_inventing_a_review() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE tasks (
               id TEXT PRIMARY KEY, session_id TEXT NOT NULL UNIQUE, title TEXT NOT NULL,
               description TEXT NOT NULL, agent_id TEXT NOT NULL,
               status TEXT NOT NULL CHECK(status IN (
                 'backlog', 'todo', 'in_progress', 'in_review', 'done', 'blocked', 'cancelled'
               )),
               created_at TEXT NOT NULL, updated_at TEXT NOT NULL
             );
             INSERT INTO tasks VALUES
               ('task', 'session', '任务', '', 'agent', 'in_review', 'now', 'now');",
        )
        .unwrap();

        migrate(&db).unwrap();

        let (status, review): (String, Option<String>) = db
            .query_row(
                "SELECT status, review FROM tasks WHERE id='task'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, "done");
        assert_eq!(review, None);
    }

    #[test]
    fn migrates_legacy_task_statuses_to_seven_state_board() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE tasks (
               id TEXT PRIMARY KEY, session_id TEXT NOT NULL UNIQUE, title TEXT NOT NULL,
               description TEXT NOT NULL, agent_id TEXT NOT NULL,
               status TEXT NOT NULL CHECK(status IN ('todo', 'in_progress', 'done', 'canceled')),
               created_at TEXT NOT NULL, updated_at TEXT NOT NULL
             );
             INSERT INTO tasks VALUES
               ('task', 'session', '任务', '', 'agent', 'canceled', 'now', 'now');",
        )
        .unwrap();

        migrate(&db).unwrap();

        let status: String = db
            .query_row("SELECT status FROM tasks WHERE id='task'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(status, "cancelled");
        db.execute(
            "INSERT INTO tasks (id, session_id, title, description, agent_id, status, created_at, updated_at)
             VALUES ('blocked', 'session-2', '阻塞', '', 'agent', 'blocked', 'now', 'now')",
            [],
        )
        .unwrap();
    }

    #[test]
    fn migrates_legacy_messages_to_structured_answers() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE chat_sessions (
               id TEXT PRIMARY KEY, project_id TEXT, title TEXT, target_type TEXT, target_id TEXT,
               created_at TEXT, updated_at TEXT
             );
             CREATE TABLE messages (
               id TEXT PRIMARY KEY, session_id TEXT NOT NULL, role TEXT NOT NULL,
               content TEXT NOT NULL, created_at TEXT NOT NULL
             );",
        )
        .unwrap();

        migrate(&db).unwrap();

        let columns = db
            .prepare("PRAGMA table_info(messages)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        for column in [
            "run_id",
            "failure_reason",
            "elapsed_ms",
            "message_kind",
            "quick_actions_json",
        ] {
            assert!(columns.iter().any(|item| item == column), "缺少 {column}");
        }
        db.execute(
            "INSERT INTO run_events
             (id, run_id, session_id, seq, event_type, created_at)
             VALUES ('event', 'run', 'session', 1, 'thinking', 'now')",
            [],
        )
        .unwrap();
        assert!(db
            .execute(
                "INSERT INTO run_events
                 (id, run_id, session_id, seq, event_type, created_at)
                 VALUES ('duplicate', 'run', 'session', 1, 'text', 'now')",
                [],
            )
            .is_err());
    }

    #[test]
    fn migrates_session_tables_without_removing_existing_sessions() {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        db.execute(
            "INSERT INTO chat_sessions
             (id, title, target_type, target_id, created_at, updated_at)
             VALUES ('session', '测试', 'agent', 'frontend', 'now', 'now')",
            [],
        )
        .unwrap();

        for table in ["agent_turns", "session_workspaces", "session_projects"] {
            let exists: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(exists, "缺少 {table}");
        }
        let exists: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM chat_sessions WHERE id='session')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(exists, "迁移后会话丢失");
    }

    #[test]
    fn backfills_session_projects_without_foreign_keys() {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        db.execute(
            "INSERT INTO projects (id, name, created_at, opened_at) VALUES ('p1', '需求', 'now', 'now')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO chat_sessions
             (id, project_id, title, target_type, target_id, created_at, updated_at)
             VALUES ('s1', 'p1', '会话', 'agent', 'a1', 'now', 'now')",
            [],
        )
        .unwrap();

        migrate(&db).unwrap();

        let linked: (String, i64) = db
            .query_row(
                "SELECT project_id, sort_order FROM session_projects WHERE session_id='s1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(linked, ("p1".to_string(), 0));
        let foreign_keys: Vec<String> = db
            .prepare("PRAGMA foreign_key_list(session_projects)")
            .unwrap()
            .query_map([], |row| row.get(2))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(foreign_keys.is_empty());
    }

    #[test]
    fn seed_is_idempotent_and_only_inserts_miku() {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        super::seed(&db).unwrap();
        super::seed(&db).unwrap();
        let agents: u32 = db
            .query_row("SELECT COUNT(*) FROM agents", [], |row| row.get(0))
            .unwrap();
        assert_eq!(agents, 1);
        let key: String = db
            .query_row("SELECT system_key FROM agents WHERE id='miku'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(key, "miku");
        let squads: u32 = db
            .query_row("SELECT COUNT(*) FROM squads", [], |row| row.get(0))
            .unwrap();
        assert_eq!(squads, 0);
        let target: (String, String) = db
            .query_row(
                "SELECT target_type, target_id FROM chat_sessions WHERE id='welcome'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(target, ("agent".into(), "miku".into()));
        let opening: u32 = db
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE id='welcome-opening'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(opening, 1);
        let workflows: u32 = db
            .query_row("SELECT COUNT(*) FROM workflows", [], |row| row.get(0))
            .unwrap();
        assert_eq!(workflows, 3);
        let installed: String = db
            .query_row(
                "SELECT value FROM app_settings WHERE key='workflowInstalledExamples'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(installed.contains("example.simple"));
        assert!(installed.contains("example.medium"));
        assert!(installed.contains("example.complex"));
    }

    #[test]
    fn migrates_saved_api_fields_into_gateway_kind() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE custom_runtimes (
               id TEXT PRIMARY KEY,
               name TEXT NOT NULL,
               command TEXT NOT NULL,
               args_json TEXT NOT NULL DEFAULT '[]',
               provider TEXT NOT NULL DEFAULT 'custom',
               protocol TEXT NOT NULL DEFAULT '',
               api_url TEXT NOT NULL DEFAULT '',
               api_key TEXT NOT NULL DEFAULT '',
               models_json TEXT NOT NULL DEFAULT '[]',
               env_json TEXT NOT NULL DEFAULT '{}'
             );
             INSERT INTO custom_runtimes (id, name, command, api_url, api_key) VALUES
               ('custom:gw', 'Gateway', 'claude', 'https://gw.example/v1', 'sk'),
               ('custom:plain', 'Plain', 'cursor', '', '');",
        )
        .unwrap();
        migrate(&db).unwrap();
        let gateway: String = db
            .query_row(
                "SELECT kind FROM custom_runtimes WHERE id='custom:gw'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let plain: String = db
            .query_row(
                "SELECT kind FROM custom_runtimes WHERE id='custom:plain'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let api_format: String = db
            .query_row(
                "SELECT api_format FROM custom_runtimes WHERE id='custom:gw'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(gateway, "gateway");
        assert_eq!(plain, "profile");
        assert_eq!(api_format, "chat");
    }

    fn insert_event(
        db: &Connection,
        id: &str,
        seq: i64,
        event_type: &str,
    ) -> rusqlite::Result<usize> {
        db.execute(
            "INSERT INTO run_events (id, run_id, session_id, seq, event_type, created_at)
             VALUES (?1, 'run', 'session', ?2, ?3, 'now')",
            rusqlite::params![id, seq, event_type],
        )
    }

    #[test]
    fn new_database_accepts_all_normalized_events() {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        for (seq, event_type) in [
            "text",
            "thinking",
            "tool_use",
            "tool_result",
            "error",
            "permission",
            "mode_change",
            "plan",
            "todo",
            "agent_start",
            "agent_end",
            "plan_action",
        ]
        .into_iter()
        .enumerate()
        {
            insert_event(&db, event_type, seq as i64 + 1, event_type).unwrap();
        }
        assert!(insert_event(&db, "bogus", 99, "bogus").is_err());
    }

    #[test]
    fn migrates_legacy_run_events_check_and_keeps_rows() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE run_events (
               id TEXT PRIMARY KEY, run_id TEXT NOT NULL, session_id TEXT NOT NULL,
               seq INTEGER NOT NULL,
               event_type TEXT NOT NULL CHECK(event_type IN ('text', 'thinking', 'tool_use', 'tool_result', 'error')),
               call_id TEXT, tool TEXT, content TEXT, input_json TEXT, output TEXT,
               created_at TEXT NOT NULL, UNIQUE(run_id, seq)
             );
             INSERT INTO run_events (id, run_id, session_id, seq, event_type, content, created_at)
             VALUES ('old', 'run', 'session', 1, 'text', '旧正文', 'now');",
        )
        .unwrap();
        assert!(insert_event(&db, "plan", 2, "plan").is_err());

        migrate(&db).unwrap();

        let content: String = db
            .query_row("SELECT content FROM run_events WHERE id='old'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(content, "旧正文");
        for (offset, event_type) in [
            "permission",
            "mode_change",
            "plan",
            "todo",
            "agent_start",
            "agent_end",
            "plan_action",
        ]
        .into_iter()
        .enumerate()
        {
            insert_event(&db, event_type, offset as i64 + 2, event_type).unwrap();
        }
        assert!(
            insert_event(&db, "dup", 1, "text").is_err(),
            "UNIQUE(run_id, seq) 丢了"
        );
        let indexes: Vec<String> = db
            .prepare("SELECT name FROM sqlite_master WHERE type='index' AND tbl_name='run_events'")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(indexes.iter().any(|name| name == "idx_run_events_run_seq"));
        assert!(indexes.iter().any(|name| name == "idx_run_events_session"));
        let foreign_keys: i64 = db
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        assert_eq!(foreign_keys, 1);
        migrate(&db).unwrap();
    }

    #[test]
    fn automation_rebuild_restores_foreign_keys_and_keeps_triggers() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE projects (id TEXT PRIMARY KEY, name TEXT NOT NULL, note TEXT NOT NULL DEFAULT '',
               created_at TEXT NOT NULL, opened_at TEXT NOT NULL);
             CREATE TABLE automations (
               id TEXT PRIMARY KEY, name TEXT NOT NULL,
               project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
               target_type TEXT NOT NULL, target_id TEXT NOT NULL, prompt TEXT NOT NULL,
               trigger_type TEXT NOT NULL, interval_minutes INTEGER, event_name TEXT,
               enabled INTEGER NOT NULL DEFAULT 1, last_run_at TEXT, created_at TEXT NOT NULL
             );
             CREATE TABLE automation_triggers (
               id TEXT PRIMARY KEY,
               automation_id TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
               kind TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, cron_expression TEXT,
               timezone TEXT, next_run_at TEXT, last_fired_at TEXT, webhook_token TEXT UNIQUE,
               signing_secret TEXT, event_name TEXT, created_at TEXT NOT NULL
             );
             INSERT INTO projects (id, name, created_at, opened_at) VALUES ('p', 'P', 'now', 'now');
             INSERT INTO automations (id, name, project_id, target_type, target_id, prompt, trigger_type, created_at)
             VALUES ('a', 'A', 'p', 'agent', 'miku', 'go', 'manual', 'now');
             INSERT INTO automation_triggers (id, automation_id, kind, created_at)
             VALUES ('t', 'a', 'schedule', 'now');",
        )
        .unwrap();

        migrate(&db).unwrap();

        let triggers: i64 = db
            .query_row("SELECT COUNT(*) FROM automation_triggers", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(triggers, 1, "重建 automations 时级联删掉了触发器");
        let foreign_keys: i64 = db
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        assert_eq!(foreign_keys, 1);
    }

    #[test]
    fn light_open_skips_migration_only_when_schema_is_current() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("multara.sqlite3");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch("CREATE TABLE legacy (id TEXT);").unwrap();
        }
        let db = super::open_file_light(&path).unwrap();
        let version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, super::SCHEMA_VERSION);
        drop(db);
        let db = super::open_file_light(&path).unwrap();
        let miku: i64 = db
            .query_row("SELECT COUNT(*) FROM agents WHERE id='miku'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(miku, 1);
    }
}
