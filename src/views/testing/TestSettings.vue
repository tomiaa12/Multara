<script setup lang="ts">
import { computed, ref } from "vue";
import { ArrowLeft, Check, Copy, Pencil, Plus, Trash2, X } from "@lucide/vue";
import UiModal from "../../components/ui/UiModal.vue";
import { locale, t } from "../../i18n";
import { invoke } from "../../services/dev-backend";
import { useAppStore } from "../../stores/app";
import { parse, state, uid, type Persona, type Plan } from "./runner";
import { modeLabel } from "./plan-settings";
import TestSteps from "./TestSteps.vue";
import { tt } from "./words";
import templates from "./templates/personas.json";

const props = defineProps<{ plan: Plan; defaults: Plan }>();
const emit = defineEmits<{ close: []; apply: [plan: Plan, profiles: Persona[]] }>();
const copy = <T,>(value: T): T => JSON.parse(JSON.stringify(value));
const app = useAppStore();
const draft = ref(copy(props.plan));
const profiles = ref(copy(state.personas));
const available = computed(() => profiles.value.filter(p => p.platform === draft.value.platform));
const profile = ref<Persona>();
const originalId = ref("");
const web = props.plan.platform === "web";
const tabs = ["常规", "用户画像", ...(web ? ["浏览器环境","网络环境"] : ["设备环境","构建与安装"]), "操作步骤"];
const tab = ref(tabs[0]);
const error = ref("");
const note = ref("");
const detecting = ref(false);
const sizes = [0, 375, 390, 768, 1280, 1440];
const preset = () => !draft.value.width ? 0 : sizes.includes(draft.value.width) && draft.value.height === 850 ? draft.value.width : -1;
const size = ref(preset());
const modes = ["AGENT_BRIEF.md", "步骤", ...(props.plan.platform === "android" ? ["机器人", "机器人 + AI", "ECR"] : [])];
if (!modes.includes(props.plan.mode)) modes.push(props.plan.mode);
const options = (a: string[]) => a.map(value => ({ value, label: tt(value) }));
function setSize(value: number) {
  size.value = value;
  draft.value.width = value < 0 ? draft.value.width || 1440 : value;
  if (value >= 0) draft.value.height = 850;
}
function reset() {
  draft.value = copy(props.defaults);
  profiles.value = copy(state.personas);
  size.value = preset();
  profile.value = undefined;
  tab.value = tabs[0];
  error.value = note.value = "";
}
function editProfile(source?: Persona, duplicate = false) {
  const base = source ?? templates.find(p => p.platform === props.plan.platform);
  if (!base) return;
  profile.value = copy(base);
  originalId.value = source && !duplicate ? source.id : "";
  if (!originalId.value) profile.value.id = (source?.id || "persona") + "-" + uid().slice(0, 4);
  if (!source) profile.value.profile = profile.value.goal = "";
  error.value = "";
}
const languages = computed(() => new Intl.DisplayNames([locale.value], { type: "language", languageDisplay: "standard" }));
function languageName(code: string) {
  try { return languages.value.of(code) || code; }
  catch { return code; }
}
function profileFields(p: Persona) {
  const d = p.device;
  const device = d.name?.replace("Small phone", tt("Small phone")).replace(", 200% font", "")
    || [d.simulator, d.ios && "iOS " + d.ios].filter(Boolean).join(" · ") || d.emulate || d.profile;
  return [
    [tt("语言"), languageName(p.locale)],
    [tt("设备"), device],
    [tt("设备外观"), d.theme === "dark" ? t("settings.theme.dark") : d.theme === "light" ? t("settings.theme.light") : d.theme],
    [tt("设备字号"), d.font_scale ? Math.round(d.font_scale * 100) + "%" : d.text_size],
    [tt("画像描述"), p.profile],
    [tt("测试目标"), p.goal],
  ].filter(([, value]) => value);
}
function backToProfiles() {
  profile.value = undefined;
  error.value = "";
}
function saveProfile() {
  const p = profile.value;
  if (!p) return;
  if (!p.id.trim() || !p.locale.trim() || profiles.value.some(x => x.id === p.id && x.id !== originalId.value)) {
    error.value = tt("请填写唯一名称和语言");
    return;
  }
  if (originalId.value) profiles.value = profiles.value.map(x => x.id === originalId.value ? p : x);
  else {
    profiles.value.push(p);
    draft.value.personas.push(p.id);
  }
  profile.value = undefined;
  error.value = "";
}
function removeProfile(id: string) {
  if (state.plans.some(p => p.personas.includes(id))) {
    error.value = tt("请先从已保存的配置中移除此画像");
    return;
  }
  profiles.value = profiles.value.filter(x => x.id !== id);
  draft.value.personas = draft.value.personas.filter(x => x !== id);
  error.value = "";
}
async function detect() {
  detecting.value = true;
  try {
    error.value = "";
    const found = await invoke<{ framework: string; command: string; package: string }>("test_detect", {
      root: draft.value.root, platform: draft.value.platform,
    });
    draft.value.command = found.command;
    draft.value.package = found.package;
    note.value = found.framework;
  } catch (e) { error.value = String(e); }
  finally { detecting.value = false; }
}
function apply() {
  const p = draft.value;
  if (profile.value) return;
  const validCount = (n: number) => Number.isInteger(n) && n >= 1 && n <= 100;
  if (!validCount(p.repeat) || (p.mode.startsWith("机器人") && !validCount(p.limit))) {
    tab.value = "常规";
    error.value = tt(!validCount(p.repeat) ? "重复次数范围 1–100" : "步数范围 1–100");
    return;
  }
  if (web && size.value !== 0 && [p.width,p.height].some(n => !Number.isInteger(n) || n < 1 || n > 8192)) {
    tab.value = "浏览器环境";
    error.value = tt("视口尺寸无效");
    return;
  }
  try { p.steps.split("\n").filter(x => x.trim()).forEach(parse); }
  catch (e) { tab.value = "操作步骤"; error.value = String(e); return; }
  emit("apply", p, profiles.value);
}
</script>

<template>
  <UiModal size="lg" @close="emit('close')">
    <div class="modal preferences">
      <header class="modal-heading">
        <h2>{{ tt("高级设置") }}</h2>
        <UiButton size="icon" variant="ghost" :tip="t('common.close')" @click="emit('close')"><X :size="16" /></UiButton>
      </header>
      <div class="modal-body panes">
        <nav>
          <button v-for="key in tabs" :key="key" :aria-pressed="key === tab" :disabled="!!profile || detecting"
            @click="tab = key; error = ''">{{ tt(key) }}</button>
        </nav>
        <div class="fields" :key="profile ? 'profile-editor' : tab">
          <div v-if="profile" class="profile-heading">
            <UiButton size="small" variant="ghost" @click="backToProfiles"><ArrowLeft :size="15" />{{ tt("返回") }}</UiButton>
            <strong>{{ tt("编辑画像") }}</strong>
          </div>
          <strong v-else>{{ tt(tab) }}</strong>
          <template v-if="tab === '常规'">
            <label>{{ tt("测试方式") }}
              <UiSelect v-model="draft.mode" :options="modes.map(value => ({ value, label: modeLabel(value) }))" />
            </label>
            <label v-if="draft.mode === 'ECR'">{{ tt("ECR 项目目录") }}<UiInput v-model.trim="draft.ecr" /></label>
            <label v-if="draft.mode.startsWith('机器人')">{{ tt("最大步数") }}<UiInput type="number" min="1" max="100" v-model.number="draft.limit" /></label>
            <label>{{ tt("关联需求") }}
              <UiSelect v-model="draft.project" :options="[{value:'',label:tt('未关联项目')}, ...(app.data?.projects ?? []).map(p => ({value:p.id,label:p.name}))]" />
            </label>
            <label>{{ tt("重复次数") }}<UiInput type="number" min="1" max="100" v-model.number="draft.repeat" /></label>
          </template>
          <template v-else-if="tab === '用户画像'">
            <template v-if="profile">
              <label>{{ tt("名称") }}<UiInput v-model.trim="profile.id" :disabled="!!originalId" /></label>
              <label>{{ tt("语言") }}<UiInput v-model.trim="profile.locale" placeholder="zh-CN" /></label>
              <label>{{ tt("画像描述") }}<UiTextarea v-model="profile.profile" rows="3" /></label>
              <label>{{ tt("测试目标") }}<UiTextarea v-model="profile.goal" rows="3" /></label>
            </template>
            <template v-else>
              <UiButton size="small" @click="editProfile()"><Plus :size="14" />{{ tt("新建画像") }}</UiButton>
              <div v-for="p in available" :key="p.id" class="profile">
                <label class="toggle">
                  <input type="checkbox" class="ui-checkbox" v-model="draft.personas" :value="p.id" />
                  <span class="profile-data">
                    <strong>{{ p.id }}</strong>
                    <small v-for="[field, value] in profileFields(p)" :key="field">
                      <span>{{ field }}</span><span>{{ value }}</span>
                    </small>
                  </span>
                </label>
                <UiButton variant="ghost" size="icon" :tip="t('common.edit')" @click="editProfile(p)"><Pencil :size="14" /></UiButton>
                <UiButton variant="ghost" size="icon" :tip="tt('复制')" @click="editProfile(p,true)"><Copy :size="14" /></UiButton>
                <UiButton variant="ghost" size="icon" :tip="tt('删除')" @click="removeProfile(p.id)"><Trash2 :size="14" /></UiButton>
              </div>
            </template>
          </template>
          <template v-else-if="tab === '浏览器环境'">
            <label>{{ tt("浏览器") }}
              <UiSelect v-model="draft.engine" :options="[{value:'',label:tt('跟随画像，默认 Chromium')},{value:'chromium',label:'Chromium'},{value:'webkit',label:'WebKit'}]" />
            </label>
            <label>{{ tt("视口") }}
              <UiSelect :model-value="size" @update:model-value="setSize(Number($event))"
                :options="[...sizes.map(value => ({value,label:value ? value + ' × 850' : tt('跟随画像')})),{value:-1,label:tt('自定义')}]" />
            </label>
            <div v-if="size === -1" class="toggle">
              <UiInput type="number" :aria-label="tt('宽度')" min="1" max="8192" v-model.number="draft.width" /> ×
              <UiInput type="number" :aria-label="tt('高度')" min="1" max="8192" v-model.number="draft.height" />
            </div>
          </template>
          <template v-else-if="tab === '网络环境'">
            <label>{{ tt("屏蔽域名") }}<UiInput v-model.trim="draft.blocks" :placeholder="tt('空格或逗号分隔')" /></label>
            <label class="toggle"><UiInput type="checkbox" v-model="draft.offline" />{{ tt("首屏加载后断网") }}</label>
          </template>
          <template v-else-if="tab === '设备环境'">
            <label>{{ tt("设备外观") }}<UiSelect v-model="draft.theme" :options="[{value:'',label:tt('保留设备外观')},...options(['light','dark'])]" /></label>
            <label>{{ tt("设备字号") }}<UiSelect v-model="draft.font" :options="[{value:'',label:tt('保留设备字号')},...options(['small','default','large','extra-large'])]" /></label>
          </template>
          <template v-else-if="tab === '构建与安装'">
            <label>{{ tt("源码目录（可选）") }}<UiInput v-model.trim="draft.root" :disabled="detecting" /></label>
            <UiButton :disabled="!draft.root || detecting" @click="detect">{{ tt("识别框架并填入构建命令") }}</UiButton>
            <small v-if="note">{{ note }}</small>
            <label>{{ tt("构建命令") }}<UiTextarea v-model="draft.command" :placeholder="tt('留空跳过构建')" /></label>
            <label>{{ tt("安装包（已安装可留空）") }}<UiInput v-model.trim="draft.package" :placeholder="tt('执行主机上的 APK 或 .app 绝对路径')" /></label>
          </template>
          <TestSteps v-else v-model="draft.steps" />
        </div>
      </div>
      <div v-if="error" role="alert">{{ error }}</div>
      <footer class="modal-actions">
        <template v-if="profile">
          <UiButton @click="backToProfiles">{{ t("common.cancel") }}</UiButton>
          <UiButton variant="primary" @click="saveProfile"><Check :size="14" />{{ tt("保存画像") }}</UiButton>
        </template>
        <template v-else>
          <UiButton variant="ghost" style="margin-right:auto" :disabled="detecting" @click="reset">{{ tt("恢复默认设置") }}</UiButton>
          <UiButton @click="emit('close')">{{ t("common.cancel") }}</UiButton>
          <UiButton variant="primary" :disabled="detecting" @click="apply">{{ t("common.confirm") }}</UiButton>
        </template>
      </footer>
    </div>
  </UiModal>
</template>

<style scoped>
.preferences { width:min(800px,100%); height:min(580px,86vh); }
.preferences .panes { display:grid; grid-template-columns:155px minmax(0,1fr); overflow:hidden; border-block:1px solid var(--color-border); }
nav,.fields { display:flex; flex-direction:column; overflow:auto; padding:16px 10px 16px 0; gap:5px; }
nav { border-right:1px solid var(--color-border); }
nav button { background:transparent; border:0; text-align:left; color:inherit; padding:9px 12px; border-radius:var(--radius-md); cursor:pointer; font:inherit; }
nav button:hover,nav button[aria-pressed=true] { background:var(--color-surface-hover); }
nav button[aria-pressed=true] { color:var(--color-accent); font-weight:600; }
.fields { gap:16px; padding:18px 8px; }
.fields > * { flex:none; }
.fields > button { align-self:flex-start; }
.profile,.fields .toggle { display:flex; flex-direction:row; align-items:center; gap:8px; min-width:0; }
.profile-heading { display:flex; align-items:center; gap:10px; }
.profile-data { display:grid; gap:3px; min-width:0; flex:1; }
.profile-data small { display:grid; grid-template-columns:minmax(5em, 24%) minmax(0,1fr); gap:8px; }
.profile-data small > span:last-child { color:var(--color-text); }
.fields .profile, .fields .profile label { align-items:flex-start; }
.profile label input { margin-top:3px; }
.profile { padding-bottom:12px; border-bottom:1px solid var(--color-border); }
.profile label { flex:1; overflow-wrap:anywhere; }
small { display:block; color:var(--color-text-secondary); line-height:1.5; }
[role=alert] { color:var(--color-error); }
@media(max-width:720px) {
  .preferences .panes { grid-template-columns:1fr; grid-template-rows:auto minmax(0,1fr); gap:0; }
  nav { flex-direction:row; border:0; padding:6px 0; flex-wrap:wrap; gap:2px; }
  nav button { flex:1 0 auto; padding:8px 5px; text-align:center; font-size:var(--font-size-sm); }
}
</style>
