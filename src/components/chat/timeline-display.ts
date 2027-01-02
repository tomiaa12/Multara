import { liveAssistantText } from "../../domain/assistant-text";
import type { RunPhase, RunStatus, TimelineItem } from "../../domain/types";
import { resolveLocale, translate, type MessageKey } from "../../i18n";

export type ToolKind =
  | "read"
  | "search"
  | "browser"
  | "edit"
  | "write"
  | "shell"
  | "task"
  | "todo"
  | "delete"
  | "image"
  | "question"
  | "mcp"
  | "other";

export interface DiffLine {
  kind: "context" | "add" | "del";
  oldLine?: number;
  newLine?: number;
  text: string;
}

export interface PairedTool {
  use: TimelineItem;
  result?: TimelineItem;
  children?: TimelineBlock[];
  /** 没有对应的 tool_result：仍在运行，或运行已结束但结果丢失 */
  incomplete?: boolean;
  /** 子代理最近一次 agent_start / agent_end，带状态、用量、耗时 */
  lifecycle?: TimelineItem;
}

export interface PlanTodo {
  id: string;
  text: string;
  status: "pending" | "in_progress" | "completed" | "cancelled" | string;
}

export type ExploreEntry =
  | { kind: "tool"; item: PairedTool }
  | { kind: "thinking"; item: TimelineItem };

export type TimelineBlock =
  | { type: "thinking"; item: TimelineItem }
  | { type: "error"; item: TimelineItem }
  | { type: "explore"; items: ExploreEntry[] }
  | { type: "edit"; item: PairedTool }
  | { type: "shell"; item: PairedTool }
  | { type: "tool"; item: PairedTool }
  | { type: "subagent"; item: PairedTool }
  | { type: "plan"; todos: PlanTodo[] }
  | { type: "mode"; item: TimelineItem }
  | { type: "permission"; item: TimelineItem }
  | { type: "narration"; item: TimelineItem };

export interface FileRevealTarget {
  path: string;
  startLine?: number;
  endLine?: number;
}

export function asRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : {};
}

export function resolvedInput(item: TimelineItem | undefined): Record<string, unknown> {
  if (!item) return {};
  const direct = asRecord(item.input);
  if (Object.keys(direct).length) return direct;
  const raw = item.content?.trim();
  if (!raw) return {};
  try {
    return asRecord(JSON.parse(raw));
  } catch {
    return {};
  }
}

export function inputRecord(item: TimelineItem | undefined): Record<string, unknown> {
  return resolvedInput(item);
}

/** 带 markdown 的 plan 事件是计划产物，在过程外由计划卡片渲染；旧数据只有 entries / todos 的按待办处理 */
export function isPlanArtifactItem(item: TimelineItem): boolean {
  return item.eventType === "plan" && typeof resolvedInput(item).markdown === "string";
}

/** 只用来推导状态、不在过程里单独成行的事件 */
const BOOKKEEPING_EVENTS = new Set<TimelineItem["eventType"]>(["plan_action", "agent_start", "agent_end"]);

export function toolKind(name: string | null | undefined): ToolKind {
  const raw = (name ?? "").trim();
  const n = raw.toLowerCase().replaceAll(/[^a-z]/g, "");
  if (!n) return "other";
  if (raw.toLowerCase().startsWith("mcp_") || n.startsWith("mcp")) return "mcp";
  if (n === "task" || n.includes("subagent") || n === "tasktool") return "task";
  if (n === "todowrite" || n === "todoread" || (n.includes("todo") && n.includes("write"))) return "todo";
  if (["delete", "deletefile", "removefile"].some((tool) => n === tool || n.includes(tool))) return "delete";
  if (n.includes("generateimage") || n.includes("imagegen") || (n.includes("image") && n.includes("generat"))) return "image";
  if (n.includes("askquestion") || n === "question" || n.includes("askuser")) return "question";
  if (n.includes("lint")) return "other";
  if (["read", "readfile", "readpath", "viewfile"].some((tool) => n.includes(tool))) return "read";
  if (["grep", "glob", "search", "listdir", "listdirectory", "find", "explore", "semanticsearch"].some((tool) => n.includes(tool))) {
    return "search";
  }
  if (["browser", "snapshot", "navigate", "webfetch", "websearch", "puppeteer", "playwright"].some((tool) => n.includes(tool))) {
    return "browser";
  }
  if (["edit", "strreplace", "searchreplace", "applypatch", "editfile", "notebookedit"].some((tool) => n.includes(tool))) return "edit";
  if (["write", "writefile", "createfile"].some((tool) => n.includes(tool))) return "write";
  if (n === "run" || n === "bash" || ["shell", "terminal", "command"].some((tool) => n.includes(tool))) return "shell";
  return "other";
}

/** Claude 的 Task / Agent 等由 CLI 自己派生的子代理调用 */
export function isSubAgentTool(item: TimelineItem): boolean {
  const name = inferToolName(item).toLowerCase();
  return toolKind(name) === "task" || name === "agent";
}

export function inferToolName(item: TimelineItem): string {
  if (item.tool?.trim()) return item.tool.trim();
  const input = resolvedInput(item);
  if (input.old_string || input.oldString || input.new_string || input.newString) return "Edit";
  if (input.fileText || input.file_text || input.contents) return "Write";
  if (input.command || input.cmd) return "Bash";
  if (input.pattern) return "Grep";
  if (input.glob || input.targetDirectory) return "Glob";
  if (input.url) return "WebFetch";
  if (input.path || input.file_path || input.filePath || input.target_file) return "Read";
  return "";
}

export function itemKind(item: TimelineItem): ToolKind {
  const inferred = inferToolName(item);
  const kind = toolKind(inferred);
  if (kind !== "other") return kind;
  const input = resolvedInput(item);
  if (input.old_string || input.oldString || input.new_string || input.newString) return "edit";
  if (input.fileText || input.file_text || input.contents) return "write";
  if (input.command || input.cmd) return "shell";
  if (input.pattern || input.glob || input.query) return "search";
  if (input.url) return "browser";
  if (input.path || input.file_path || input.filePath || input.target_file) return "read";
  return "other";
}

export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

export function stringField(input: Record<string, unknown>, keys: string[]): string {
  for (const key of keys) {
    const value = input[key];
    if (typeof value === "string" && value.trim()) return value;
  }
  return "";
}

function numberField(input: Record<string, unknown>, keys: string[]): number | undefined {
  for (const key of keys) {
    const value = input[key];
    if (typeof value === "number" && Number.isFinite(value)) return value;
    if (typeof value === "string" && value.trim() && Number.isFinite(Number(value))) return Number(value);
  }
  return undefined;
}

const PATH_KEYS = ["path", "file_path", "filePath", "target_file", "file", "uri"];

/** 半截 JSON 里路径一出现就取出来，不必等对象闭合。 */
function partialToolPath(raw: string): string {
  const match = /"(?:file_path|filePath|target_file|path)"\s*:\s*"((?:\\.|[^"\\])*)/.exec(raw);
  if (!match?.[1]) return "";
  return match[1].replace(/\\"/g, "\"").replace(/\\\\/g, "\\");
}

export function toolPath(item: TimelineItem | undefined): string {
  const fromInput = stringField(resolvedInput(item), PATH_KEYS);
  if (fromInput) return fromInput;
  return partialToolPath(item?.content ?? "");
}

export function toolCommand(item: TimelineItem | undefined): string {
  return stringField(resolvedInput(item), ["command", "cmd", "script", "code"]);
}

export function toolDescription(item: TimelineItem | undefined): string {
  return stringField(resolvedInput(item), ["description", "title", "purpose"]);
}

function shellTextFromValue(value: unknown): string {
  if (typeof value === "string" && value.trim()) return value.trim();
  const record = asRecord(value);
  const nested = [record.success, record.result, record];
  const keys = ["interleavedOutput", "interleaved_output", "stdout", "output", "stderr", "content"];
  for (const source of nested) {
    if (typeof source === "string" && source.trim()) return source.trim();
    const fields = asRecord(source);
    for (const key of keys) {
      const text = fields[key];
      if (typeof text === "string" && text.trim()) return text.trim();
    }
  }
  return "";
}

export function shellResultText(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  if (!trimmed.startsWith("{") && !trimmed.startsWith("[")) return trimmed;
  try {
    const text = shellTextFromValue(JSON.parse(trimmed) as unknown);
    return text || trimmed;
  } catch {
    return trimmed;
  }
}

export function shellTranscript(command: string, output: string): string {
  const commandText = command.trim();
  const commandBlock = commandText
    ? commandText.split("\n").map((line, index) => (index === 0 ? `$ ${line}` : line)).join("\n")
    : "";
  return [commandBlock, output.trim()].filter(Boolean).join("\n");
}

function shellExitCode(value: unknown): number | null {
  const record = asRecord(value);
  const direct = record.exitCode ?? record.exit_code;
  if (typeof direct === "number") return direct;
  const nested = asRecord(record.success);
  const nestedCode = nested.exitCode ?? nested.exit_code;
  return typeof nestedCode === "number" ? nestedCode : null;
}

/** 工具结果标了失败，或输出里带了非 0 的退出码。 */
export function shellFailed(item: PairedTool): boolean {
  const result = item.result;
  if (!result) return false;
  if (result.status === "error") return true;
  const raw = (result.output || result.content || "").trim();
  if (!raw.startsWith("{") && !raw.startsWith("[")) return false;
  try {
    const value = JSON.parse(raw) as unknown;
    const record = asRecord(value);
    if (record.isError === true || record.success === false) return true;
    const code = shellExitCode(value);
    return code != null && code !== 0;
  } catch {
    return false;
  }
}

export function toolLineRange(item: TimelineItem | undefined): { start?: number; end?: number } {
  const input = resolvedInput(item);
  const start = numberField(input, ["offset", "start_line", "startLine", "line", "from"]);
  const end = numberField(input, ["end_line", "endLine", "to"]);
  const limit = numberField(input, ["limit", "count"]);
  if (start != null && end != null) return { start, end };
  if (start != null && limit != null) return { start, end: start + limit - 1 };
  if (start != null) return { start };
  return {};
}

export function lineRangeLabel(item: TimelineItem | undefined): string {
  const range = toolLineRange(item);
  if (range.start != null && range.end != null && range.end !== range.start) return `L${range.start}-${range.end}`;
  if (range.start != null) return `L${range.start}`;
  return "";
}

export function readLabel(item: TimelineItem): string {
  const path = fileName(toolPath(item) || "file");
  const range = lineRangeLabel(item);
  return range ? `${path} ${range}` : path;
}

export function searchLabel(item: TimelineItem): string {
  const input = resolvedInput(item);
  return stringField(input, ["pattern", "query", "glob", "search", "searchTerm", "search_term", "url"]) || fileName(toolPath(item) || "");
}

export function browserLabel(item: TimelineItem): string {
  const input = resolvedInput(item);
  return stringField(input, ["url", "query", "title", "selector", "text"]);
}

export function exploreVerb(item: TimelineItem, language?: string): string {
  const kind = itemKind(item);
  const name = inferToolName(item);
  const lower = name.toLowerCase();
  if (kind === "read") return translate("chat.read", language);
  if (kind === "search") {
    if (lower.includes("glob")) return translate("chat.globbed", language);
    if (lower.includes("list")) return translate("chat.listed", language);
    return translate("chat.grepped", language);
  }
  if (kind === "browser") {
    if (lower.includes("snapshot")) return translate("chat.snapshot", language);
    if (lower.includes("navigate")) return translate("chat.opened", language);
    if (lower.includes("click")) return translate("chat.clicked", language);
    if (lower.includes("fetch") || lower.includes("search")) return translate("chat.fetched", language);
    return name || translate("chat.browser", language);
  }
  return name || translate("chat.tool", language);
}

export function exploreDetail(item: TimelineItem): string {
  const kind = itemKind(item);
  if (kind === "read") return readLabel(item);
  if (kind === "search") return searchLabel(item);
  if (kind === "browser") return browserLabel(item);
  return toolPath(item) ? readLabel(item) : searchLabel(item);
}

const TOOL_VERBS: Record<string, MessageKey> = {
  getmcptools: "chat.tool.lookup",
  await: "chat.tool.await",
  readlints: "chat.tool.lint",
  sendmessage: "chat.tool.send",
  skill: "chat.tool.skill",
  exitplanmode: "chat.tool.exitPlan",
  taskcreate: "chat.tool.taskCreate",
  taskget: "chat.tool.taskGet",
  taskupdate: "chat.tool.taskUpdate",
  tasklist: "chat.tool.taskList",
  switchmode: "chat.tool.switchMode",
  createplan: "chat.tool.plan",
};

function normalizedToolKey(item: TimelineItem): string {
  return inferToolName(item).toLowerCase().replace(/[^a-z]/g, "");
}

function firstListedPath(input: Record<string, unknown>): string {
  const paths = input.paths;
  if (!Array.isArray(paths)) return "";
  const first = paths.find((path) => typeof path === "string" && path.trim());
  return typeof first === "string" ? fileName(first) : "";
}

function planTitle(plan: string): string {
  const line = plan.split("\n").map((row) => row.trim()).find(Boolean) ?? "";
  return line.replace(/^#+\s*/, "");
}

function modeName(id: string, language?: string): string {
  if (id === "plan" || id === "agent" || id === "auto") return translate(`chat.mode.${id}`, language);
  return id;
}

function mcpCallName(item: TimelineItem): string {
  const named = stringField(resolvedInput(item), ["name"]) || inferToolName(item);
  const parts = named.split("__").filter(Boolean);
  return parts.at(-1) || named;
}

function callDetail(item: TimelineItem, language?: string): string {
  const key = normalizedToolKey(item);
  const input = resolvedInput(item);
  if (key === "getmcptools") return stringField(input, ["toolName", "server", "pattern"]);
  if (key === "await") return stringField(input, ["taskId", "task_id"]);
  if (key === "readlints") return firstListedPath(input);
  if (key === "sendmessage") return stringField(input, ["content", "message", "text"]);
  if (key === "skill") return stringField(input, ["skill", "name"]);
  if (key === "taskcreate") return stringField(input, ["subject", "description"]);
  if (key === "taskget" || key === "taskupdate") return stringField(input, ["taskId", "task_id"]);
  if (key === "switchmode") return modeName(stringField(input, ["targetModeId", "mode"]), language);
  if (key === "createplan") return planTitle(stringField(input, ["plan", "name", "title"]));
  if (itemKind(item) === "mcp") return mcpCallName(item);
  if (itemKind(item) === "delete") {
    const path = toolPath(item);
    return path ? fileName(path) : "";
  }
  return "";
}

/** 工具行：中文动作加一个详情。没有详情时只留动作，不再把英文名再写一遍。 */
export function toolCallLabel(item: TimelineItem, language?: string): string {
  const raw = inferToolName(item);
  const key = normalizedToolKey(item);
  const kind = itemKind(item);
  const verbKey = TOOL_VERBS[key]
    ?? (kind === "mcp" ? "chat.tool.call" : undefined)
    ?? (kind === "delete" ? "chat.tool.delete" : undefined);
  const verb = verbKey ? translate(verbKey, language) : raw || translate("chat.tool", language);
  const detail = truncateLiveDetail(callDetail(item, language));
  if (!detail || detail === verb || detail.toLowerCase() === raw.toLowerCase()) return verb;
  return `${verb} ${detail}`;
}

export function exploreLine(item: TimelineItem, language?: string): string {
  const verb = exploreVerb(item, language);
  const detail = exploreDetail(item);
  const name = inferToolName(item);
  if (!detail || detail === verb || detail === name) return verb;
  return `${verb} ${detail}`;
}

function activityTitle(tools: PairedTool[], language?: string): string {
  const files = new Set<string>();
  let searches = 0, browsers = 0, terminals = 0, edits = 0, others = 0;
  for (const { use } of tools) {
    const kind = itemKind(use);
    if (kind === "read") files.add(toolPath(use) || readLabel(use));
    else if (kind === "search") searches++;
    else if (kind === "browser" || (kind === "mcp" && /browser|playwright/i.test(inferToolName(use)))) browsers++;
    else if (kind === "shell") {
      // Multara's browser CLI still opens as a terminal transcript.
      if (/(?:^|[\s/])multara(?:\.exe)?["']?\s+(?:web|browser)\s+/i.test(toolCommand(use))) browsers++;
      else terminals++;
    } else if (kind === "edit" || kind === "write") edits++;
    else others++;
  }
  const locale = resolveLocale(language);
  const parts: string[] = [];
  const add = (n: number, key: MessageKey, plural: string) => {
    if (!n) return;
    const unit = locale === "en" && n > 1 ? plural : translate(key, language);
    parts.push(`${n} ${unit}`);
  };
  add(files.size, "chat.fileUnit", "files");
  add(searches, "chat.searchUnit", "searches");
  add(terminals, "chat.terminalUnit", "terminal commands");
  add(browsers, "chat.browserActionUnit", "browser actions");
  add(edits, "chat.editUnit", "edits");
  add(others, "chat.actionUnit", "actions");
  if (!parts.length) return "";
  return `${translate("chat.explored", language)} ${parts.join(locale.startsWith("zh") ? "、" : ", ")}`;
}

export function exploreTitle(items: ExploreEntry[], language?: string): string {
  return activityTitle(items.flatMap(entry => entry.kind === "tool" ? [entry.item] : []), language);
}

export function liveProcessTitle(blocks: TimelineBlock[], language?: string): string {
  const tools = blocks.flatMap(block => {
    if (block.type === "explore") return block.items.flatMap(entry => entry.kind === "tool" ? [entry.item] : []);
    if (block.type === "shell" || block.type === "tool" || block.type === "edit") return [block.item];
    return [];
  });
  if (tools.length) return activityTitle(tools, language);
  if (blocks.some(block => block.type === "subagent")) return "";
  if (blocks.some(block => block.type === "thinking")) return translate("chat.thinking", language);
  return translate("chat.working", language);
}

export function fileRevealTarget(item: TimelineItem): FileRevealTarget | null {
  const path = toolPath(item);
  if (!path) return null;
  const range = toolLineRange(item);
  return { path, startLine: range.start, endLine: range.end };
}

export function thinkingSummary(item: TimelineItem, running?: boolean, language?: string): string {
  if (running) return translate("chat.thinking", language);
  const text = (item.content ?? "").trim();
  if (!text || text.length < 120) return translate("chat.thoughtBriefly", language);
  return translate("chat.thought", language);
}

export function workFoldLabel(elapsedMs?: number | null, language?: string): string {
  if (elapsedMs == null) return translate("chat.worked", language);
  const seconds = Math.max(1, Math.round(elapsedMs / 1000));
  return translate("chat.workedFor", language, { time: formatLiveElapsed(seconds, language, "chat.foldHour") });
}

/** 过程事件首尾时间差。消息没记下 elapsedMs 时，折叠摘要仍显示「工作了 …」。 */
export function timelineElapsedMs(items: TimelineItem[]): number | null {
  let min = Infinity;
  let max = -Infinity;
  for (const item of items) {
    const at = Date.parse(item.createdAt);
    if (!Number.isFinite(at)) continue;
    if (at < min) min = at;
    if (at > max) max = at;
  }
  if (!Number.isFinite(min) || !Number.isFinite(max)) return null;
  return Math.max(0, max - min);
}

/** 根级过程区：自然结束后收成「工作了 N」，用户主动停止则保持与运行中相同的展开流。 */
export function formatLiveElapsed(seconds: number, language?: string, hourKey: MessageKey = "chat.elapsedHour"): string {
  const elapsed = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(elapsed / 3600);
  const minutes = Math.floor((elapsed % 3600) / 60);
  const rest = elapsed % 60;
  const parts: string[] = [];
  if (hours) parts.push(translate(hourKey, language, { n: hours }));
  if (minutes) parts.push(translate("chat.elapsedMin", language, { n: minutes }));
  if (rest || parts.length === 0) parts.push(translate("chat.elapsedSec", language, { n: rest }));
  return parts.join(" ");
}

function latestWorkItem(items: TimelineItem[]): TimelineItem | undefined {
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    if (!item || ["error", "tool_result", "mode_change"].includes(item.eventType) || BOOKKEEPING_EVENTS.has(item.eventType)) continue;
    return item;
  }
  return undefined;
}

/** 运行时已拉起但还没有任何输出时，超过这个秒数就从「启动中」切到「等待响应」。 */
export const WAITING_AFTER_SECONDS = 15;
/** 长时间完全没有输出时，状态行改为「长时间无响应」，但不会自动停止运行。 */
export const STALLED_AFTER_SECONDS = 180;

export interface RetrySignal {
  attempt?: number;
  maxRetries?: number;
}

export interface LiveWorkOptions {
  language?: string;
  status?: "queued" | "running" | "sending" | null;
  /** 距离该 run 最近一次事件的秒数；用于把空转的「启动中」降级成等待 / 无响应。 */
  idleSeconds?: number;
  /** 明确的运行时重试信号；不传时从 timeline 里找。 */
  retrying?: RetrySignal | null;
  /** 只保留阶段文案，不拼命令、文件名等具体内容。 */
  stageOnly?: boolean;
  /** 后端报的启动阶段；只在还没有任何输出时决定文案。 */
  phase?: RunPhase | null;
}

export function isRetryItem(item: TimelineItem | null | undefined): boolean {
  if (!item || item.eventType !== "error") return false;
  return resolvedInput(item).kind === "retry";
}

function retrySignalOf(item: TimelineItem | null | undefined): RetrySignal | null {
  if (!item || !isRetryItem(item)) return null;
  const input = resolvedInput(item);
  return {
    attempt: typeof input.attempt === "number" ? input.attempt : undefined,
    maxRetries: typeof input.maxRetries === "number" ? input.maxRetries : undefined,
  };
}

/** 最近一条重试通知；之后已经恢复输出（text / thinking / 工具调用）就不再算重试中。 */
export function latestRetrySignal(items: TimelineItem[]): RetrySignal | null {
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    if (!item) continue;
    if (isRetryItem(item)) return retrySignalOf(item);
    if (["text", "thinking", "tool_use", "todo"].includes(item.eventType)) return null;
  }
  return null;
}

function liveStageKeyForKind(kind: ToolKind): MessageKey {
  if (kind === "shell") return "chat.runningCommand";
  if (kind === "read") return "chat.readingFiles";
  if (kind === "search") return "chat.searchingCode";
  if (kind === "edit" || kind === "write") return "chat.makingEdits";
  if (kind === "browser") return "chat.searchingWeb";
  if (kind === "task") return "chat.callingAgent";
  if (kind === "todo") return "chat.updatingPlan";
  if (kind === "delete") return "chat.deletingFile";
  if (kind === "image") return "chat.generatingImage";
  if (kind === "question") return "chat.askingQuestion";
  if (kind === "mcp") return "chat.callingMcp";
  return "chat.working";
}

function liveStageKey(
  items: TimelineItem[],
  status?: "queued" | "running" | "sending" | null,
  options?: { idleSeconds?: number; retrying?: boolean; phase?: RunPhase | null },
): MessageKey {
  // status=queued 表示运行时或智能体的全局名额已满；名额还在的 queued 应由调用方收成 sending
  if (status === "queued") return "chat.queued";
  if (options?.retrying) return "chat.retrying";
  const latest = latestWorkItem(items);
  if (latest) {
    if (latest.eventType === "text") return "chat.typing";
    if (latest.eventType === "thinking") return "chat.thinking";
    if (latest.eventType === "todo") return "chat.updatingPlan";
    return liveStageKeyForKind(toolKind(inferToolName(latest) || latest.tool));
  }
  const idle = options?.idleSeconds;
  if (idle != null && idle >= STALLED_AFTER_SECONDS) return "chat.noResponse";
  const phase = options?.phase;
  // 明确的阶段一直显示到出输出；只有「启动运行时」分不清无握手的 CLI 起没起来，沿用 15 秒规则。
  if (phase && phase !== "spawning") return `chat.phase.${phase}`;
  if (phase === "spawning" && (idle == null || idle < WAITING_AFTER_SECONDS)) return "chat.phase.spawning";
  // 有过事件但只剩 error/tool_result，或者已经等了一段时间：不再是「刚启动」，如实显示等待。
  if ((idle != null && idle >= WAITING_AFTER_SECONDS) || items.length > 0) return "chat.waiting";
  // 尚无 timeline：CLI / 会话还在拉起（对齐 Multica starting_up），不要直接「思考中」
  return "chat.starting";
}

const LIVE_DETAIL_MAX = 40;

function truncateLiveDetail(text: string): string {
  const one = text.trim().replace(/\s+/g, " ");
  if (!one) return "";
  if (one.length <= LIVE_DETAIL_MAX) return one;
  return `${one.slice(0, LIVE_DETAIL_MAX - 1)}…`;
}

function activeTodoLabel(input: Record<string, unknown>): string {
  const todos = input.todos;
  if (!Array.isArray(todos)) return "";
  const rows = todos.filter((row): row is Record<string, unknown> => Boolean(row) && typeof row === "object");
  const active = rows.find((row) => String(row.status ?? "") === "in_progress")
    ?? rows.find((row) => String(row.status ?? "") === "pending")
    ?? rows[0];
  if (!active) return "";
  if (typeof active.content === "string" && active.content.trim()) return active.content.trim();
  if (typeof active.text === "string" && active.text.trim()) return active.text.trim();
  return "";
}

function mcpToolShort(name: string): string {
  const raw = name.replace(/^mcp[_-]?/i, "");
  const parts = raw.split(/[_-]/).filter(Boolean);
  if (parts.length >= 2) return parts.slice(-2).join("_");
  return raw || name;
}

function mcpLiveDetail(item: TimelineItem): string {
  const name = inferToolName(item) || item.tool || "MCP";
  const short = mcpToolShort(name);
  const hint = stringField(resolvedInput(item), [
    "url", "path", "file_path", "filePath", "query", "title", "command", "pattern", "text", "selector",
  ]);
  return hint ? `${short} ${hint}` : short;
}

/** 运行中状态行后缀：命令标题 / 文件名 / 搜索词等 */
function liveWorkDetail(item: TimelineItem | undefined): string {
  if (!item || item.eventType !== "tool_use") return "";
  const kind = toolKind(inferToolName(item) || item.tool);
  if (kind === "shell") {
    const title = toolDescription(item) || toolCommand(item).split("\n")[0] || "";
    return truncateLiveDetail(title);
  }
  if (kind === "read" || kind === "edit" || kind === "write" || kind === "delete") {
    return truncateLiveDetail(fileName(toolPath(item)));
  }
  if (kind === "search") return truncateLiveDetail(searchLabel(item));
  if (kind === "browser") return truncateLiveDetail(browserLabel(item));
  if (kind === "task") {
    return truncateLiveDetail(
      toolDescription(item) || stringField(resolvedInput(item), ["prompt", "description", "task"]),
    );
  }
  if (kind === "todo") return truncateLiveDetail(activeTodoLabel(resolvedInput(item)));
  if (kind === "image") {
    return truncateLiveDetail(stringField(resolvedInput(item), ["prompt", "description", "text"]));
  }
  if (kind === "question") {
    return truncateLiveDetail(stringField(resolvedInput(item), ["title", "question", "prompt", "text"]));
  }
  if (kind === "mcp") return truncateLiveDetail(mcpLiveDetail(item));
  return truncateLiveDetail(toolDescription(item) || inferToolName(item));
}

function isEditItem(item: TimelineItem): boolean {
  const kind = toolKind(inferToolName(item) || item.tool);
  return kind === "edit" || kind === "write";
}

function editFileLabel(name: string, language?: string): string {
  return translate("chat.editingFile", language, { file: name });
}

function finishedCallIds(items: TimelineItem[]): Set<string> {
  return new Set(
    items
      .filter((item) => item.eventType === "tool_result" && item.callId)
      .map((item) => item.callId as string),
  );
}

function runningSubAgentCount(items: TimelineItem[]): number {
  const finished = finishedCallIds(items);
  return new Set(
    items
      .filter((item) => item.eventType === "tool_use" && item.callId && !finished.has(item.callId) && isSubAgentTool(item))
      .map((item) => item.callId),
  ).size;
}

// 只有一个子代理且它就是最新动作时，阶段文案「调用子代理 xx」已经说明了，不再重复计数。
function subAgentLivePrefix(items: TimelineItem[], language?: string): string {
  const count = runningSubAgentCount(items);
  const latest = latestWorkItem(items);
  if (!count || (count === 1 && latest?.eventType === "tool_use" && isSubAgentTool(latest))) return "";
  return `${translate("chat.subagent.running", language, { n: count })} · `;
}

// 还没有结果的修改都算正在进行。按完整路径区分，同名文件各占一行。
function pendingEditNames(items: TimelineItem[]): string[] {
  const finished = finishedCallIds(items);
  const paths: string[] = [];
  const seen = new Set<string>();
  for (const item of items) {
    if (item.eventType !== "tool_use" || !isEditItem(item)) continue;
    if (item.callId && finished.has(item.callId)) continue;
    const path = toolPath(item);
    const key = path || item.callId || "";
    if (!key || seen.has(key)) continue;
    seen.add(key);
    paths.push(path || key);
  }
  const bases = paths.map((path) => fileName(path));
  const duplicated = new Set(bases.filter((name, index) => bases.indexOf(name) !== index));
  return paths.map((path) => {
    const name = fileName(path);
    return duplicated.has(name) ? path : name;
  });
}

function latestEditName(items: TimelineItem[]): string {
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    if (!item || item.eventType === "error" || item.eventType === "tool_result") continue;
    if (!isEditItem(item)) return "";
    return fileName(toolPath(item));
  }
  return "";
}

/** 运行状态行拆成「阶段文案」和「已过时间」，界面只对阶段文案做扫光和轮播 */
export function liveWorkParts(
  items: TimelineItem[],
  elapsedSeconds: number,
  options?: LiveWorkOptions,
): Array<{ label: string; elapsed: string }> {
  const elapsed = formatLiveElapsed(elapsedSeconds, options?.language);
  const prefix = subAgentLivePrefix(items, options?.language);
  const retry = options?.retrying !== undefined ? options.retrying : latestRetrySignal(items);
  if (retry) {
    const detail = retry.attempt != null && retry.maxRetries != null
      ? translate("chat.retrying", options?.language, { attempt: retry.attempt, max: retry.maxRetries })
      : translate("chat.retryPending", options?.language);
    return [{ label: `${prefix}${detail}`, elapsed }];
  }
  const stage = liveStageKey(items, options?.status, {
    idleSeconds: options?.idleSeconds,
    phase: options?.phase,
  });
  // 还有没返回的修改时优先列出，不因后面跟上读取或正文就把它们藏掉。
  const pendingEdits = pendingEditNames(items);
  if (pendingEdits.length && !options?.stageOnly) {
    return pendingEdits.map((name, index) => ({
      label: `${index ? "" : prefix}${editFileLabel(name, options?.language)}`,
      elapsed,
    }));
  }
  if (stage === "chat.makingEdits" && !options?.stageOnly) {
    const pending = pendingEditNames(items);
    const names = pending.length ? pending : [latestEditName(items)].filter(Boolean);
    if (names.length) {
      return names.map((name, index) => ({
        label: `${index ? "" : prefix}${editFileLabel(name, options?.language)}`,
        elapsed,
      }));
    }
  }
  const base = translate(stage, options?.language);
  const detail = options?.stageOnly ? "" : liveWorkDetail(latestWorkItem(items));
  return [{ label: `${prefix}${detail ? `${base} ${detail}` : base}`, elapsed }];
}

export function liveWorkLabels(
  items: TimelineItem[],
  elapsedSeconds: number,
  options?: LiveWorkOptions,
): string[] {
  return liveWorkParts(items, elapsedSeconds, options).map(({ label, elapsed }) => `${label} · ${elapsed}`);
}

export function liveWorkLabel(
  items: TimelineItem[],
  elapsedSeconds: number,
  options?: LiveWorkOptions,
): string {
  return liveWorkLabels(items, elapsedSeconds, options).join("\n");
}

function hydrateTool(item: TimelineItem): TimelineItem {
  const input = resolvedInput(item);
  const tool = inferToolName(item) || item.tool;
  return {
    ...item,
    tool: tool || item.tool,
    input: Object.keys(input).length ? input : item.input,
  };
}

function canMergeToolUse(previous: TimelineItem, item: TimelineItem): boolean {
  if (previous.eventType !== "tool_use" || item.eventType !== "tool_use") return false;
  if (previous.callId && item.callId) return previous.callId === item.callId;
  return !item.tool && !Object.keys(asRecord(item.input)).length;
}

function coalesceTimeline(items: TimelineItem[]): TimelineItem[] {
  const merged: TimelineItem[] = [];
  for (const raw of items) {
    const item = hydrateTool(raw);
    const previous = merged.at(-1);
    if (previous && canMergeToolUse(previous, item)) {
      const content = `${previous.content ?? ""}${item.content ?? ""}`;
      merged[merged.length - 1] = hydrateTool({
        ...previous,
        tool: previous.tool || item.tool,
        callId: previous.callId || item.callId,
        content,
        input: item.input ?? previous.input,
      });
      continue;
    }
    merged.push(item);
  }
  return merged;
}

export function parseUnifiedDiff(diff: string): DiffLine[] {
  const lines: DiffLine[] = [];
  let oldLine = 0;
  let newLine = 0;
  for (const raw of diff.replaceAll("\r\n", "\n").split("\n")) {
    if (raw.startsWith("@@")) {
      const match = /@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(raw);
      if (match) {
        oldLine = Number(match[1]);
        newLine = Number(match[2]);
      }
      continue;
    }
    if (
      raw.startsWith("diff ") ||
      raw.startsWith("index ") ||
      raw.startsWith("---") ||
      raw.startsWith("+++") ||
      raw.startsWith("***")
    ) {
      continue;
    }
    if (raw.startsWith("+")) {
      lines.push({ kind: "add", newLine, text: raw.slice(1) });
      newLine += 1;
    } else if (raw.startsWith("-")) {
      lines.push({ kind: "del", oldLine, text: raw.slice(1) });
      oldLine += 1;
    } else if (raw.startsWith("\\")) {
      continue;
    } else if (raw.length) {
      const text = raw.startsWith(" ") ? raw.slice(1) : raw;
      lines.push({ kind: "context", oldLine, newLine, text });
      oldLine += 1;
      newLine += 1;
    }
  }
  return lines;
}

export function lineDiff(before: string, after: string): DiffLine[] {
  const a = before.replaceAll("\r\n", "\n").split("\n");
  const b = after.replaceAll("\r\n", "\n").split("\n");
  if (a.length * b.length > 80_000) {
    return [
      ...a.map((text, index) => ({ kind: "del" as const, oldLine: index + 1, text })),
      ...b.map((text, index) => ({ kind: "add" as const, newLine: index + 1, text })),
    ];
  }
  const dp = Array.from({ length: a.length + 1 }, () => Array<number>(b.length + 1).fill(0));
  for (let i = a.length - 1; i >= 0; i -= 1) {
    for (let j = b.length - 1; j >= 0; j -= 1) {
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }
  const lines: DiffLine[] = [];
  let i = 0;
  let j = 0;
  let oldLine = 1;
  let newLine = 1;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) {
      lines.push({ kind: "context", oldLine, newLine, text: a[i] });
      i += 1;
      j += 1;
      oldLine += 1;
      newLine += 1;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      lines.push({ kind: "del", oldLine, text: a[i] });
      i += 1;
      oldLine += 1;
    } else {
      lines.push({ kind: "add", newLine, text: b[j] });
      j += 1;
      newLine += 1;
    }
  }
  while (i < a.length) {
    lines.push({ kind: "del", oldLine, text: a[i] });
    i += 1;
    oldLine += 1;
  }
  while (j < b.length) {
    lines.push({ kind: "add", newLine, text: b[j] });
    j += 1;
    newLine += 1;
  }
  return lines;
}

export function diffStats(lines: DiffLine[]): { added: number; deleted: number } {
  return {
    added: lines.filter((line) => line.kind === "add").length,
    deleted: lines.filter((line) => line.kind === "del").length,
  };
}

export const DIFF_COLLAPSE_LINES = 4;

export function withLeadingContext(lines: DiffLine[]): DiffLine[] {
  const firstChange = lines.findIndex((line) => line.kind !== "context");
  if (firstChange > 1) return lines.slice(firstChange - 1);
  return lines;
}

function looksLikeUnifiedDiff(text: string): boolean {
  const trimmed = text.trimStart();
  // Cursor Edit 结果是 JSON 信封，里面虽嵌 diffString，不能整段当 patch 解析。
  if (trimmed.startsWith("{") || trimmed.startsWith("[")) return false;
  return /^(?:diff |--- |\+\+\+ |@@ )/m.test(trimmed.slice(0, 240));
}

/** Cursor 的 Edit 经常只在 diffString 里给 `+` / `-` 行，不带文件头。 */
function looksLikeResultDiff(text: string): boolean {
  if (looksLikeUnifiedDiff(text)) return true;
  const trimmed = text.trim();
  if (!trimmed || trimmed.startsWith("{") || trimmed.startsWith("[")) return false;
  const sample = trimmed.split("\n").filter((line) => line.length > 0).slice(0, 8);
  if (!sample.length) return false;
  const marked = sample.every((line) => /^[+\- \\]/.test(line) || line.startsWith("@@"));
  const changed = sample.some((line) => (line.startsWith("+") && !line.startsWith("+++")) || (line.startsWith("-") && !line.startsWith("---")));
  return marked && changed;
}

function isTruncatedToolPayload(text: string): boolean {
  return text.includes("…（内容已截断）") || text.includes("…（diff 过长已省略");
}

function diffFromResult(result?: TimelineItem): DiffLine[] {
  const output = result?.output || result?.content || "";
  if (!output.trim()) return [];
  try {
    const parsed = JSON.parse(output) as unknown;
    const root = asRecord(parsed);
    const success = asRecord(root.success);
    const diff = stringField(success, ["diffString", "diff_string", "diff", "patch"])
      || stringField(root, ["diffString", "diff_string", "diff", "patch"]);
    if (diff && !isTruncatedToolPayload(diff) && looksLikeResultDiff(diff)) {
      return withLeadingContext(parseUnifiedDiff(diff));
    }
    return [];
  } catch {
    // 被 32k 截断的 JSON 常夹着半截 diffString；再当 unified diff 会解析出乱码行。
    if (output.trimStart().startsWith("{") || isTruncatedToolPayload(output)) return [];
    if (looksLikeUnifiedDiff(output)) return withLeadingContext(parseUnifiedDiff(output));
  }
  return [];
}

export function editDiff(item: PairedTool): DiffLine[] {
  const input = resolvedInput(item.use);
  const before = stringField(input, ["old_string", "oldString", "oldText", "before"]);
  const after = stringField(input, ["new_string", "newString", "newText", "after"]);
  if (before || after) return withLeadingContext(lineDiff(before, after));
  const patch = stringField(input, ["patch", "diff", "contents", "content", "fileText", "file_text"]);
  if (looksLikeUnifiedDiff(patch)) return withLeadingContext(parseUnifiedDiff(patch));
  const fromResult = diffFromResult(item.result);
  if (fromResult.length) return fromResult;
  if ((itemKind(item.use) === "write" || itemKind(item.use) === "edit") && patch) {
    return withLeadingContext(patch.split("\n").map((text, index) => ({ kind: "add" as const, newLine: index + 1, text })));
  }
  return [];
}

function isExploreKind(kind: ToolKind): boolean {
  return kind === "read" || kind === "search" || kind === "browser";
}

function isUnparsedFragment(item: TimelineItem): boolean {
  const keys = Object.keys(asRecord(item.input));
  return keys.length > 0 && keys.every((key) => key === "__unparsedToolInput");
}

function isBlankTool(item: TimelineItem): boolean {
  if (!item.tool?.trim() && isUnparsedFragment(item)) return true;
  return !inferToolName(item) && !toolPath(item) && !toolCommand(item) && Object.keys(resolvedInput(item)).length === 0;
}

function todosFromInput(input: Record<string, unknown>): PlanTodo[] {
  const list = Array.isArray(input.todos)
    ? input.todos
    : Array.isArray(input.entries)
      ? input.entries
      : [];
  return list.flatMap((entry, index) => {
    const record = asRecord(entry);
    const text = stringField(record, ["content", "text", "title", "description"]);
    if (!text) return [];
    return [{
      id: stringField(record, ["id"]) || String(index),
      text,
      status: stringField(record, ["status"]) || "pending",
    }];
  });
}

export function pinnedTodos(items: TimelineItem[]): PlanTodo[] {
  let latest: PlanTodo[] = [];
  for (const item of coalesceTimeline(items)) {
    if (isTodoEvent(item)) {
      latest = todosFromInput(resolvedInput(item));
      continue;
    }
    const name = inferToolName(item).toLowerCase();
    if (item.eventType === "tool_use" && (name === "todowrite" || name.includes("todo"))) {
      latest = todosFromInput(resolvedInput(item));
    }
  }
  return latest;
}

export function permissionOptions(item: TimelineItem): Array<{ id: string; label: string; kind?: string }> {
  const input = resolvedInput(item);
  const options = Array.isArray(input.options) ? input.options : [];
  return options.flatMap((option) => {
    const record = asRecord(option);
    const id = stringField(record, ["optionId", "id"]);
    if (!id) return [];
    return [{
      id,
      label: stringField(record, ["name", "label", "optionId"]) || id,
      kind: stringField(record, ["kind"]) || undefined,
    }];
  });
}

export type PermissionOutcome = "pending" | "sending" | "running" | "allowed" | "rejected" | "done";

/** 点过确认后卡片该显示什么。选中的 option id 记在 status 上，刷新后还能对上。 */
export function permissionOutcome(input: {
  status?: string | null;
  chosenId?: string | null;
  options: Array<{ id: string; kind?: string }>;
  runStatus?: string | null;
  sending?: boolean;
}): PermissionOutcome {
  if (input.sending) return "sending";
  const status = input.chosenId || input.status || "";
  if (!status || status === "pending") return "pending";
  const option = input.options.find((entry) => entry.id === status);
  const kind = (option?.kind || (option ? "" : status)).toLowerCase();
  if (kind.includes("reject")) return "rejected";
  if (option || kind.includes("allow")) {
    const run = input.runStatus ?? "";
    return run === "running" || run === "queued" ? "running" : "allowed";
  }
  return "done";
}

interface EventTreeNode {
  item: TimelineItem;
  result?: TimelineItem;
  children: EventTreeNode[];
}

interface TreeIssue {
  kind: "missing-parent" | "self-parent" | "cycle";
  seq: number;
  callId: string | null;
  parentCallId: string;
}

// 流式过程中每次刷新都会重建树，同一个异常只报一次。
const reportedTreeIssues = new Set<string>();

function reportTreeIssues(issues: TreeIssue[]) {
  const fresh = issues.filter((issue) => {
    const key = `${issue.kind}:${issue.seq}:${issue.callId}:${issue.parentCallId}`;
    if (reportedTreeIssues.has(key)) return false;
    reportedTreeIssues.add(key);
    return true;
  });
  if (fresh.length) console.warn("[timeline] 事件的父调用异常，已挂到根级", fresh);
}

function treeIssue(node: EventTreeNode, kind: TreeIssue["kind"]): TreeIssue {
  return {
    kind,
    seq: node.item.seq,
    callId: node.item.callId,
    parentCallId: node.item.parentCallId?.trim() ?? "",
  };
}

// 环上 seq 最小的节点断开父链放到根级，其余节点照常挂在它下面。
function cycleHead(entry: EventTreeNode, links: Map<EventTreeNode, EventTreeNode>): EventTreeNode {
  let head = entry;
  for (let node = links.get(entry); node && node !== entry; node = links.get(node)) {
    if (node.item.seq < head.item.seq) head = node;
  }
  return head;
}

/** tool_use 与同 callId 的 tool_result 合并成一个节点，再按 parentCallId 在整个事件集合里挂接 */
function buildEventTree(process: TimelineItem[]): EventTreeNode[] {
  const nodes: EventTreeNode[] = [];
  const byCall = new Map<string, EventTreeNode>();
  const awaitingResult = new Map<string, EventTreeNode[]>();
  for (const item of process) {
    if (item.eventType === "tool_result") {
      const owner = item.callId ? awaitingResult.get(item.callId)?.shift() : undefined;
      if (owner) owner.result = item;
      continue;
    }
    const node: EventTreeNode = { item, children: [] };
    nodes.push(node);
    if (item.eventType !== "tool_use" || !item.callId) continue;
    if (!byCall.has(item.callId)) byCall.set(item.callId, node);
    const queue = awaitingResult.get(item.callId);
    if (queue) queue.push(node);
    else awaitingResult.set(item.callId, [node]);
  }

  const issues: TreeIssue[] = [];
  const links = new Map<EventTreeNode, EventTreeNode>();
  for (const node of nodes) {
    const parentCallId = node.item.parentCallId?.trim();
    if (!parentCallId) continue;
    const parent = byCall.get(parentCallId);
    if (parentCallId === node.item.callId) issues.push(treeIssue(node, "self-parent"));
    else if (!parent) issues.push(treeIssue(node, "missing-parent"));
    else links.set(node, parent);
  }

  // 每个节点只沿父链走一次：走到已确认的节点就停，走回本轮路径上的节点说明成环。
  const settled = new Set<EventTreeNode>();
  const walking = new Set<EventTreeNode>();
  for (const start of nodes) {
    let cursor: EventTreeNode | undefined = start;
    while (cursor && !settled.has(cursor) && !walking.has(cursor)) {
      walking.add(cursor);
      cursor = links.get(cursor);
    }
    if (cursor && walking.has(cursor)) {
      const head = cycleHead(cursor, links);
      links.delete(head);
      issues.push(treeIssue(head, "cycle"));
    }
    walking.forEach((node) => settled.add(node));
    walking.clear();
  }

  const roots: EventTreeNode[] = [];
  for (const node of nodes) (links.get(node)?.children ?? roots).push(node);
  for (const node of byCall.values()) node.children.sort((a, b) => a.item.seq - b.item.seq);
  reportTreeIssues(issues);
  return roots;
}

function todoBlock(item: TimelineItem): TimelineBlock | undefined {
  const todos = todosFromInput(resolvedInput(item));
  return todos.length ? { type: "plan", todos } : undefined;
}

function isTodoEvent(item: TimelineItem): boolean {
  return item.eventType === "todo" || (item.eventType === "plan" && !isPlanArtifactItem(item));
}

type AgentLifecycle = Map<string, TimelineItem>;

/** agent_start / agent_end 按子代理的 Agent 调用 id 归集，后到的覆盖先到的 */
function agentLifecycle(items: TimelineItem[]): AgentLifecycle {
  const lifecycle: AgentLifecycle = new Map();
  for (const item of items) {
    if (item.eventType !== "agent_start" && item.eventType !== "agent_end") continue;
    const callId = item.callId || stringField(resolvedInput(item), ["callId"]);
    if (callId) lifecycle.set(callId, item);
  }
  return lifecycle;
}

/** 工具、权限、报错会把过程说明和最后的总结分开。思考不算，避免一段回答被思考截进折叠。 */
function isWorkBoundary(item: TimelineItem): boolean {
  if (item.eventType === "text" || item.eventType === "thinking") return false;
  if (BOOKKEEPING_EVENTS.has(item.eventType) || isPlanArtifactItem(item)) return false;
  return true;
}

/** Keep late results and child events with the call that started them. */
export function splitWorkAndReply(items: TimelineItem[]) {
  const parts: { work: TimelineItem[]; text: string; source?: TimelineItem }[] = [];
  const calls = new Map<string, TimelineItem[]>();
  let work: TimelineItem[] = [];
  let text: TimelineItem[] = [];
  const flush = () => {
    const paragraph = liveAssistantText(text).trimEnd();
    if (paragraph.trim()) {
      parts.push({ work, text: paragraph, source: text[0] });
      work = [];
    }
    text = [];
  };
  for (const item of items) {
    const parent = item.parentCallId?.trim();
    if (item.eventType === "text" && !parent) {
      text.push(item);
      continue;
    }
    const owner = parent || (item.eventType === "tool_result" ? item.callId : null);
    const group = owner && calls.get(owner);
    if (!group && text.length && !parent && isWorkBoundary(item)) flush();
    const bucket = group || work;
    bucket.push(item);
    if (item.eventType === "tool_use" && item.callId) calls.set(item.callId, bucket);
  }
  if (text.length) flush();
  if (work.length || !parts.length) parts.push({ work, text: "" });
  return { parts, work: parts.flatMap(p => p.work), paragraphs: parts.map(p => p.text).filter(Boolean) };
}

export function replyLayout(items: TimelineItem[], stored: string, running: boolean) {
  const { parts, paragraphs } = splitWorkAndReply(items);
  const last = parts[parts.length - 1];
  if (running) return { before: parts.slice(0, -1), work: last.work, body: paragraphs.length ? last.text : stored };

  // Some providers persist all streamed narration, others only the final answer.
  const separate = stored && !paragraphs.includes(stored) &&
    stored !== paragraphs.join("\n\n") && stored !== paragraphs.join("").trim() &&
    stored !== liveAssistantText(items.filter(item => !item.parentCallId?.trim())).trim();
  const work = parts.flatMap(part => {
    if (!part.source || (part === last && !separate)) return part.work;
    return [...part.work, { ...part.source, content: part.text }];
  });
  return { before: [], work, body: separate ? stored : last.text };
}

function blockFromNode(node: EventTreeNode, lifecycle: AgentLifecycle): TimelineBlock | undefined {
  const { item } = node;
  if (item.eventType === "text") {
    return (item.content ?? "").trim() ? { type: "narration", item } : undefined;
  }
  if (isTodoEvent(item)) return todoBlock(item);
  if (item.eventType === "mode_change") return { type: "mode", item };
  if (item.eventType === "permission") return { type: "permission", item };
  if (item.eventType === "thinking") return (item.content ?? "").trim() ? { type: "thinking", item } : undefined;
  // 重试通知只驱动运行状态，不在过程折叠里刷成红色错误块。
  if (isRetryItem(item)) return undefined;
  if (item.eventType === "error") return (item.content || item.output || "").trim() ? { type: "error", item } : undefined;
  if (item.eventType !== "tool_use" || isBlankTool(item)) return undefined;
  const name = inferToolName(item).toLowerCase();
  if (name === "todowrite" || name.includes("todo")) return todoBlock(item);
  const pair: PairedTool = { use: item, result: node.result, incomplete: !node.result };
  if (node.children.length) pair.children = blocksFromNodes(node.children, lifecycle);
  if (isSubAgentTool(item)) {
    pair.lifecycle = item.callId ? lifecycle.get(item.callId) : undefined;
    return { type: "subagent", item: pair };
  }
  const kind = itemKind(item);
  // Keep shells that own a child timeline in their recursive renderer.
  if (isExploreKind(kind) || (kind === "shell" && !pair.children?.length)) {
    return { type: "explore", items: [{ kind: "tool", item: pair }] };
  }
  if (kind === "edit" || kind === "write") return { type: "edit", item: pair };
  if (kind === "shell") return { type: "shell", item: pair };
  return { type: "tool", item: pair };
}

export function groupTimeline(items: TimelineItem[]): TimelineBlock[] {
  const events = coalesceTimeline(items);
  const process = events.filter((item) =>
    !BOOKKEEPING_EVENTS.has(item.eventType) && !isPlanArtifactItem(item),
  );
  return blocksFromNodes(buildEventTree(process), agentLifecycle(events));
}

function blocksFromNodes(nodes: EventTreeNode[], lifecycle: AgentLifecycle): TimelineBlock[] {
  const blocks = nodes.flatMap((node) => blockFromNode(node, lifecycle) ?? []);
  // 同一层的待办只留最新一次，历史快照不再逐条成卡
  const lastTodo = blocks.reduce((last, block, index) => (block.type === "plan" ? index : last), -1);
  const paired = blocks.filter((block, index) => block.type !== "plan" || index === lastTodo);
  const merged: TimelineBlock[] = [];
  for (const block of paired) {
    if (block.type === "thinking") {
      const previous = merged.at(-1);
      if (previous?.type === "explore") previous.items.push({ kind: "thinking", item: block.item });
      else merged.push(block);
      continue;
    }
    if (block.type === "explore") {
      const leading: ExploreEntry[] = [];
      while (merged.at(-1)?.type === "thinking") {
        const pending = merged.pop();
        if (pending?.type === "thinking") leading.unshift({ kind: "thinking", item: pending.item });
      }
      const previous = merged.at(-1);
      if (previous?.type === "explore") previous.items.push(...leading, ...block.items);
      else merged.push({ type: "explore", items: [...leading, ...block.items] });
      continue;
    }
    merged.push(block);
  }
  return merged;
}
