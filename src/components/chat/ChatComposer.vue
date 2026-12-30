<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { vMotion } from "../../ui/motion";
import { ArrowUp } from "@lucide/vue";
import AgentAvatar from "../AgentAvatar.vue";
import ChatTargetSelect from "../ChatTargetSelect.vue";
import MicButton from "../dictation/MicButton.vue";
import { dictationService } from "../../dictation/dictation-service";
import { useDictationStore } from "../../stores/dictation";
import {
  listComposerRecent,
  type ComposerRecentPlace,
} from "../../stores/composer-recent-paths";
import * as backend from "../../services/backend";
import { isWebClient } from "../../services/runtime-env";
import ChatComposerField from "./ChatComposerField.vue";
import ComposerSuggestMenu, {
  type ComposerSuggestCategoryItem,
  type ComposerSuggestGroup,
  type ComposerSuggestItem,
} from "./ComposerSuggestMenu.vue";
import ContextUsageButton from "./ContextUsageButton.vue";
import ChatModePicker from "./ChatModePicker.vue";
import ComposerPlanHint from "./ComposerPlanHint.vue";
import type { ChannelGroup, ChannelInstallation, EditorSelectionContext, FeishuContact } from "../../domain/types";
import { channelSourceLabel } from "./message-speaker";
import type { SelectOption } from "../ui/select-types";
import type { ComposerFeishuChipNode, ComposerNode } from "./composer-content";
import { useAppStore } from "../../stores/app";
import { useCanvasStore } from "../../stores/canvas";
import { useRemoteStore } from "../../stores/remote";
import { useWorkflowsStore } from "../../stores/workflows";
import { isCanvasEnabled } from "./genui/block";
import { getCaretClientRect } from "./composer-caret";
import { editText, readOffsets, splitAt } from "./composer-edit";
import {
  activeComposerTrigger,
  referenceNode,
  type ComposerEntityItem,
  type ComposerSuggestCategoryId,
  type ComposerTrigger,
} from "./composer-entities";
import type { ComposerEntityKind } from "./composer-content";
import {
  SYSTEM_PICK_ID,
  composerOpenEditorsKey,
  fileSuggestId,
  parseFileSuggestId,
  pathFileName,
  type ComposerAttachOpenFile,
} from "./composer-attach-sources";
import { t } from "../../i18n";
import {
  isWorkspaceFileDrag,
  listOsDroppedEntries,
  osPathEntries,
  onWorkspaceFileDragChange,
  readWorkspaceFileDragData,
  type OsDroppedEntry,
  type WorkspaceFileDragPayload,
} from "./workspace-file-drag";
import { OS_DROP_EVENT, onOsDropHover, startOsFileDrop, type OsDropDetail } from "./os-file-drop";

const ROOT_ENTRY_CAP = 200;

const props = withDefaults(defineProps<{
  placeholder: string;
  initialNodes: ComposerNode[];
  contexts: EditorSelectionContext[];
  targetLabel: string;
  targetAvatar: string;
  targetValue?: string;
  targetOptions?: SelectOption<string>[];
  allowTargetChange?: boolean;
  footerMode?: "always" | "focus";
  canSend?: boolean;
  disabled?: boolean;
  /** 可点选复制，不能编辑；不走 disabled 灰显。 */
  readonly?: boolean;
  usagePlacement?: "up" | "down";
  showContextUsage?: boolean;
  /** 嵌在别的表单里时用 div，避免再套一层 form。 */
  embedded?: boolean;
  /** 是否在级联一级菜单展示系统文件/文件夹选择入口。 */
  allowFilePicker?: boolean;
  /** 最近打开隔离场景；工作台再按 projectId 分桶。 */
  recentPlace?: ComposerRecentPlace;
  /** 关联项目；用于工作区根列表与 workbench 最近隔离。 */
  projectId?: string | null;
  /** 这份输入框对应的草稿键。切走后父组件的当前键会变，卸载时仍写回这一份。 */
  draftKey?: string;
  /** 传入会话 id 时显示模式选择与计划提示行（只读 / 预览场景不传）。 */
  modeSessionId?: string;
  /** 主输入框开启系统听写；历史气泡等不要传。 */
  dictation?: boolean;
  /** false 时 Enter 插入换行，不触发提交（仅创建任务弹窗等）。 */
  enterToSubmit?: boolean;
  /** 历史提问：输入法确认用的那下回车也发送。 */
  submitOnComposeConfirm?: boolean;
  /** @ 一级菜单展示集成。默认真；只读描述等不需要时可关。 */
  allowFeishu?: boolean;
}>(), {
  modeSessionId: "",
  targetValue: "",
  targetOptions: () => [],
  allowTargetChange: true,
  footerMode: "always",
  canSend: true,
  disabled: false,
  readonly: false,
  usagePlacement: "up",
  showContextUsage: true,
  embedded: false,
  allowFilePicker: false,
  recentPlace: "chat",
  projectId: null,
  dictation: false,
  enterToSubmit: true,
  submitOnComposeConfirm: false,
  allowFeishu: true,
});

const emit = defineEmits<{
  change: [nodes: ComposerNode[], draftKey?: string];
  submit: [];
  "paste-image": [files: File[]];
  "paste-os-files": [entries: OsDroppedEntry[]];
  "target-change": [value: string];
  "drop-workspace-file": [file: WorkspaceFileDragPayload];
  "drop-os-files": [entries: OsDroppedEntry[]];
  "pick-files-or-folders": [];
  "attach-file-context": [file: ComposerAttachOpenFile];
}>();

const store = useAppStore();
const canvas = useCanvasStore();
const workflows = useWorkflowsStore();
const dictationStore = useDictationStore();
const remote = useRemoteStore();
const dictationTargetId = `composer-${crypto.randomUUID()}`;
const rootEl = ref<HTMLElement | null>(null);
/** 远程主机上没有发消息权限（或断线）时，整个输入框锁住并在占位符里说明原因。 */
const remoteLockTip = computed(() => remote.lockTip("taskCreate"));
const isDisabled = computed(() => props.disabled || Boolean(remoteLockTip.value));
const showDictation = computed(() => props.dictation && dictationStore.visible && !isDisabled.value);
const dropOver = ref(false);
const suggestTrigger = ref<ComposerTrigger | null>(null);
const suggestMenu = ref<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
const suggestAnchor = ref<{ left: number; top: number; bottom: number; width?: number } | null>(null);
/** 发送旁 + 打开引用菜单时锚在 + 按钮，不用文档里其它选区。 */
const suggestFromAttach = ref(false);
const workspaceRootItems = ref<ComposerSuggestItem[]>([]);
const feishuContacts = ref<{ enabled: boolean; contacts: FeishuContact[] }>({ enabled: false, contacts: [] });
const channelGroups = ref<Record<string, ChannelGroup[]>>({});
const channelInstallations = ref<ChannelInstallation[]>([]);
const injectedOpenEditors = inject(composerOpenEditorsKey, null);
let treeDropOver = false;
let osDropOver = false;

function composerRoot() {
  const host = rootEl.value;
  if (host instanceof HTMLElement) return host;
  return (host as { $el?: HTMLElement } | null)?.$el ?? null;
}

function syncDropOver() {
  dropOver.value = treeDropOver || osDropOver;
}

const stopDragWatch = onWorkspaceFileDragChange((state) => {
  treeDropOver = state.over === "composer" && state.target === composerRoot() && !isDisabled.value && !props.readonly;
  syncDropOver();
});
const stopOsHover = onOsDropHover((zone) => {
  const root = composerRoot();
  osDropOver = Boolean(zone && zone === root && !isDisabled.value && !props.readonly);
  syncDropOver();
});

function focusDropPoint(x: number, y: number) {
  const root = field.value?.getEditorEl();
  if (!root || isDisabled.value || props.readonly) return;
  const point = document.caretPositionFromPoint?.(x, y);
  const range = point ? null : document.caretRangeFromPoint?.(x, y);
  const node = point?.offsetNode ?? range?.startContainer;
  const offset = point?.offset ?? range?.startOffset;
  if (!node || offset == null || !root.contains(node)) {
    field.value?.focusEnd();
    return;
  }
  root.focus();
  const chip = (node instanceof Element ? node : node.parentElement)?.closest(".composer-chip");
  if (chip?.parentNode === root) {
    const rect = chip.getBoundingClientRect();
    window.getSelection()?.collapse(root, Array.prototype.indexOf.call(root.childNodes, chip) + Number(x >= rect.left + rect.width / 2));
  } else window.getSelection()?.collapse(node, offset);
}

function onNativeOsDrop(event: Event) {
  const paths = (event as CustomEvent<OsDropDetail>).detail?.paths ?? [];
  event.stopPropagation();
  osDropOver = false;
  syncDropOver();
  if (!paths.length || isDisabled.value || props.readonly) return;
  const { x, y } = (event as CustomEvent<OsDropDetail>).detail;
  focusDropPoint(x, y);
  const entries = osPathEntries(paths);
  field.value?.beginExternalDrop();
  requestAnimationFrame(() => {
    emit("drop-os-files", entries);
  });
}

onMounted(() => {
  document.addEventListener("selectionchange", onCaretMove);
  startOsFileDrop();
  composerRoot()?.addEventListener(OS_DROP_EVENT, onNativeOsDrop);
});
onBeforeUnmount(() => {
  document.removeEventListener("selectionchange", onCaretMove);
  stopDragWatch();
  stopOsHover();
  composerRoot()?.removeEventListener(OS_DROP_EVENT, onNativeOsDrop);
});

function suggestItem(item: ComposerEntityItem): ComposerSuggestItem {
  let leading: ComposerSuggestItem["leading"] = "bot";
  if (item.kind === "skill") leading = "sparkles";
  if (item.kind === "mcp") leading = "mcp";
  if (item.kind === "task") leading = "hash";
  if (item.kind === "requirement") leading = "requirement";
  if (item.kind === "session") leading = "session";
  if (item.kind === "workflow") leading = "workflow";
  if (item.kind === "automation") leading = "automation";
  return {
    id: item.id,
    kind: item.kind,
    label: item.label,
    description: item.description,
    avatar: item.avatar,
    owner: item.owner,
    leading,
  };
}

function fileSuggestItem(file: {
  workspaceId: string;
  path: string;
  isDirectory?: boolean;
  description?: string;
}): ComposerSuggestItem {
  const isDirectory = Boolean(file.isDirectory);
  return {
    id: fileSuggestId(file.workspaceId, file.path),
    kind: "file",
    label: pathFileName(file.path),
    description: file.description ?? file.path,
    leading: isDirectory ? "folder" : "file",
    isDirectory,
  };
}

function buildFileGroups(): ComposerSuggestGroup[] {
  const groups: ComposerSuggestGroup[] = [
    {
      id: "system",
      label: "",
      items: [{
        id: SYSTEM_PICK_ID,
        kind: "file",
        label: t("chat.context.pickFromSystem"),
        leading: "picker",
      }],
    },
  ];
  const recent = listComposerRecent(props.recentPlace, props.projectId).map((item) =>
    fileSuggestItem({
      workspaceId: item.workspaceId,
      path: item.path,
      isDirectory: item.isDirectory,
      description: item.path,
    }),
  );
  if (recent.length) {
    groups.push({ id: "recent", label: t("chat.context.recentFiles"), items: recent });
  }
  const openEditors = (injectedOpenEditors?.value ?? []).map((item) =>
    fileSuggestItem({
      workspaceId: item.workspaceId,
      path: item.path,
      isDirectory: item.isDirectory,
    }),
  );
  if (openEditors.length) {
    groups.push({ id: "open", label: t("chat.context.openEditors"), items: openEditors });
  }
  if (workspaceRootItems.value.length) {
    groups.push({
      id: "workspace",
      label: t("chat.context.workspaceFiles"),
      items: workspaceRootItems.value,
    });
  }
  return groups;
}

async function refreshWorkspaceRoots() {
  if (!props.allowFilePicker || !props.projectId) {
    workspaceRootItems.value = [];
    return;
  }
  const workspaces = (store.data?.workspaces ?? []).filter((item) => item.projectId === props.projectId);
  if (!workspaces.length) {
    workspaceRootItems.value = [];
    return;
  }
  const multi = workspaces.length > 1;
  const items: ComposerSuggestItem[] = [];
  for (const workspace of workspaces) {
    if (items.length >= ROOT_ENTRY_CAP) break;
    try {
      const entries = await backend.listWorkspaceDirectory(workspace.id);
      for (const entry of entries) {
        if (items.length >= ROOT_ENTRY_CAP) break;
        items.push(fileSuggestItem({
          workspaceId: workspace.id,
          path: entry.path,
          isDirectory: entry.isDirectory,
          description: multi ? `${workspace.name} · ${entry.path}` : entry.path,
        }));
      }
    } catch {
      // 单个工作区列失败时跳过，其它继续
    }
  }
  workspaceRootItems.value = items;
}

watch(
  () => [suggestTrigger.value, props.projectId, props.allowFilePicker] as const,
  ([trigger]) => {
    if (trigger && props.allowFilePicker) void refreshWorkspaceRoots();
  },
);

watch(
  () => suggestTrigger.value?.category,
  (category) => {
    if (category === "skill" || category === "mcp") void store.refreshResources();
  },
);

watch(
  () => Boolean(suggestTrigger.value),
  (open) => {
    if (open) void workflows.loadList().catch(() => undefined);
  },
);

async function loadFeishuContacts() {
  try {
    const [contacts, installations] = await Promise.all([
      backend.listFeishuContacts(),
      backend.listChannelInstallations(),
    ]);
    feishuContacts.value = contacts;
    const enabled = installations.filter((item) => item.enabled);
    channelInstallations.value = enabled;
    const listed = await Promise.all(enabled.map(async (item) => {
      if (item.channelType === "weixin") return [item.id, []] as const;
      const groups = await backend.listChannelGroups(item.id).catch(() => []);
      return [item.id, groups] as const;
    }));
    channelGroups.value = Object.fromEntries(listed);
  } catch {
    feishuContacts.value = { enabled: false, contacts: [] };
    channelInstallations.value = [];
    channelGroups.value = {};
  }
}

watch(
  () => [suggestTrigger.value, props.allowFeishu] as const,
  ([trigger, allowed]) => {
    if (trigger && allowed) void loadFeishuContacts();
  },
);

function feishuSuggestItems(): ComposerSuggestItem[] {
  return feishuContacts.value.contacts.map((contact) => {
    const name = contact.displayName?.trim();
    const tail = contact.openId.slice(-6);
    const recent = contact.sessionTitle?.trim()
      ? t("chat.feishu.recent", { title: contact.sessionTitle.trim() })
      : "";
    return {
      id: `feishu:${contact.installationId}:${contact.openId}`,
      kind: "feishu",
      label: name || t("chat.feishu.unnamed", { tail }),
      description: [contact.installationName, contact.openId, recent].filter(Boolean).join(" · "),
      leading: "feishu",
    };
  });
}

function groupSuggestItems(installationId: string, installationName: string): ComposerSuggestItem[] {
  return (channelGroups.value[installationId] ?? []).map((group) => {
    const name = group.displayName?.trim();
    const note = group.note?.trim();
    const tail = group.chatId.slice(-6);
    return {
      id: `feishu:${installationId}:${group.chatId}`,
      kind: "feishu",
      label: name || note || t("chat.feishu.unnamed", { tail }),
      description: [installationName, t("chat.context.groups"), note && name ? note : "", group.chatId].filter(Boolean).join(" · "),
      leading: "feishu",
    };
  });
}

function integrationSections(
  id: string,
  label: string,
  channelType: ChannelInstallation["channelType"],
  people: ComposerSuggestItem[],
  chats: ComposerSuggestItem[],
): ComposerSuggestGroup[] {
  if (people.length && !chats.length) {
    return [{ id, drillId: id, label, channelType, items: people }];
  }
  const sections: ComposerSuggestGroup[] = [];
  if (people.length) {
    sections.push({
      id: `${id}:people`,
      drillId: id,
      drillLabel: label,
      label: t("chat.context.direct"),
      channelType,
      items: people,
    });
  }
  if (chats.length) {
    sections.push({
      id: `${id}:groups`,
      drillId: id,
      drillLabel: label,
      label: t("chat.context.groups"),
      channelType,
      items: chats,
    });
  }
  if (!sections.length) {
    sections.push({ id, drillId: id, drillLabel: label, label, channelType, items: [] });
  }
  return sections;
}

function automationTriggerLabel(triggerType: string) {
  const type = triggerType === "interval" ? "schedule" : triggerType;
  const key = `automation.trigger.${type}`;
  const label = t(key);
  return label === key ? triggerType : label;
}

const suggestCategories = computed<ComposerSuggestCategoryItem[]>(() => {
  const data = store.data;
  const currentSessionId = props.modeSessionId;
  const entities: ComposerEntityItem[] = [
    ...(data?.agents ?? []).map((item) => ({
      id: item.id,
      kind: "agent" as const,
      label: item.name,
      description: item.description || item.model,
      avatar: item.avatar,
      group: "agents",
    })),
    ...(data?.squads ?? []).map((item) => ({
      id: item.id,
      kind: "squad" as const,
      label: item.name,
      description: item.description,
      avatar: "队",
      group: "squads",
    })),
    ...(data?.resources ?? [])
      .filter((item) => item.kind === "skill" && item.enabled)
      .map((item) => ({
        id: item.id,
        kind: "skill" as const,
        label: item.name,
        description: item.description,
        owner: item.owner || "multara",
        group: "skills",
      })),
    ...(data?.resources ?? [])
      .filter((item) => item.kind === "mcp" && item.enabled)
      .map((item) => ({
        id: item.id,
        kind: "mcp" as const,
        label: item.name,
        description: item.description || item.summary,
        owner: item.owner || "multara",
        group: "mcp",
      })),
    ...(data?.tasks ?? []).map((item) => ({
      id: item.id,
      kind: "task" as const,
      label: item.title,
      description: t(`tasks.status.${item.status}`),
      group: "tasks",
    })),
    ...(data?.projects ?? []).map((item) => ({
      id: item.id,
      kind: "requirement" as const,
      label: item.name,
      description: item.note,
      group: "requirements",
    })),
    ...workflows.list.map((item) => ({
      id: item.id,
      kind: "workflow" as const,
      label: item.name,
      description: item.description,
      group: "workflows",
    })),
    ...(data?.automations ?? []).map((item) => ({
      id: item.id,
      kind: "automation" as const,
      label: item.name,
      description: automationTriggerLabel(item.triggerType),
      group: "automations",
    })),
  ];
  const group = (id: string, label: string) => ({
    id,
    label,
    items: entities.filter((item) => item.group === id).map(suggestItem),
  });
  // 一级顺序：文件 / 会话，再是原有 @ 分类。Issue / Pull Request 尚未接入，先不放进菜单。
  const categories: ComposerSuggestCategoryItem[] = [];
  if (props.allowFilePicker) {
    categories.push({
      id: "file",
      label: t("chat.context.files"),
      groups: buildFileGroups(),
      emptyText: t("chat.context.filesEmpty"),
    });
  }
  categories.push(
    {
      id: "session",
      label: t("chat.context.sessions"),
      groups: [],
      emptyText: t("chat.context.sessionsEmpty"),
    },
    { id: "agent", label: t("chat.context.agents"), groups: [group("agents", t("nav.agents")), group("squads", t("nav.squads"))] },
    { id: "skill", label: t("chat.context.skills"), groups: [group("skills", "Skills")] },
    { id: "mcp", label: t("chat.context.mcp"), groups: [group("mcp", t("nav.mcp"))], emptyText: t("chat.context.mcpEmpty") },
    { id: "task", label: t("chat.context.tasks"), groups: [group("tasks", t("chat.context.tasks"))] },
    { id: "requirement", label: t("chat.context.requirements"), groups: [group("requirements", t("chat.context.requirements"))] },
    {
      id: "workflow",
      label: t("chat.context.workflows"),
      groups: [group("workflows", t("chat.context.workflows"))],
      emptyText: t("chat.context.workflowsEmpty"),
    },
    {
      id: "automation",
      label: t("chat.context.automations"),
      groups: [group("automations", t("chat.context.automations"))],
      emptyText: t("chat.context.automationsEmpty"),
    },
  );
  // 「添加上下文 → Canvas...」（R15）：不产生附件，选中即打开或聚焦；页面内容只能经 __multara/context 进上下文
  const canvasOn = isCanvasEnabled(data?.settings);
  // 懒加载：菜单打开时这个会话的列表还没拉过就去拉，拉回来菜单自动刷新
  if (canvasOn && currentSessionId && !canvas.isLoaded(currentSessionId)) void canvas.refresh(currentSessionId);
  if (canvasOn && currentSessionId) {
    const running = canvas.listFor(currentSessionId).map((item): ComposerSuggestItem => ({
      id: `canvas-instance:${item.instanceId}`,
      kind: "canvas",
      label: item.title,
      description: item.status || item.canvasId,
      leading: "canvas",
    }));
    const available = (canvas.available[currentSessionId] ?? []).map((item): ComposerSuggestItem => ({
      id: `canvas-def:${item.canvasId}`,
      kind: "canvas",
      label: item.title,
      description: item.description || item.canvasId,
      leading: "canvas",
    }));
    categories.push({
      id: "canvas",
      label: t("canvas.menu"),
      groups: [
        { id: "canvas-running", label: t("canvas.menuRunning"), items: running },
        { id: "canvas-available", label: t("canvas.menuAvailable"), items: available },
      ],
      emptyText: t("canvas.menuEmpty"),
    });
  }
  const listedGroups = Object.values(channelGroups.value).some((items) => items.length);
  if (props.allowFeishu && (channelInstallations.value.length || feishuContacts.value.contacts.length || listedGroups)) {
    const people = feishuSuggestItems();
    const known = new Set(channelInstallations.value.map((item) => item.id));
    const groups = channelInstallations.value.flatMap((installation) => {
      const label = installation.name.trim() || channelSourceLabel(installation.channelType);
      return integrationSections(
        installation.id,
        label,
        installation.channelType,
        people.filter((item) => item.id.startsWith(`feishu:${installation.id}:`)),
        groupSuggestItems(installation.id, label),
      );
    });
    for (const contact of feishuContacts.value.contacts) {
      if (known.has(contact.installationId)) continue;
      known.add(contact.installationId);
      const label = contact.installationName.trim() || t("chat.context.feishu");
      groups.push(...integrationSections(
        contact.installationId,
        label,
        "feishu",
        people.filter((item) => item.id.startsWith(`feishu:${contact.installationId}:`)),
        [],
      ));
    }
    const several = new Set(groups.map((item) => item.drillId || item.id)).size > 1;
    categories.push({
      id: "integration",
      label: t("chat.context.integrations"),
      groups: several
        ? groups
        : groups.map((item) => ({
          ...item,
          drillId: undefined,
          label: groups.length === 1 && !item.id.endsWith(":groups") ? "" : item.label,
        })),
      emptyText: t("chat.feishu.empty"),
      drill: several,
    });
  }
  return categories;
});

function composerBox() {
  const host = rootEl.value;
  const root = host instanceof HTMLElement
    ? host
    : (host as { $el?: HTMLElement } | null)?.$el ?? null;
  return root?.getBoundingClientRect() ?? null;
}

function composerFieldEl() {
  return composerRoot()?.querySelector<HTMLElement>(".composer-field") ?? null;
}

function selectionInComposerField(fieldEl: HTMLElement) {
  const selection = window.getSelection();
  if (!selection?.rangeCount) return false;
  const node = selection.getRangeAt(0).commonAncestorContainer;
  const element = node.nodeType === Node.ELEMENT_NODE
    ? (node as Element)
    : node.parentElement;
  return Boolean(element && fieldEl.contains(element));
}

function anchorFromRect(rect: DOMRect, width = 160) {
  return {
    left: rect.left,
    top: rect.top,
    bottom: rect.bottom,
    width,
  };
}

async function refreshSuggestAnchor() {
  await nextTick();
  if (!suggestTrigger.value) {
    suggestAnchor.value = null;
    return;
  }
  const root = composerRoot();
  const fieldEl = composerFieldEl();
  if (suggestFromAttach.value) {
    const attachEl = root?.querySelector<HTMLElement>("[data-composer-attach]");
    const attachRect = attachEl?.getBoundingClientRect();
    if (attachRect) {
      suggestAnchor.value = anchorFromRect(attachRect, Math.max(attachRect.width, 160));
      return;
    }
  }
  const caret = getCaretClientRect();
  if (caret && fieldEl && selectionInComposerField(fieldEl)) {
    const box = composerBox();
    suggestAnchor.value = {
      left: caret.left,
      // 向上展开时贴着整个输入框，避免最后一行被输入框挡住
      top: box ? Math.min(caret.top, box.top) : caret.top,
      bottom: caret.bottom,
      width: Math.max(caret.width, 160),
    };
    return;
  }
  const fieldRect = fieldEl?.getBoundingClientRect();
  suggestAnchor.value = fieldRect
    ? anchorFromRect(fieldRect, Math.min(fieldRect.width, 280))
    : null;
}

function onDragOver(event: DragEvent) {
  if (isDisabled.value || props.readonly) return;
  if (!isWorkspaceFileDrag(event.dataTransfer) && !event.dataTransfer?.types.includes("text/uri-list")) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
  dropOver.value = true;
}

function onDragLeave(event: DragEvent) {
  const current = event.currentTarget as HTMLElement | null;
  const next = event.relatedTarget as Node | null;
  if (current && next && current.contains(next)) return;
  dropOver.value = false;
}

function onDrop(event: DragEvent) {
  dropOver.value = false;
  if (isDisabled.value || props.readonly) {
    event.preventDefault();
    return;
  }
  const fromTree = readWorkspaceFileDragData(event.dataTransfer);
  if (fromTree) {
    event.preventDefault();
    event.stopPropagation();
    focusDropPoint(event.clientX, event.clientY);
    emit("drop-workspace-file", fromTree);
    return;
  }
  // 与 dragover 同一判定，避免只认 files.length 而漏掉 uri-list / 文件夹
  if (!isWorkspaceFileDrag(event.dataTransfer)) return;
  event.preventDefault();
  event.stopPropagation();
  // dataTransfer 在 handler 返回后可能被清空；先快照。
  // beginExternalDrop 会在下一帧还原 contenteditable（清掉系统默认插入），
  // 必须等还原后再通知父组件插 chip，否则 chip 会被一并清掉。
  focusDropPoint(event.clientX, event.clientY);
  const entries = listOsDroppedEntries(event.dataTransfer);
  field.value?.beginExternalDrop();
  requestAnimationFrame(() => {
    emit("drop-os-files", entries);
  });
}

let triggerOffset = 0;

function updateTrigger(nodes: ComposerNode[]) {
  const root = field.value?.getEditorEl();
  const offsets = root && readOffsets(root);
  if (!offsets || offsets.start !== offsets.end || document.activeElement !== root || field.value?.isComposing()) {
    closeSuggest();
    return;
  }
  triggerOffset = offsets.start;
  const prefix = editText(nodes).slice(0, triggerOffset).replaceAll("\ufffc", " ");
  suggestTrigger.value = activeComposerTrigger(prefix);
  void refreshSuggestAnchor();
}

function onCaretMove() {
  if (suggestFromAttach.value || !suggestTrigger.value) return;
  const root = field.value?.getEditorEl();
  if (!root || document.activeElement !== root) return;
  const offsets = readOffsets(root);
  if (!offsets || offsets.start !== triggerOffset || offsets.end !== triggerOffset) {
    updateTrigger(field.value?.snapshot() ?? []);
  }
}

function onComposerChange(nodes: ComposerNode[]) {
  emit("change", nodes, props.draftKey);
  suggestFromAttach.value = false;
  updateTrigger(nodes);
}

function replaceSuggestion(insert: ComposerNode[]) {
  const trigger = suggestTrigger.value;
  if (!trigger || !field.value) return;
  const nodes = field.value.snapshot();
  const token = suggestFromAttach.value ? "" : trigger.symbol + trigger.query;
  const start = triggerOffset - token.length;
  if (start < 0 || editText(nodes).slice(start, triggerOffset) !== token) return;
  const { before } = splitAt(nodes, start);
  const { after } = splitAt(nodes, triggerOffset);
  if (insert.length && !/^\s/.test(editText(after))) insert.push({ type: "text", value: " " });
  field.value.applyEdit([...before, ...insert, ...after], start + editText(insert).length);
}

const ENTITY_KINDS = new Set<ComposerEntityKind>([
  "agent", "squad", "skill", "mcp", "task", "requirement", "session", "workflow", "automation",
]);

function stripSuggestTrigger() {
  if (!suggestFromAttach.value) replaceSuggestion([]);
}

async function onSuggestSelect(item: ComposerSuggestItem) {
  const trigger = suggestTrigger.value;
  if (!trigger) return;
  if (item.id === SYSTEM_PICK_ID) {
    stripSuggestTrigger();
    closeSuggest();
    pickFromSystem();
    return;
  }
  if (item.kind === "canvas") {
    stripSuggestTrigger();
    closeSuggest();
    const sessionId = props.modeSessionId;
    if (!sessionId) return;
    // 不插附件（R15）：只打开或聚焦。失败要说出来，不能静默
    try {
      if (item.id.startsWith("canvas-instance:")) {
        const instanceId = item.id.slice("canvas-instance:".length);
        const target = canvas.listFor(sessionId).find((entry) => entry.instanceId === instanceId);
        await canvas.show(target?.sessionId ?? sessionId, instanceId);
      } else if (item.id.startsWith("canvas-def:")) {
        await canvas.openRegistered(sessionId, item.id.slice("canvas-def:".length));
      }
      store.reportComposerNotice(t("canvas.opened", { title: item.label }), "", sessionId);
    } catch (cause) {
      store.reportComposerNotice(
        cause instanceof Error ? cause.message : String(cause),
        "",
        sessionId,
      );
    }
    await nextTick();
    field.value?.focus();
    return;
  }
  if (item.kind === "feishu") {
    const body = item.id.slice("feishu:".length);
    const splitAt = body.indexOf(":");
    const installationId = splitAt < 0 ? "" : body.slice(0, splitAt);
    const openId = splitAt < 0 ? "" : body.slice(splitAt + 1);
    if (!installationId || !openId) return;
    const chip: ComposerFeishuChipNode = {
      type: "chip",
      id: item.id,
      feishu: true,
      installationId,
      openId,
      label: item.label,
      detail: item.description ?? "",
    };
    replaceSuggestion([chip]);
    closeSuggest();
    return;
  }
  if (item.kind === "file") {
    const parsed = parseFileSuggestId(item.id);
    if (!parsed) return;
    stripSuggestTrigger();
    closeSuggest();
    emit("attach-file-context", {
      workspaceId: parsed.workspaceId,
      path: parsed.path,
      isDirectory: item.isDirectory,
    });
    await nextTick();
    field.value?.focus();
    return;
  }
  if (!ENTITY_KINDS.has(item.kind as ComposerEntityKind)) return;
  const entity: ComposerEntityItem = {
    id: item.id,
    kind: item.kind as ComposerEntityKind,
    label: item.label,
    description: item.description,
    avatar: item.avatar,
    group: "",
  };
  replaceSuggestion([item.id.startsWith("command:")
    ? { type: "text", value: item.label }
    : referenceNode(entity)]);
  closeSuggest();
}

function closeSuggest() {
  suggestFromAttach.value = false;
  suggestTrigger.value = null;
  suggestAnchor.value = null;
}

function onSuggestCategoryAction(action: "pick-files-or-folders") {
  closeSuggest();
  if (action === "pick-files-or-folders") pickFromSystem();
}

const webFileInput = ref<HTMLInputElement | null>(null);

/** 网页端没有主机文件对话框：用浏览器选图（手机可拍照），交给宿主的粘贴图片流程上传 */
function pickFromSystem() {
  if (!isWebClient()) {
    emit("pick-files-or-folders");
    return;
  }
  // 必须在点击手势的同步栈里触发，前面不能有 await
  webFileInput.value?.click();
}

function onWebFilesPicked(event: Event) {
  const input = event.target as HTMLInputElement;
  const files = Array.from(input.files ?? []);
  input.value = "";
  if (files.length) emit("paste-image", files);
}

/** 发送旁 + 打开与 @ 相同的引用面板；再点一次关闭 */
function openAttachMenu(defaultCategory: ComposerSuggestCategoryId = "file") {
  if (isDisabled.value || props.readonly) return;
  if (suggestTrigger.value) {
    closeSuggest();
    return;
  }
  const category = suggestCategories.value.some((item) => item.id === defaultCategory)
    ? defaultCategory
    : (suggestCategories.value[0]?.id ?? "agent");
  const root = field.value?.getEditorEl();
  triggerOffset = (root && readOffsets(root))?.start ?? editText(field.value?.snapshot() ?? []).length;
  suggestFromAttach.value = true;
  suggestTrigger.value = { symbol: "@", category, query: "" };
  void refreshSuggestAnchor();
}

function onComposerKeydown(event: KeyboardEvent) {
  if (!suggestTrigger.value) return;
  if (event.isComposing || event.keyCode === 229 || field.value?.isComposing()) return;
  if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) {
    if (event.key.startsWith("Arrow") || event.key === "Enter") closeSuggest();
    return;
  }
  suggestMenu.value?.handleKeydown(event);
}

const field = ref<{
  focus: () => void;
  focusEnd: () => void;
  clear: () => void;
  insertChip: (item: EditorSelectionContext) => void;
  insertMissing: (items: EditorSelectionContext[]) => void;
  insertText: (value: string) => void;
  restore: (nodes: ComposerNode[]) => void;
  applyEdit: (nodes: ComposerNode[], caret: number) => void;
  snapshot: () => ComposerNode[];
  serialize: () => { text: string; nodes: ComposerNode[]; empty: boolean };
  isEmpty: () => boolean;
  beginExternalDrop: () => void;
  getEditorEl: () => HTMLElement | null;
  notifyChange: () => void;
  isComposing: () => boolean;
} | null>(null);

async function onSubmit() {
  // 发送时强制关掉 @/#/ 浮层（清空输入有时来不及触发 change，Teleport 会留在 body）
  closeSuggest();
  if (remoteLockTip.value) return;
  if (showDictation.value) {
    await dictationService.stopBeforeSubmit(dictationTargetId);
  }
  emit("submit");
}

const selectedTarget = computed({
  get: () => props.targetValue,
  set: (value: string) => emit("target-change", value),
});

defineExpose({
  focus: () => field.value?.focus(),
  focusEnd: () => field.value?.focusEnd(),
  clear: () => {
    closeSuggest();
    field.value?.clear();
  },
  insertChip: (item: EditorSelectionContext) => field.value?.insertChip(item),
  insertMissing: (items: EditorSelectionContext[]) => field.value?.insertMissing(items),
  insertText: (value: string) => field.value?.insertText(value),
  restore: (nodes: ComposerNode[]) => field.value?.restore(nodes),
  snapshot: () => field.value?.snapshot() ?? [],
  serialize: () =>
    field.value?.serialize() ?? { text: "", nodes: [] as ComposerNode[], empty: true },
  isEmpty: () => field.value?.isEmpty() ?? true,
  openAttachMenu,
});
</script>

<template>
  <component
    :is="embedded ? 'div' : 'form'"
    ref="rootEl"
    class="chat-composer"
    :data-workspace-drop="isDisabled || readonly ? 'disabled-composer' : 'composer'"
    @composer-drop-point="focusDropPoint($event.detail.x, $event.detail.y)"
    :class="{
      'footer-on-focus': footerMode === 'focus',
      'is-drop-over': dropOver,
      'is-disabled': isDisabled,
      'is-readonly': readonly,
    }"
    @submit.prevent="onSubmit"
    @keydown.capture="onComposerKeydown"
    @dragover.capture="onDragOver"
    @dragleave="onDragLeave"
    @drop.capture="onDrop"
  >
    <slot />
    <ComposerPlanHint v-if="modeSessionId" :session-id="modeSessionId" />
    <div v-motion="'fade'" v-if="dropOver" class="composer-drop-overlay" aria-hidden="true">
      <span>{{ t("chat.dropToAttach") }}</span>
    </div>
    <ComposerSuggestMenu
      v-if="suggestTrigger"
      ref="suggestMenu"
      :categories="suggestCategories"
      :default-category="suggestTrigger.category"
      :query="suggestTrigger.query"
      :exclude-session-id="modeSessionId"
      :anchor="suggestAnchor"
      aria-label="插入引用"
      @category-action="onSuggestCategoryAction"
      @close="closeSuggest"
      @select="onSuggestSelect"
    />
    <ChatComposerField
      ref="field"
      :placeholder="remoteLockTip || placeholder"
      :initial-nodes="initialNodes"
      :contexts="contexts"
      :disabled="isDisabled"
      :readonly="readonly"
      :enter-to-submit="enterToSubmit"
      :submit-on-compose-confirm="submitOnComposeConfirm"
      @change="onComposerChange"
      @submit="onSubmit"
      @paste-image="emit('paste-image', $event)"
      @paste-os-files="emit('paste-os-files', $event)"
    />
    <input
      v-if="isWebClient()"
      ref="webFileInput"
      type="file"
      accept="image/*"
      multiple
      hidden
      @change="onWebFilesPicked"
    />
    <div class="composer-footer">
      <div class="composer-footer-start">
        <label class="target-picker">
          <ChatTargetSelect
            v-if="allowTargetChange && targetOptions.length"
            v-model="selectedTarget"
            variant="ghost"
            size="sm"
            :options="targetOptions"
            aria-label="选择要询问的智能体或小队"
          />
          <template v-else>
            <AgentAvatar :value="targetAvatar" :name="targetLabel" :size="22" />
            <span>{{ targetLabel }}</span>
          </template>
        </label>
        <ChatModePicker v-if="modeSessionId" :session-id="modeSessionId" />
      </div>
      <slot name="tools" />
      <div class="composer-actions">
        <ContextUsageButton v-if="showContextUsage" :placement="usagePlacement" />
        <MicButton
          v-if="showDictation"
          :target-id="dictationTargetId"
          :get-editor="() => field?.getEditorEl() ?? null"
          :notify-change="() => field?.notifyChange()"
          :is-composing="() => field?.isComposing() ?? false"
        />
        <slot name="actions">
          <UiButton class="ds-send-button send-button" type="submit" :disabled="isDisabled || !canSend" tip="发送">
            <ArrowUp :size="16" />
          </UiButton>
        </slot>
      </div>
    </div>
  </component>
</template>
