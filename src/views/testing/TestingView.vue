<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Plus, Play, Copy, History, Pencil, Trash2, X, ChevronRight, SlidersHorizontal } from "@lucide/vue";
import SegmentedTabs from "../../components/ui/SegmentedTabs.vue";
import TestSettings from "./TestSettings.vue";
import { changedSettings, defaultsFor, modeLabel } from "./plan-settings";
import UiModal from "../../components/ui/UiModal.vue";
import ChatTargetSelect from "../../components/ChatTargetSelect.vue";
import { buildChatTargetOptions } from "../../components/chat/chat-target-options";
import UiDirectoryTable from "../../components/ui/UiDirectoryTable.vue";
import { FileText, Map as MapIcon, RotateCw, Video } from "@lucide/vue";
import TestRecording from "./TestRecording.vue";
import TestReport from "./TestReport.vue";
import ResultMap from "./ResultMap.vue";
import { onAppEvent } from "../../dev/dev-events";
import { locale } from "../../i18n";
import { defaultGoal, tt } from "./words";
import TestingChat from "./TestingChat.vue";
import { pathLines } from "./trace";
import { invoke } from "../../services/dev-backend";
import DevicePanel from "../../components/workbench/DevicePanel.vue";
import { confirmDialog } from "../../components/ui/confirm-dialog";
import { floatDevice } from "../../stores/device-float";
import { useAppStore } from "../../stores/app";
import {
  downloadPercent,
  envGap,
  formatBytes,
  installHistory,
  installPercent,
  installRequest,
  installStatus,
  pushInstallNote,
  requiredEngines,
  type EnvGap,
  type InstallFeed,
  type InstallMeter,
  type InstallNote,
  type InstallStep,
  type WebEnv,
} from "./environment";
import { listHostDevices, type HostDevice } from "../../services/backend";
import {
  state as s,
  uid,
  load,
  save,
  active,

  fresh,
  enqueue,
  cancel,
  data,
  validate,
  pump,
  type Persona,
  type Plan,
  type Run,
} from "./runner";
const app = useAppStore();
const advanced = ref(false);
const testingAgents = computed(() =>
  buildChatTargetOptions(
    app.data?.agents ?? [],
    [],
    (name) => name,
    app.data?.runtimes ?? [],
  ),
);
const testingTarget = computed({
  get: () => "agent:" + (draft.value.agentId || "miku"),
  set: (value: string) => {
    if (value.startsWith("agent:")) draft.value.agentId = value.slice(6);
  },
});
function recommended(platform: string) {
  const profiles = s.personas.filter((p) => p.platform === platform);
  const pick =
    platform === "web"
      ? (profiles.find((p) => p.device.name?.includes("Chromium")) ??
        profiles[0])
      : profiles[0];
  return pick ? [pick.id] : [];
}
function defaults() {
  if (
    !draft.value.devices.length &&
    draft.value.platform !== "web" &&
    targets.value.length === 1
  )
    draft.value.devices = [targets.value[0].value];
}
function changePlatform(next: string) {
  if (draft.value.platform === next) return;
  draft.value.platform = next;
  const { name, version, project, platform, goal, agentId, id, repeat, record } = draft.value;
  draft.value = { ...fresh(), name, version, project, platform, goal, agentId, id, repeat, record, personas: recommended(platform) };
  defaults();
}
async function backup() {
  try {
    const runs = s.runs.filter((r) => !active(r));
    const images: Record<string, string> = {};
    for (const r of runs)
      for (const step of r.steps) images[step.id] = (await data(step.id)) || "";
    download({
      format: "multara-testing-1",
      plans: s.plans,
      personas: s.personas,
      runs,
      images,
    });
  } catch (e) {
    s.error = String(e);
  }
}
async function restore(event: Event) {
  const input = event.target as HTMLInputElement,
    file = input.files?.[0];
  input.value = "";
  if (!file) return;
  try {
    const bundle = JSON.parse(await file.text());
    if (
      !Array.isArray(bundle.plans) ||
      !Array.isArray(bundle.personas) ||
      !bundle.personas.every((p: any) => p.id && p.device && p.platform)
    )
      throw Error(tt("无效配置"));
    const records: Run[] =
      bundle.format === "multara-testing-1" ? bundle.runs : [];
    if (
      !(await confirmDialog(
        "追加 " +
          bundle.plans.length +
          " 个配置和 " +
          records.length +
          " 条记录？导入时会移除构建命令及安装路径。",
      ))
    )
      return;
    const clean = (p: Plan) => ({
      ...fresh(),
      ...p,
      id: uid(),
      command: "",
      package: "",
      root: "",
      ecr: "",
      devices: [],
    });
    const restored: Run[] = [];
    for (const r of records) {
      if (!r.end || !Array.isArray(r.steps) || !Array.isArray(r.issues))
        throw Error(tt("记录不完整"));
      r.plan = clean(r.plan);
      r.id = uid();
      delete r.video;
      for (const step of r.steps) {
        const image = bundle.images[step.id];
        step.id = uid();
        if (typeof image === "string" && image.startsWith("iVBOR"))
          await data(step.id, image);
      }
      restored.push(r);
    }
    s.runs.push(...restored);
    s.plans.push(...bundle.plans.map(clean));
    for (const person of bundle.personas)
      if (!s.personas.some((x) => x.id === person.id)) s.personas.push(person);
    await save();
    message.value = tt("导入完成");
  } catch (e) {
    s.error = String(e);
  }
}
const project = ref(""),
  search = ref(""),
  device = ref(""),
  devices = ref<HostDevice[]>([]),
  creating = ref(false),
  devicesOpen = ref(false),
  settingsOpen = ref(false);
const draft = ref(fresh()),
  selected = ref(""),
  message = ref("");
const options = (a: string[]) => a.map((value) => ({ value, label: tt(value) }));
const copy = <T,>(x: T): T => JSON.parse(JSON.stringify(x));
const matches = (p: Plan) =>
  (!project.value || project.value === p.project) &&
  [p.name, p.target, p.version]
    .join(" ")
    .toLowerCase()
    .includes(search.value.toLowerCase());
const runs = computed(() => s.runs.filter((r) => matches(r.plan)));
const run = computed(() => s.runs.find((r) => r.id === selected.value));
const dev = import.meta.env.DEV;
const artifact = ref<{ id: string; type: "report" | "video" }>();
const artifactRun = computed(() => s.runs.find(r => r.id === artifact.value?.id));
function openArtifact(r: Run, type: "report" | "video") {
  artifact.value = { id: r.id, type };
}
const columns = computed(() => [
  { key: "name", label: tt("名称"), size: "minmax(145px, 2fr)" },
  { key: "version", label: tt("版本标识"), size: "78px" },
  { key: "device", label: tt("设备"), size: "minmax(80px, 1fr)" },
  { key: "persona", label: tt("用户画像"), size: "minmax(80px, 1fr)" },
  { key: "mode", label: tt("测试方式"), size: "110px" },
  { key: "time", label: tt("Run time"), size: "150px" },
  { key: "status", label: tt("Run status"), size: "78px" },
  { key: "actions", label: tt("操作"), size: "232px", actions: true },
]);
const hasMap = computed(() => Boolean(run.value && hasMapSteps(run.value)));
const chatAgent = computed(() =>
  (app.data?.agents ?? []).find(
    (agent) => agent.id === (run.value?.plan.agentId || "miku"),
  ),
);
const historyOpen = ref(false);
const historyQuery = ref("");
const renameId = ref("");
const renameText = ref("");
const metadata = ref<Plan>();
const metadataError = ref("");
const saved = computed(() => s.plans.find(p => p.id === draft.value.id));
const historyPlans = computed(() => s.plans.filter(p =>
  [p.name, p.target, p.version].join(" ").toLowerCase().includes(historyQuery.value.trim().toLowerCase()),
));
const standard = computed(() => defaultsFor(draft.value, project.value, recommended(draft.value.platform)));
const changes = computed(() => changedSettings(draft.value, standard.value));
const platforms = computed(() => [
  { id: "web", label: tt("网页") },
  { id: "android", label: "Android" },
  { id: "ios", label: "iOS" },
]);
function applySettings(next: Plan, profiles: Persona[]) {
  draft.value = next;
  advanced.value = false;
  if (JSON.stringify(profiles) !== JSON.stringify(s.personas)) {
    s.personas = profiles;
    void save();
  }
}
const filter = ref("");
const targets = computed(() =>
  devices.value
    .filter((d) => d.platform === draft.value.platform && d.state === "booted")
    .map((d) => ({ value: d.id, label: d.name + " · " + (d.host || tt("本机")) })),
);
const filtered = computed(() =>
  runs.value.filter((r) => {
    if (!filter.value) return true;
    if (filter.value === "运行中") return active(r) && r.status !== "排队";
    return r.status === filter.value;
  }),
);
async function refresh() {
  try {
    devices.value = (await listHostDevices()).devices;
    defaults();
  } catch (e) {
    s.error = String(e);
  }
}
const webEnv = ref<WebEnv | null>(null);
const envChecking = ref(true);
const envFailed = ref(false);
const installing = ref(false);
const installFeed = ref<InstallFeed>({ lines: [], live: "" });
const installMeter = ref<InstallMeter | null>(null);
const downloading = ref(false);
const cancelling = ref(false);
const installStatusText = computed(() => installStatus(installFeed.value));
const installHistoryText = computed(() => installHistory(installFeed.value));
const downloadPercentValue = computed(() =>
  installMeter.value ? downloadPercent(installMeter.value) : null,
);
const installPercentValue = computed(() =>
  installMeter.value ? installPercent(installMeter.value) : null,
);
const downloadTitle = computed(() => {
  const meter = installMeter.value;
  if (!meter?.label) return "";
  const verb = meter.phase === "extract" ? tt("Extracting") : tt("Downloading");
  return `${verb} ${meter.label}`;
});
const downloadDetail = computed(() => {
  const meter = installMeter.value;
  if (!meter || (meter.phase !== "download" && meter.phase !== "extract")) return "";
  if (meter.phase === "extract") return tt("Extracting");
  if (meter.total > 0) {
    const percent = downloadPercentValue.value;
    return `${formatBytes(meter.received)} / ${formatBytes(meter.total)}${percent == null ? "" : ` · ${percent}%`}`;
  }
  return meter.received > 0 ? formatBytes(meter.received) : "";
});
const installDetail = computed(() => {
  const percent = installPercentValue.value;
  if (percent == null) return installMeter.value?.phase === "package" ? tt("Installing Playwright…") : "";
  return `${percent}%`;
});
let stopInstallProgress: (() => void) | undefined;
function installPhase(phase: string) {
  if (phase === "playwright") return tt("Installing Playwright…");
  if (phase === "browsers") return tt("Downloading Chromium and WebKit…");
  if (phase === "check") return tt("Checking that the browsers can start…");
  return "";
}
function noteInstall(note: InstallNote) {
  installFeed.value = pushInstallNote(installFeed.value, note, installPhase);
}
function stepText(step: InstallStep) {
  if (step.state === "done") return tt("Done");
  if (step.state === "wait") return tt("Waiting");
  const meter = installMeter.value;
  if (meter?.phase === "extract" && step.label === meter.label) return tt("Extracting");
  if (step.total > 0) return `${formatBytes(step.received)} / ${formatBytes(step.total)}`;
  return tt("Installing…");
}
function onInstallProgress(payload: InstallNote | InstallMeter | null) {
  if (!payload || (payload.kind !== "phase" && payload.kind !== "line" && payload.kind !== "meter"))
    return;
  if (payload.kind === "meter") {
    installMeter.value = payload;
    return;
  }
  noteInstall(payload);
}
function personaNames(ids: string[]) {
  return s.personas
    .filter((person) => ids.includes(person.id))
    .map((person) => person.device?.name || "");
}
function enginesFor(plan: Plan) {
  return requiredEngines(plan.engine, personaNames(plan.personas));
}
function gapFor(plan: Plan): EnvGap | null {
  return envGap({
    checking: envChecking.value,
    failed: envFailed.value,
    platform: plan.platform,
    mode: plan.mode,
    engines: enginesFor(plan),
    env: webEnv.value,
    booted: devices.value.filter(
      (item) => item.platform === plan.platform && item.state === "booted",
    ).length,
  });
}
function gapText(gap: EnvGap | null, engines: string[] = []) {
  if (gap === "checking") return tt("Checking the test environment…");
  if (gap === "unavailable")
    return tt("The environment check did not finish, so the test cannot start.");
  if (gap === "node")
    return tt("Node.js is required before this web test can start.");
  if (gap === "playwright")
    return tt("Playwright is required before this web test can start.");
  if (gap === "browser")
    return (
      tt("The selected browser is required before this web test can start.") +
      (engines.length ? " " + engines.join(", ") : "")
    );
  if (gap === "maestro")
    return tt("ECR needs Node.js and Maestro before the test can start.");
  if (gap === "device")
    return tt("Start a simulator or connect a phone before this app test can start.");
  return "";
}
const listGap = computed(() =>
  envGap({
    checking: envChecking.value,
    failed: envFailed.value,
    platform: "web",
    mode: "步骤",
    engines: ["chromium"],
    env: webEnv.value,
    booted: 1,
  }),
);
const browsersMissing = computed(() => {
  const env = webEnv.value;
  if (!env || envChecking.value) return false;
  return !env.browsers.includes("chromium") || !env.browsers.includes("webkit");
});
const canInstall = computed(
  () =>
    Boolean(webEnv.value?.node) &&
    (listGap.value === "playwright" || listGap.value === "browser" || browsersMissing.value),
);
const envAttention = computed(
  () => browsersMissing.value || (!!listGap.value && listGap.value !== "checking"),
);
const createGap = computed(() => gapFor(draft.value));
const bootedAndroid = computed(
  () => devices.value.filter((item) => item.platform === "android" && item.state === "booted").length,
);
const bootedIos = computed(
  () => devices.value.filter((item) => item.platform === "ios" && item.state === "booted").length,
);
function mark(ok: boolean | undefined) {
  if (envChecking.value) return tt("Checking…");
  return ok ? tt("Installed") : tt("Missing");
}
async function checkEnv() {
  envChecking.value = true;
  envFailed.value = false;
  try {
    webEnv.value = await invoke<WebEnv>("test_readiness");
  } catch (e) {
    envFailed.value = true;
    webEnv.value = null;
    s.error = String(e);
  } finally {
    envChecking.value = false;
  }
}
async function installEnv() {
  if (installing.value || !webEnv.value?.node) return;
  installing.value = true;
  downloading.value = true;
  cancelling.value = false;
  installFeed.value = { lines: [], live: "" };
  installMeter.value = null;
  s.error = "";
  try {
    const outcome = await invoke<string>("test_install");
    downloading.value = false;
    if (outcome === "cancelled") {
      noteInstall({ kind: "line", text: tt("Install cancelled") });
      return;
    }
    message.value = outcome;
    noteInstall({ kind: "phase", phase: "check" });
    // 安装过程中进度事件会改写 meter；赋值 null 之后的控制流分析看不到这次写入。
    const meter = installMeter.value as InstallMeter | null;
    if (meter) installMeter.value = { ...meter, phase: "check" };
    await checkEnv();
  } catch (e) {
    const text = String(e);
    if (text.includes("cancelled")) noteInstall({ kind: "line", text: tt("Install cancelled") });
    else s.error = text;
  } finally {
    downloading.value = false;
    installing.value = false;
    cancelling.value = false;
  }
}
async function cancelInstall() {
  if (!installing.value || cancelling.value) return;
  cancelling.value = true;
  try {
    await invoke("test_install_cancel");
  } catch (e) {
    cancelling.value = false;
    s.error = String(e);
  }
}
async function askInstall(gap: EnvGap | null) {
  const text =
    gap === "maestro"
      ? tt("ECR needs Node.js and Maestro before the test can start.")
      : installRequest(webEnv.value?.home || "", gapText(gap), tt);
  const opened = new Set(app.openedSessionIds(null));
  const current = app.data?.sessions.find(
    (session) =>
      session.id === app.activeSessionId &&
      session.projectId == null &&
      opened.has(session.id),
  );
  const session = current ?? (await app.createChatSession(null));
  if (!session) {
    s.error = tt("Choose an agent in the chat bubble first.");
    return;
  }
  await app.selectSession(session.id);
  app.chatOpen = true;
  app.send(text, session.id);
}
onMounted(() => {
  if (!s.ready) void load();
  void refresh();
  void checkEnv();
  void onAppEvent<InstallNote | InstallMeter>("test-install-progress", (event) => {
    onInstallProgress(event.payload);
  }).then((stop) => {
    stopInstallProgress = stop;
  });
});
onBeforeUnmount(() => stopInstallProgress?.());
watch(installStatusText, async () => {
  await nextTick();
  document.querySelectorAll(".env-install-log").forEach((node) => {
    if (node instanceof HTMLElement) node.scrollTop = node.scrollHeight;
  });
});
function edit(p = fresh(), duplicate = false) {
  draft.value = { ...fresh(), ...copy(p) };
  if (duplicate) draft.value.id = uid();
  const kept = s.plans.some(x => x.id === p.id) || duplicate;
  if (!kept) {
    draft.value.project = p.project || project.value;
    draft.value.personas = recommended(p.platform);
  }
  advanced.value = historyOpen.value = false;
  message.value = "";
  renameId.value = "";
  defaults();
  creating.value = true;
}
function loadPlan(plan: Plan, duplicate = false) {
  edit(plan, duplicate);
  if (duplicate) draft.value.name = (plan.name || plan.target) + " · " + tt("复制");
}
async function renamePlan(plan: Plan) {
  const name = renameText.value.trim();
  if (!name) return;
  plan.name = name;
  if (draft.value.id === plan.id) draft.value.name = name;
  renameId.value = "";
  await save();
}
async function removePlan(id: string) {
  if (!(await confirmDialog(tt("删除配置？"), { danger: true }))) return;
  s.plans = s.plans.filter(x => x.id !== id);
  if (id === draft.value.id) draft.value.id = uid();
  await save();
}
function hasMapSteps(r: Run) {
  return r.steps.length > 0 || Boolean(r.batchId && s.runs.some((related) =>
    related.batchId === r.batchId && related.plan.target === r.plan.target && related.steps.length > 0,
  ));
}
function view(r: Run) {
  if (!active(r) && !hasMapSteps(r)) return openArtifact(r, "report");
  selected.value = r.id;
  creating.value = false;
}
function canReplay(r: Run) {
  return r.steps.length > 1 && !r.steps.some(step => /\.png$/i.test(step.action));
}
async function storePlan(asNew = false) {
  if (!metadata.value) return;
  const p = copy(metadata.value);
  if (!p.name && !p.target) {
    metadataError.value = tt("请填写名称或目标");
    return;
  }
  if (asNew) p.id = uid();
  s.plans = [p, ...s.plans.filter(x => x.id !== p.id)];
  draft.value = p;
  metadata.value = undefined;
  await save();
  message.value = tt("已保存");
}
const jobCount = computed(() => {
  const perDevice =
    draft.value.platform === "web" ? 1 : draft.value.devices.length;
  return (
    draft.value.repeat * Math.max(1, draft.value.personas.length) * perDevice
  );
});
const launching = ref(false);
async function launch(p: Plan) {
  if (launching.value) return;
  launching.value = true;
  try {
    p = copy(p);
    s.error = "";
    const blocked = gapFor(p);
    if (blocked) {
      s.error = gapText(blocked, enginesFor(p));
      return;
    }
    validate(p);
    if (p.platform !== "web") {
      await refresh();
      if (
        p.devices.some(
          (id) =>
            !devices.value.some(
              (d) =>
                d.id === id &&
                d.platform === p.platform &&
                d.state === "booted",
            ),
        )
      )
        throw Error(tt("设备未启动或已离线"));
    }
    search.value = "";
    project.value = p.project;
    enqueue(p);
    view(s.runs[0]);
  } catch (e) {
    s.error = String(e);
  } finally {
    launching.value = false;
  }
}
function replay(r: Run) {
  edit(
    {
      ...r.plan,
      mode: "步骤",
      command: "",
      steps: pathLines(r).join("\n"),
      limit: Math.max(r.plan.limit, pathLines(r).length),
      personas: r.persona ? [r.persona.id] : [],
      devices: r.device === "web" ? [] : [r.device],
    },
    true,
  );
}
function download(value: unknown) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(
    new Blob([JSON.stringify(value, null, 2)], { type: "application/json" }),
  );
  a.download = "testing.json";
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}
async function remove(r: Run) {
  if (active(r) || !(await confirmDialog(tt("删除运行记录及其所有截图？")))) return;
  s.runs = s.runs.filter((x) => x.id !== r.id);
  if (selected.value === r.id) selected.value = "";
  await save();
  for (const step of r.steps) await data(step.id, "");
}
</script>
<template>
  <div class="lab">
    <TestRecording v-if="artifactRun && artifact?.type === 'video'" :run="artifactRun" :runs="s.runs" @close="artifact = undefined" />
    <TestReport v-if="artifactRun && artifact?.type === 'report'" :run="artifactRun" :runs="s.runs" @close="artifact = undefined" />
    <div v-if="run" class="lab-body">
      <ResultMap v-if="hasMap" :key="run.id + locale" :run="run" :runs="s.runs"
        @back="selected = ''" @recording="openArtifact(run, 'video')" @report="openArtifact(run, 'report')" />
      <main v-else>
        <header><UiButton @click="selected = ''">{{ tt('返回') }}</UiButton>{{ run.plan.name || run.plan.target }}</header>
        <div class="empty">{{ run.error || tt(run.status) }}</div>
      </main>
      <TestingChat
        v-if="dev && !['步骤', '机器人', 'ECR'].includes(run.plan.mode)"
        :key="run.id"
        :run-id="run.id"
        :agent-id="chatAgent?.id ?? run.plan.agentId ?? 'miku'"
        :avatar="chatAgent?.avatar"
        :agent-name="chatAgent?.name || 'miku'"
        :created-at="new Date(run.time).toISOString()"
        :goal="run.plan.goal || (run.turns?.[0]?.content?.startsWith('Do the mission') ? '' : run.turns?.[0]?.content) || defaultGoal()"
        :run="run"
      />
    </div>
    <main v-else>
      <header class="list-head">
        <strong>{{ tt('测试') }}</strong>
        <UiSelect
          v-model="project"
          :options="[
            { value: '', label: tt('全部项目') },
            ...(app.data?.projects ?? []).map((p) => ({
              value: p.id,
              label: p.name,
            })),
          ]"
        />
        <UiInput v-model="search" :placeholder="tt('搜索名称、地址或版本')" />
        <UiSelect
          v-model="filter"
          :options="[
            { value: '', label: tt('全部状态') },
            ...options([
              '运行中',
              '排队',
              '失败',
              '完成',
              '受阻',
              '已取消',
              '中断',
            ]),
          ]"
        />
        <div class="header-actions">
          <UiButton @click="settingsOpen = true">{{ tt('设置') }}</UiButton>
          <UiButton variant="primary" @click="edit()"
            ><Plus :size="15" />{{ tt('新建测试') }}</UiButton
          >
        </div>
      </header>
      <div v-if="s.error && !creating" class="error">
        {{ s.error }} <UiButton @click="s.error = ''">{{ tt('关闭') }}</UiButton>
      </div>
      <p v-if="message && !creating">{{ message }}</p>
      <div v-if="!s.ready" class="body">{{ s.error || tt("加载中…") }}</div>
      <div v-else class="body">
        <section class="env-card">
          <header>
            <strong>{{ tt("Test environment") }}</strong>
            <b :class="{ miss: envAttention }">{{
              envAttention
                ? tt("Environment not ready")
                : envChecking
                  ? tt("Checking…")
                  : tt("Environment ready")
            }}</b>
          </header>
          <ul>
            <li :class="{ ok: webEnv?.node, miss: webEnv && !webEnv.node }">Node.js · {{ mark(webEnv?.node) }}</li>
            <li :class="{ ok: webEnv?.playwright, miss: webEnv && !webEnv.playwright }">Playwright · {{ mark(webEnv?.playwright) }}</li>
            <li :class="{ ok: webEnv?.browsers.includes('chromium'), miss: webEnv && !webEnv.browsers.includes('chromium') }">Chromium · {{ mark(webEnv?.browsers.includes("chromium")) }}</li>
            <li :class="{ ok: webEnv?.browsers.includes('webkit'), miss: webEnv && !webEnv.browsers.includes('webkit') }">WebKit · {{ mark(webEnv?.browsers.includes("webkit")) }}</li>
            <li>{{ tt("Booted Android") }} · {{ bootedAndroid }}</li>
            <li>{{ tt("Booted iOS") }} · {{ bootedIos }}</li>
          </ul>
          <p v-if="listGap && listGap !== 'checking'">{{ gapText(listGap, ["chromium"]) }}</p>
          <div v-if="installMeter" class="install-meter">
            <template v-if="installMeter.label && (installMeter.phase === 'download' || installMeter.phase === 'extract')">
              <div class="install-meter-row">
                <span>{{ downloadTitle }}</span>
                <span>{{ downloadDetail }}</span>
              </div>
              <div
                class="ds-progress"
                role="progressbar"
                aria-valuemin="0"
                aria-valuemax="100"
                :aria-valuenow="downloadPercentValue ?? undefined"
                :aria-label="downloadTitle"
              >
                <span
                  :class="{ indet: downloadPercentValue == null }"
                  :style="downloadPercentValue == null ? undefined : { width: `${downloadPercentValue}%` }"
                />
              </div>
            </template>
            <div class="install-meter-row">
              <span>{{ tt("Install progress") }}</span>
              <span>{{ cancelling ? tt("Cancelling install…") : installDetail }}</span>
            </div>
            <div
              class="ds-progress"
              role="progressbar"
              aria-valuemin="0"
              aria-valuemax="100"
              :aria-valuenow="installPercentValue ?? undefined"
              :aria-label="tt('Install progress')"
            >
              <span
                :class="{ indet: installPercentValue == null }"
                :style="installPercentValue == null ? undefined : { width: `${installPercentValue}%` }"
              />
            </div>
            <ol class="install-steps">
              <li v-for="(step, index) in installMeter.steps" :key="`${step.label}-${index}`" :data-state="step.state">
                {{ step.label }} · {{ stepText(step) }}
              </li>
            </ol>
          </div>
          <p v-if="installStatusText" class="install-status">{{ installStatusText }}</p>
          <pre v-if="installHistoryText" class="env-install-log">{{ installHistoryText }}</pre>
          <footer>
            <UiButton v-if="envAttention" variant="primary" @click="askInstall(listGap || 'browser')">{{
              tt("Ask the assistant to install")
            }}</UiButton>
            <UiButton v-if="canInstall && !installing" @click="installEnv">{{
              tt("Install")
            }}</UiButton>
            <UiButton v-if="downloading" variant="primary" :disabled="cancelling" @click="cancelInstall">{{
              cancelling ? tt("Cancelling install…") : tt("Cancel install")
            }}</UiButton>
            <UiButton :disabled="envChecking || installing" @click="checkEnv">{{ tt("Recheck") }}</UiButton>
          </footer>
        </section>
        <div v-if="!filtered.length" class="empty">
          <Play :size="28" />
          <h3>{{ tt('还没有匹配的运行记录') }}</h3>
          <UiButton @click="edit()">{{ tt('配置网页或应用测试') }}</UiButton>
        </div>
        <div v-else class="table-wrap">
          <UiDirectoryTable :columns="columns" class="runs">
            <div v-for="r in filtered" :key="r.id" class="agent-directory-row" @click="view(r)">
              <button class="run-name" :title="r.plan.target" @click.stop="view(r)">
                <strong>{{ r.plan.name || r.plan.target }}</strong>
                <small v-if="r.plan.name">{{ r.plan.target }}</small>
              </button>
              <span>{{ r.plan.version || '—' }}</span>
              <span :title="r.device">{{ r.device }}</span>
              <span>{{ r.persona?.id || '—' }}</span>
              <span>{{ modeLabel(r.plan.mode) }}</span>
              <span>{{ new Date(r.time).toLocaleString(locale) }}</span>
              <span :title="r.error || r.verdict" :class="{ failed: r.error }">{{ tt(r.status) }}</span>
              <div class="ui-directory-actions" @click.stop>
                <UiButton size="icon" variant="ghost" :tip="tt('App map')" :disabled="!hasMapSteps(r) && !active(r)" @click="view(r)"><MapIcon :size="16" /></UiButton>
                <UiButton size="icon" variant="ghost" :tip="tt('Test recording')" @click="openArtifact(r, 'video')"><Video :size="16" /></UiButton>

                <template v-if="active(r)">
                  <UiButton v-if="r.status === '运行中'" size="small" @click="r.status = '暂停中'">{{ tt('暂停') }}</UiButton>
                  <UiButton v-if="r.status === '暂停'" size="small" @click="r.status = '运行中'">{{ tt('确认并继续') }}</UiButton>
                  <UiButton size="small" :disabled="r.status === '清理中'" @click="cancel(r)">{{ tt('取消') }}</UiButton>
                </template>
                <template v-else>
                  <UiButton size="icon" variant="ghost" :tip="tt('Test report')" @click="openArtifact(r, 'report')"><FileText :size="16" /></UiButton>
                  <UiButton size="icon" variant="ghost" :tip="tt('重新运行')" @click="edit(r.plan, true)"><RotateCw :size="16" /></UiButton>
                  <UiButton v-if="canReplay(r)" size="icon" variant="ghost" :tip="tt('编辑回放步骤')" @click="replay(r)"><Pencil :size="16" /></UiButton>
                  <UiButton size="icon" variant="ghost" :tip="tt('删除')" @click="remove(r)"><Trash2 :size="16" /></UiButton>
                </template>
              </div>
            </div>
          </UiDirectoryTable>
        </div>
      </div>
    </main>

    <UiModal v-if="creating" size="lg" @close="creating = false">
      <div class="modal create-test">
        <header class="modal-heading">
          <h2>{{ saved ? tt('编辑测试') : tt('新建测试') }}</h2>
          <UiButton variant="ghost" size="small" style="margin-left:auto" @click="historyQuery = ''; renameId = ''; historyOpen = true">
            <History :size="15" />{{ tt('历史配置') }}
          </UiButton>
          <UiButton variant="ghost" size="icon" :tip="tt('关闭')" @click="creating = false"><X :size="16" /></UiButton>
        </header>
        <div class="modal-body">
          <div v-if="createGap || installing || s.error || message" class="status-info">
            <div v-if="s.error" class="error">
              {{ s.error }} <UiButton @click="s.error = ''">{{ tt('关闭') }}</UiButton>
            </div>
            <p v-if="createGap" class="env-hint">{{ gapText(createGap, enginesFor(draft)) }}</p>
            <p v-if="message">{{ message }}</p>
            <div v-if="installMeter && (installing || createGap)" class="install-meter">
              <template v-if="installMeter.label && (installMeter.phase === 'download' || installMeter.phase === 'extract')">
                <div class="install-meter-row">
                  <span>{{ downloadTitle }}</span>
                  <span>{{ downloadDetail }}</span>
                </div>
                <div
                  class="ds-progress"
                  role="progressbar"
                  aria-valuemin="0"
                  aria-valuemax="100"
                  :aria-valuenow="downloadPercentValue ?? undefined"
                  :aria-label="downloadTitle"
                >
                  <span
                    :class="{ indet: downloadPercentValue == null }"
                    :style="downloadPercentValue == null ? undefined : { width: `${downloadPercentValue}%` }"
                  />
                </div>
              </template>
              <div class="install-meter-row">
                <span>{{ tt("Install progress") }}</span>
                <span>{{ cancelling ? tt("Cancelling install…") : installDetail }}</span>
              </div>
              <div
                class="ds-progress"
                role="progressbar"
                aria-valuemin="0"
                aria-valuemax="100"
                :aria-valuenow="installPercentValue ?? undefined"
                :aria-label="tt('Install progress')"
              >
                <span
                  :class="{ indet: installPercentValue == null }"
                  :style="installPercentValue == null ? undefined : { width: `${installPercentValue}%` }"
                />
              </div>
              <ol class="install-steps">
                <li v-for="(step, index) in installMeter.steps" :key="`${step.label}-${index}`" :data-state="step.state">
                  {{ step.label }} · {{ stepText(step) }}
                </li>
              </ol>
            </div>
            <p v-if="installStatusText" class="install-status">{{ installStatusText }}</p>
            <pre v-if="installHistoryText" class="env-install-log">{{ installHistoryText }}</pre>
          </div>
          <div class="form">
            <SegmentedTabs :model-value="draft.platform" :items="platforms" :label="tt('测试什么')" @update:model-value="changePlatform" />
            <small v-if="saved">{{ saved.name || saved.target }} {{ saved.version }}</small>
            <label
              >{{ draft.platform === "web" ? tt("网页地址") : tt("应用包名 / Bundle ID") }}
              <UiInput
                v-model.trim="draft.target"
                :placeholder="
                  draft.platform === 'web' ? 'https://…' : 'com.example.app'
                "
              />
            </label>
            <template v-if="draft.platform !== 'web'">
              <label
                >{{ tt('测试设备') }}
                <UiSelect
                  multiple
                  v-model="draft.devices"
                  :options="targets"
                  :placeholder="tt('选择已启动的本机或 SSH 设备')"
                />
              </label>
              <footer>
                <UiButton @click="refresh">{{ tt('刷新设备') }}</UiButton>
                <UiButton @click="devicesOpen = true">{{ tt('管理设备') }}</UiButton>
              </footer>
              <small v-if="!targets.length"
                >{{ tt('请先在设备与环境中启动模拟器或连接手机。') }}</small
              >
            </template>
            <label
              >{{ tt('测试内容') }}
              <UiTextarea
                v-model="draft.goal"
                rows="5"
                :placeholder="tt('留空则像新用户一样探索主要流程，记录遇到的问题')"
              />
            </label>
            <label v-if="!['步骤', '机器人', 'ECR'].includes(draft.mode)"
              >{{ tt('测试智能体') }}
              <ChatTargetSelect
                v-model="testingTarget"
                :options="testingAgents"
                required
                :placeholder="tt('选择测试智能体')"
              />
            </label>
            <label class="record-toggle">
              <input type="checkbox" class="ui-checkbox" v-model="draft.record" />
              {{ tt("Record locally") }}
              <small v-if="draft.platform === 'web'">WebM + rrweb</small>
            </label>
            <button type="button" class="advanced-row" @click="advanced = true">
              <SlidersHorizontal :size="15" />{{ tt("高级设置") }}
              <small>{{ modeLabel(draft.mode) }}<template v-if="changes"> · {{ tt("已修改 {n} 项").replace("{n}", String(changes)) }}</template></small>
              <ChevronRight :size="15" />
            </button>
          </div>
        </div>
        <footer class="modal-actions">
          <UiButton variant="ghost" style="margin-right:auto" @click="metadata = copy(draft); metadataError = ''">{{ tt('保存配置') }}</UiButton>
          <UiButton @click="creating = false">{{ tt("取消") }}</UiButton>
          <UiButton
            v-if="createGap === 'node' || createGap === 'playwright' || createGap === 'browser' || createGap === 'maestro'"
            variant="primary"
            @click="askInstall(createGap)"
          >{{ tt("Ask the assistant to install") }}</UiButton>
          <UiButton
            v-if="canInstall && !installing && (createGap === 'playwright' || createGap === 'browser')"
            @click="installEnv"
          >{{ tt("Install") }}</UiButton>
          <UiButton v-if="downloading" :disabled="cancelling" @click="cancelInstall">{{
            cancelling ? tt("Cancelling install…") : tt("Cancel install")
          }}</UiButton>
          <UiButton v-if="createGap === 'unavailable'" variant="primary" @click="s.error = ''; checkEnv()">{{ tt("检查环境") }}</UiButton>
          <UiButton v-else-if="!createGap || createGap === 'checking' || createGap === 'device'" variant="primary" :disabled="launching || installing || !!createGap" @click="launch(draft)">
            <Play :size="14" />{{ tt('开始测试') }}<template v-if="jobCount > 1"> · {{ jobCount }} {{tt("个任务")}}</template>
          </UiButton>
        </footer>
      </div>
    </UiModal>

    <TestSettings v-if="creating && advanced" :plan="draft" :defaults="standard"
      @close="advanced = false" @apply="applySettings" />
    <UiModal v-if="creating && metadata" @close="metadata = undefined">
      <div class="modal">
        <header class="modal-heading"><h2>{{ tt("保存配置") }}</h2></header>
        <label>{{ tt("配置名称（可选）") }}<UiInput v-model.trim="metadata.name" :placeholder="metadata.target || tt('留空使用测试目标')" /></label>
        <label>{{ tt("版本标识") }}<UiInput v-model.trim="metadata.version" /></label>
        <div v-if="metadataError" class="error">{{ metadataError }}</div>
        <footer class="modal-actions">
          <UiButton @click="metadata = undefined">{{ tt("取消") }}</UiButton>
          <UiButton v-if="saved" @click="storePlan(true)">{{ tt("另存为") }}</UiButton>
          <UiButton variant="primary" @click="storePlan()">{{ tt("保存") }}</UiButton>
        </footer>
      </div>
    </UiModal>

    <UiModal v-if="creating && historyOpen" size="lg" @close="historyOpen = false">
      <div class="modal history-dialog">
        <header class="modal-heading">
          <h2>{{ tt("历史配置") }}</h2>
          <UiButton size="icon" variant="ghost" :tip="tt('关闭')" @click="historyOpen = false"><X :size="16" /></UiButton>
        </header>
        <UiInput v-model="historyQuery" :placeholder="tt('搜索名称、地址或版本')" />
        <div class="modal-body history-list">
          <p v-if="!historyPlans.length">{{ tt("没有匹配的配置") }}</p>
          <div v-for="plan in historyPlans" :key="plan.id" class="history-row">
            <template v-if="renameId === plan.id">
              <UiInput v-model="renameText" :aria-label="tt('名称')" @keydown.enter="renamePlan(plan)" @keydown.esc.stop="renameId = ''" />
              <UiButton size="small" @click="renameId = ''">{{ tt('取消') }}</UiButton>
              <UiButton size="small" variant="primary" :disabled="!renameText.trim()" @click="renamePlan(plan)">{{ tt('保存') }}</UiButton>
            </template>
            <template v-else>
              <button class="history-name" :title="plan.target" @click="loadPlan(plan)">
                <strong>{{ plan.name || plan.target }}</strong>
                <small>{{ [plan.platform === "web" ? plan.engine || tt("网页") : plan.platform, plan.width ? plan.width + ' × ' + (plan.height || 850) : '', plan.version, plan.name && plan.target].filter(Boolean).join(" · ") }}</small>
              </button>
              <UiButton size="icon" variant="ghost" :tip="tt('重命名')" @click="renameId = plan.id; renameText = plan.name || plan.target"><Pencil :size="14" /></UiButton>
              <UiButton size="icon" variant="ghost" :tip="tt('复制')" @click="loadPlan(plan,true)"><Copy :size="14" /></UiButton>
              <UiButton size="icon" variant="ghost" :tip="tt('删除')" @click="removePlan(plan.id)"><Trash2 :size="14" /></UiButton>
            </template>
          </div>
        </div>
        <footer class="modal-actions"><UiButton @click="edit()"><Plus :size="14" />{{ tt("新建测试") }}</UiButton></footer>
      </div>
    </UiModal>

    <UiModal v-if="devicesOpen" size="lg" @close="devicesOpen = false">
      <div class="modal device-dialog">
        <header class="modal-heading">
          <h2>{{ tt('设备与环境') }}</h2>
          <UiButton @click="devicesOpen = false">{{ tt('关闭') }}</UiButton>
        </header>
        <DevicePanel
          class="devices"
          active
          :mode="device ? 'screen' : 'list'"
          :device-id="device"
          @open-device="device = $event.id"
          @close="device = ''"
          @float="
            floatDevice($event);
            device = '';
          "
        />
      </div>
    </UiModal>

    <UiModal v-if="settingsOpen" @close="settingsOpen = false">
      <div class="modal testing-dialog">
        <header class="modal-heading">
          <h2>{{ tt('设置') }}</h2>
          <UiButton @click="settingsOpen = false">{{ tt('关闭') }}</UiButton>
        </header>
        <div class="modal-body">
          <h3>{{ tt('本机执行') }}</h3>
          <label
            >{{ tt('最大并发数') }}
            <UiSelect
              v-model="s.concurrency"
              :options="
                [1, 2, 3, 4, 6, 8].map((value) => ({
                  value,
                  label: String(value),
                }))
              "
              @update:model-value="pump"
          /></label>
          <p>{{ tt('同一设备的测试按提交顺序执行。请避免同时在工作台操作该设备。') }}</p>
          <p>
            {{ tt('所选智能体会收到页面结构、测试目标、画像和步骤。网页测试需要 Node.js、Playwright 和浏览器。') }}</p>
          <footer>
            <UiButton @click="download({ plans: s.plans, personas: s.personas })"
              >{{ tt('导出配置和画像') }}</UiButton
            >
            <UiButton @click="backup">{{ tt('备份已结束的记录、截图和配置（不含视频）') }}</UiButton>
          </footer>
          <label
            >{{tt("导入配置或备份")}} <input type="file" accept=".json" @change="restore"
          /></label>
          <p v-if="message">{{ message }}</p>
        </div>
      </div>
    </UiModal>
  </div>
</template>
<style scoped>
.lab {
  display: flex;
  height: 100%;
  min-height: 0;
  overflow: hidden;
  container-type: inline-size;
}
.lab-body {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
}
main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
main > header,
footer {
  display: flex;
  gap: 8px;
  align-items: center;
  flex-wrap: wrap;
}
main > header {
  padding: 14px 20px;
  border-bottom: 1px solid var(--color-border);
}
main > header strong {
  flex: none;
  margin-right: auto;
  font-size: 16px;
  max-width: none;
  min-width: 0;
}
.list-head {
  flex-wrap: nowrap;
}
.list-head strong {
  margin-right: 8px;
}
.list-head > :not(strong, .header-actions) {
  flex: 1 1 140px;
  max-width: 240px;
  min-width: 0;
}
.header-actions {
  display: flex;
  gap: 8px;
  margin-left: auto;
  flex: none;
}
.body {
  padding: 20px;
  display: grid;
  gap: 12px;
  align-content: start;
  overflow: auto;
  min-height: 0;
}
.devices {
  flex: 1;
  min-height: 0;
  position: relative;
}
.create-test,.history-dialog { width:min(570px,100%); }
.create-test .modal-body,.history-list { align-content:start; }
.create-test .form { gap:16px; }
.create-test .form :deep(.ds-segmented > button) { flex:1; justify-content:center; min-height:30px; }
.create-test .form > small { overflow-wrap:anywhere; }
.status-info { overflow-wrap:anywhere; }
.history-row :deep(.ui-input) { min-width:0; }
.create-test .record-toggle { display:flex; flex-direction:row; align-items:center; gap:8px; cursor:pointer; }
.record-toggle small { color:var(--color-text-secondary); }
.advanced-row,.history-row { display:flex; align-items:center; gap:8px; min-width:0; }
.advanced-row { border:1px solid var(--color-border); border-radius:var(--radius-md); background:transparent; padding:10px 12px; font:inherit; }
.advanced-row small { margin-left:auto; }
.history-list { gap:0; }
.history-row { border-bottom:1px solid var(--color-border); padding:10px 4px; }
.history-name { display:grid; min-width:0; flex:1; background:none; border:0; gap:4px; font:inherit; }
.history-name > * { overflow:hidden; white-space:nowrap; text-overflow:ellipsis; }
.advanced-row:hover,.history-row:hover { background:var(--color-surface-hover); }
.testing-dialog {
  width: min(760px, 100%);
}
.device-dialog {
  width: min(960px, 100%);
  height: min(80vh, 860px);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.form {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.metrics {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(155px, 1fr));
  gap: 12px;
}
section,
.empty {
  padding: 16px;
  border: 1px solid var(--color-border);
  border-radius: 10px;
  background: var(--color-surface);
  min-width: 0;
}
section {
  display: flex;
  flex-direction: column;
  gap: 12px;
  overflow-wrap: anywhere;
}
button {
  cursor: pointer;
  color: inherit;
  text-align: left;
}
.table-wrap { overflow-x:auto; min-width:0; }
.runs { min-width:1100px; overflow:clip; }
@container (min-width: 560px) {
  .runs :deep(.ui-directory-head-actions), .runs .ui-directory-actions {
    position:sticky;
    right:0;
    z-index:1;
    align-self:stretch;
    display:flex;
    align-items:center;
    padding-left:8px;
    background:var(--color-surface);
  }
  .runs :deep(.ui-directory-head-actions) { background:var(--color-bg-tertiary); }
}
.run-name { display:grid; min-width:0; gap:4px; padding:0; border:0; background:none; font:inherit; }
.run-name > *, .runs .agent-directory-row > span { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
.run-name small { color:var(--color-text-secondary); }
.failed { color:var(--color-error); }
.lab-body > iframe { min-width:0; }
.empty {
  text-align: center;
  padding: 38px;
}
.env-card header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.env-card header b.miss,
.env-card li.miss,
.env-hint {
  color: var(--color-error);
}
.env-card li.ok {
  color: var(--color-success);
}
.env-card ul {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 20px;
}
.env-card li { white-space: nowrap; }
section.env-card { padding: 12px 16px; gap: 8px; }
.env-card header { justify-content: flex-start; gap: 10px; }
.env-card header b:not(.miss) { color: var(--color-success); }
.install-status {
  margin: 0;
  color: var(--color-text);
  font-variant-numeric: tabular-nums;
}
.install-meter {
  display: grid;
  gap: 6px;
}
.install-meter-row {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  font-size: var(--font-size-xs);
  font-variant-numeric: tabular-nums;
}
.install-steps {
  margin: 0;
  padding: 0;
  list-style: none;
  display: grid;
  gap: 2px;
  font-size: var(--font-size-xs);
  color: var(--color-text-secondary);
}
.install-steps li[data-state="run"] {
  color: var(--color-text);
}
.install-steps li[data-state="done"] {
  color: var(--color-success);
}
.env-install-log {
  margin: 0;
  max-height: 7.5em;
  font-size: var(--font-size-xs);
}
.ds-progress > span.indet {
  width: 35%;
  animation: env-install-indet 1.1s ease-in-out infinite;
}
@keyframes env-install-indet {
  from { transform: translateX(-120%); }
  to { transform: translateX(280%); }
}
@media (prefers-reduced-motion: reduce) {
  .ds-progress > span.indet {
    animation: none;
    width: 100%;
    opacity: 0.45;
  }
}
.env-hint {
  margin: 0;
}
small,
p {
  color: var(--color-text-secondary);
  line-height: 1.7;
}
.error {
  color: var(--color-error);
  padding: 10px;
  white-space: pre-wrap;
}
img {
  max-width: 100%;
  max-height: 52vh;
  object-fit: contain;
}
pre {
  white-space: pre-wrap;
  max-height: 300px;
  overflow: auto;
}
details > :not(summary) {
  margin-top: 12px;
}
@container (max-width: 760px) {
  .lab-body {
    flex-direction: column;
  }
  .lab-body :deep(.testing-chat) {
    width: auto;
    height: 42%;
    border-left: 0;
    border-top: 1px solid var(--color-border);
  }
}
</style>
