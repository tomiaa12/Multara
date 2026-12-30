---
name: multara-ui-map
description: >-
  按用户说的 Multara 名词和界面位置直接打开对应文件，不要先全库搜中文。用户说需求、项目、工作区、
  工作台、会话、对话、消息、智能体、小队、运行时、运行、任务、收件箱、集成、频道、Skill、MCP、
  自动化、工作流、计划、标签、状态、归档、终端、文件树、源代码管理、编辑器、设置、远程、统计，
  或「xxx 位置改成」「各个环境」时使用。
---

# 界面位置 → 文件

用户用中文指名词或位置时，先对下面的表，用代码里的类型名打开文件。不要从仓库根搜那句中文。文案在 `src/i18n/locales/zh-CN.ts`，只有要改字时才搜 key，并同步 `en`、`zh-TW`、`ja`、`ko`。

## 名词

类型在 `src/domain/types.ts`。界面说的词和代码名经常不一样，按这张表，不要按英文直译去搜。

| 用户说 | 代码里 | 不要当成 |
| --- | --- | --- |
| 需求 | `Project`（`projects`） | 需求不是 Workspace，也不是 Task |
| 项目 | `Workspace`（`workspaces`）：挂在某条需求上的 Git 仓库或文件夹 | 不是 `Project`。侧栏分组「工作区」也不是它 |
| 工作区（侧栏第一组） | `App.vue` 的 `app.navGroup.workspace`：需求、收件箱、任务、工作流、自动化、智能体、小队、统计 | 不是 `Workspace` |
| 工作区（检出目录） | `Workspace.workPath`：文件树、终端、Git 的根 | 不是侧栏分组 |
| 文件夹 / Git 项目 | `Workspace.kind`：`folder` 或 `git`；隔离是 `isolationMode`：`worktree` / `direct` / `copy` | |
| 会话、对话 | `ChatSession`（`sessions`） | 不是 Inbox 条目本身 |
| 消息 | 会话里的 message；展示在 `src/components/chat/` | |
| 智能体 | `Agent`（`agents`） | 不是 Runtime |
| 小队、队长 | `Squad`（`squads`） | |
| 运行时 | `Runtime`（`runtimes`）：Claude、Codex 这类执行器 | 不是某一次运行 |
| 运行、这一轮 | `Run` / `runStates`；执行在 `src-tauri/src/executor.rs` | 不是 Runtime |
| 模式：自动 / 规划 / 执行 | `RunMode`：`auto` / `plan` / `agent` | |
| 计划 | 聊天里的 plan；批准、拒绝在 `ChatPanel` / `TaskActivity` | 不是需求 |
| 任务 | `Task`（`tasks`） | 不是需求，也不是会话 |
| 收件箱、未读 | `InboxItem`（`inbox`） | 会话结束没在原处看完才会进来 |
| 集成、频道、飞书 | `Channel`（`channels`） | 收件箱里的「集成」筛选是来源，页面在 `/channels` |
| Skill | `Resource`，`kind: "skill"` | |
| MCP | `Resource`，`kind: "mcp"` | |
| 自动化 | `Automation`（`automations`） | 不是工作流 |
| 工作流 | `Workflow`；一次执行是 workflow run | 不是自动化，也不是聊天里的运行 |
| 标签 | `RequirementCategory`，存在界面状态 `multara.requirement-categories`（`src/utils/safe-storage.ts`，桌面端落在 SQLite `ui_state`） | 不是状态 |
| 状态、已归档、工作中、开发中 | `RequirementStatus`，`multara.requirement-statuses`。归档时间是 `Project.archivedAt` | 「工作中」还表示当前有运行 |
| 终端 | `TerminalPanel` + `src/stores/terminal-sessions.ts` | 运行时登录终端是另一个组件 |
| 远程 | `src/views/remote/`、`src/stores/remote.ts` | |

侧栏第二组「配置」是：运行时、Skills、MCP、集成、设置。

位置还能再拆（某一列、某个按钮、某个弹窗）时，只在表里那个文件及其同目录里搜，不要全库搜。

聊天三个入口的行为差异见 `.cursor/skills/multara-chat-surfaces/SKILL.md`。用户说「各个环境」且改的是聊天，按那个技能把三个入口都核对。

## 侧栏

路由在 `src/router.ts`，侧栏项在 `src/App.vue`。

| 用户说 | 路由 | 先打开 |
| --- | --- | --- |
| 需求、需求菜单、需求列表 | `/projects` | `src/views/DashboardView.vue`（列表）、`src/views/dashboard/RequirementRun.vue`（对话模式）、`src/views/dashboard/project-home.ts` |
| 需求状态、已归档、工作中、开发中 | `/projects` | `src/views/dashboard/requirement-statuses.ts`、`src/components/dashboard/StatusManageDialog.vue` |
| 需求标签 | `/projects` | `src/views/dashboard/requirement-categories.ts`、`src/components/ui/TagManageDialog.vue` |
| 工作台 | `/projects/:projectId` | `src/views/ProjectWorkspaceView.vue`、`src/components/WorkspaceWorkbench.vue` |
| 收件箱 | `/inbox` | `src/views/InboxView.vue`、`src/views/inbox/InboxList.vue`、`src/views/inbox/InboxToolRail.vue` |
| 任务、任务看板 | `/tasks` | `src/views/TasksView.vue`（看板）、`src/views/TaskStatusList.vue`（列表） |
| 任务详情、任务回复 | `/tasks/:taskId` | `src/views/TaskDetailView.vue`、`src/views/TaskActivity.vue`、`src/views/TaskIssueSide.vue` |
| 新建任务 | 弹窗 | `src/views/TaskCreateDialog.vue` |
| 工作流 | `/workflows` | `src/views/workflows/WorkflowsView.vue`、`WorkflowEditorView.vue`、`WorkflowRunView.vue` |
| 自动化 | `/automation` | `src/views/AutomationView.vue` |
| 集成、飞书、Slack、Telegram | `/channels` | `src/views/ChannelsView.vue`；协议在 `src-tauri/src/channel/` |
| 智能体 | `/agents` | `src/views/CollectionView.vue`（`kind: agents`）、`src/views/AgentDetailView.vue` |
| 小队 | `/squads` | `src/views/CollectionView.vue`（`kind: squads`）、`src/views/SquadDetailView.vue` |
| 统计 | `/stats` | `src/views/StatsView.vue` |
| 运行时 | `/runtimes` | `src/views/CollectionView.vue`（`kind: runtimes`）、`src/views/Runtime*.vue` |
| Skills | `/skills` | `src/views/SkillsView.vue`、`src/views/SkillDetailView.vue` |
| MCP | `/mcp` | `src/views/McpView.vue` |
| 设置 | `/settings` | `src/views/SettingsView.vue`（分区 id：`general` `dictation` `explorer` `git` `branch` `commit` `automation` `updates` `about`） |
| 远程 | `/remote` | `src/views/remote/RemoteView.vue` 及同目录面板 |

## 工作台里的位置

宿主都是 `src/components/WorkspaceWorkbench.vue`。视图 id 在 `src/components/workbench/workbench-view.ts`：`chat` `files` `editor` `changes` `terminal`。

| 用户说 | 先打开 |
| --- | --- |
| 右侧聊天、工作台聊天 | `WorkspaceWorkbench.vue` 里 `<aside class="project-chat">`，组件 `src/components/ChatPanel.vue` |
| 文件、文件树、资源管理器 | `src/components/workbench/WorkspaceFileTree.vue`、`ExplorerTreeList.vue`、`explorer-tree.ts` |
| 搜索 | `src/components/workbench/SearchView.vue` |
| 源代码管理、Git、更改、提交 | `src/components/SourceControlPanel.vue`、`src/components/scm/` |
| 编辑器、差异、冲突 | `src/components/workbench/EditorWithDiff.vue`、`merge-conflict-editor.ts` |
| 终端 | `src/components/workbench/TerminalPanel.vue`。会话在 `src/stores/terminal-sessions.ts` |
| 工作台顶上的视图切换 | `src/components/workbench/WorkbenchViewTabs.vue` |
| 面包屑里切换需求 | `src/components/shell/ShellProjectSwitch.vue` |

## 聊天和终端还出现在哪

| 用户说 | 先打开 |
| --- | --- |
| 右下角聊天、气泡 | `src/components/FloatingChat.vue`（`src/App.vue` 挂载） |
| 收件箱里的对话 | `InboxView.vue`：任务用 `TaskActivity`，其他用 `ChatPanel` |
| 收件箱右侧、收件箱终端 | `src/views/inbox/InboxToolRail.vue`（文件、终端、浏览器；终端仍是 `TerminalPanel`） |
| 运行时登录终端 | `src/views/RuntimeLoginTerminal.vue`（不是工作台终端） |

改 `TerminalPanel.vue` 时，工作台和收件箱右侧都会变。改 `ChatPanel.vue` 时，气泡、工作台、收件箱非任务线程都会变；任务详情不走 `ChatPanel`。

## 样式和后端

- 页面样式大多在 `src/styles.css`。设计令牌和通用组件在 `src/design/`。工作台布局在 `src/components/workbench/workbench-layout.css`。
- 只有界面改动需要新数据或新命令时，才打开 `src-tauri/src/commands.rs` 和 `src/services/backend.ts`。先改界面文件，确认缺数据再往下找。
