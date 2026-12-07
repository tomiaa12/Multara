<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { t } from "../../i18n";
import { deviceAction } from "../../services/backend";
import { showToast } from "../ui/toast";
import DeviceIcon from "./DeviceIcon.vue";
import UiInput from "../ui/UiInput.vue";
import UiSelect from "../ui/UiSelect.vue";
import SegmentedTabs from "../ui/SegmentedTabs.vue";
import {
  subscribeDeviceEventLog,
  subscribeDeviceForeground,
  type DeviceEventLogEntry,
  type DeviceForeground,
} from "./device-hub-api";

const props = defineProps<{
  deviceId: string;
  platform: "ios" | "android";
  appearance: "light" | "dark";
  textSize: "small" | "default" | "large" | "extra-large";
  orientation: string;
  hubId: string;
  hubHost?: string;
  overlay: boolean;
}>();

const emit = defineEmits<{
  close: [];
  appearance: [value: "light" | "dark"];
  textSize: [value: "small" | "default" | "large" | "extra-large"];
  orientation: [value: "portrait" | "landscape_left" | "portrait_upside_down" | "landscape_right"];
  "update:overlay": [value: boolean];
}>();

const ios = computed(() => props.platform === "ios");
const error = ref("");
const pending = ref(false);
const url = ref("");
const launchId = ref("");
const latitude = ref("");
const longitude = ref("");
const permissionApp = ref("");
const permission = ref("camera");
const pushText = ref("");
const logOpen = ref(false);
const toggles = ref<Record<string, boolean>>({});
const liquidGlass = ref<"clear" | "tinted" | "">("");
const colorFilter = ref("none");
const foreground = ref<DeviceForeground | null>(null);
const events = ref<DeviceEventLogEntry[]>([]);
let stopForeground = () => {};
let stopLog = () => {};

const textSizes = ["small", "default", "large", "extra-large"] as const;
const orientations = ["portrait", "landscape_left", "portrait_upside_down", "landscape_right"] as const;
const filters = ["none", "grayscale", "red-green", "green-red", "blue-yellow"] as const;
const cities = [
  { key: "sf", latitude: 37.7749, longitude: -122.4194 },
  { key: "ny", latitude: 40.7128, longitude: -74.006 },
  { key: "london", latitude: 51.5074, longitude: -0.1278 },
  { key: "stockholm", latitude: 59.3293, longitude: 18.0686 },
  { key: "tokyo", latitude: 35.6762, longitude: 139.6503 },
] as const;

const permissions = computed(() => ios.value
  ? ["camera", "microphone", "photos", "contacts", "calendar", "reminders", "location", "notifications", "motion", "media-library", "faceid"]
  : ["camera", "microphone", "photos", "contacts", "calendar", "location", "notifications", "motion"]);

async function run(action: string, extra: {
  value?: string;
  appId?: string;
  permission?: string;
  decision?: string;
  latitude?: number;
  longitude?: number;
} = {}) {
  error.value = "";
  pending.value = true;
  try {
    await deviceAction({ id: props.deviceId, action, ...extra });
    return true;
  } catch (cause) {
    const message = cause instanceof Error ? cause.message : String(cause);
    const code = message.split("\n")[0] ?? message;
    error.value = code.startsWith("device.") ? t(code) : message;
    showToast(error.value, "warning");
    return false;
  } finally {
    pending.value = false;
  }
}

function setToggle(setting: string, value: boolean) {
  toggles.value = { ...toggles.value, [setting]: value };
  void run("setToggle", { value: setting, decision: value ? "on" : "off" });
}

function applyLocation(lat: number, lon: number) {
  latitude.value = String(lat);
  longitude.value = String(lon);
  void run("setLocation", { latitude: lat, longitude: lon });
}

const appTarget = computed(() => permissionApp.value.trim() || launchId.value.trim() || foreground.value?.id || "");
const onOff = computed(() => [
  { id: "off", label: t("device.tools.off") },
  { id: "on", label: t("device.tools.on") },
]);
const textOptions = computed(() => textSizes.map((size) => ({ value: size, label: t(`device.text.${size}`) })));
const filterOptions = computed(() => filters.map((filter) => ({ value: filter, label: t(`device.tools.filter.${filter}`) })));
const orientationOptions = computed(() => orientations.map((item) => ({ value: item, label: t(`device.orientation.${item}`) })));
const cityOptions = computed(() => cities.map((city, index) => ({ value: String(index), label: t(`device.tools.city.${city.key}`) })));
const permissionOptions = computed(() => permissions.value.map((item) => ({ value: item, label: t(`device.perm.${item}`) })));

watch(() => [props.hubId, props.hubHost, ios.value] as const, () => {
  stopForeground();
  foreground.value = null;
  if (!ios.value || !props.hubId) return;
  let closed = false;
  stopForeground = () => { closed = true; };
  void subscribeDeviceForeground(props.hubId, (app) => {
    if (!closed) foreground.value = app;
  }, props.hubHost).then((stop) => {
    if (closed) stop();
    else stopForeground = stop;
  });
}, { immediate: true });

watch(logOpen, (open) => {
  stopLog();
  events.value = [];
  if (!open || !ios.value || !props.hubId) return;
  let closed = false;
  stopLog = () => { closed = true; };
  void subscribeDeviceEventLog(props.hubId, (incoming, reset) => {
    if (closed) return;
    const merged = reset ? incoming : [...events.value, ...incoming];
    events.value = merged.length > 100 ? merged.slice(-100) : merged;
  }, props.hubHost).then((stop) => {
    if (closed) stop();
    else stopLog = stop;
  });
});

onBeforeUnmount(() => {
  stopForeground();
  stopLog();
});

function submitLocation() {
  const lat = Number(latitude.value);
  const lon = Number(longitude.value);
  if (!Number.isFinite(lat) || !Number.isFinite(lon) || Math.abs(lat) > 90 || Math.abs(lon) > 180) return;
  applyLocation(lat, lon);
}
</script>

<template>
  <aside class="device-tools" :aria-label="t('device.tools')">
    <header>
      <strong>{{ t("device.tools") }}</strong>
      <span v-if="pending" class="device-spin" />
      <button type="button" :aria-label="t('device.tools.close')" @click="emit('close')">
        <DeviceIcon name="close" :size="14" />
      </button>
    </header>
    <p v-if="error" class="device-tools-error" role="alert">{{ error }}</p>
    <div class="device-tools-scroll">
      <section>
        <h3>{{ t("device.tools.app") }}</h3>
        <div class="device-tools-row">
          <span>{{ t("device.tools.foreground") }}</span>
          <code>{{ foreground?.id || "—" }}</code>
        </div>
        <div class="device-tools-actions">
          <button type="button" :disabled="!appTarget" @click="run('terminateApp', { value: appTarget })">{{ t("device.tools.terminate") }}</button>
          <button type="button" :disabled="!appTarget" @click="run('launchApp', { value: appTarget })">{{ t("device.tools.relaunch") }}</button>
        </div>
        <form class="device-tools-form" @submit.prevent="url.trim() && run('openUrl', { value: url.trim() }).then((ok) => { if (ok) url = '' })">
          <UiInput v-model="url" :placeholder="t('device.tools.urlPlaceholder')" :aria-label="t('device.tools.urlPlaceholder')" />
          <button type="submit" :disabled="!url.trim()">{{ t("device.tools.open") }}</button>
        </form>
        <form class="device-tools-form" @submit.prevent="(launchId.trim() || foreground?.id) && run('launchApp', { value: launchId.trim() || foreground!.id })">
          <UiInput v-model="launchId" :placeholder="t(ios ? 'device.tools.bundlePlaceholder' : 'device.tools.packagePlaceholder')" :aria-label="t('device.tools.launch')" />
          <button type="submit" :disabled="!(launchId.trim() || foreground?.id)">{{ t("device.tools.launch") }}</button>
        </form>
      </section>

      <section>
        <h3>{{ t(ios ? "device.tools.simulator" : "device.tools.emulator") }}</h3>
        <div class="device-tools-row">
          <span>{{ t("device.appearance") }}</span>
          <SegmentedTabs
            :model-value="appearance"
            :items="[{ id: 'light', label: t('device.light') }, { id: 'dark', label: t('device.dark') }]"
            :label="t('device.appearance')"
            @update:model-value="emit('appearance', $event as 'light' | 'dark')"
          />
        </div>
        <div class="device-tools-row">
          <span>{{ t("device.textSize") }}</span>
          <UiSelect size="sm" variant="ghost" :model-value="textSize" :options="textOptions" :aria-label="t('device.textSize')" @update:model-value="emit('textSize', String($event) as typeof textSizes[number])" />
        </div>
        <div v-if="ios" class="device-tools-row">
          <span>{{ t("device.tools.liquidGlass") }}</span>
          <SegmentedTabs
            :model-value="liquidGlass || 'clear'"
            :items="[{ id: 'clear', label: t('device.tools.clearStyle') }, { id: 'tinted', label: t('device.tools.tinted') }]"
            :label="t('device.tools.liquidGlass')"
            @update:model-value="liquidGlass = $event as 'clear' | 'tinted'; run('setLiquidGlass', { value: liquidGlass })"
          />
        </div>
        <div v-if="ios" class="device-tools-row">
          <span>{{ t("device.tools.colorFilter") }}</span>
          <UiSelect size="sm" variant="ghost" :model-value="colorFilter" :options="filterOptions" :aria-label="t('device.tools.colorFilter')" @update:model-value="colorFilter = String($event); run('setColorFilter', { value: colorFilter })" />
        </div>
        <div v-else class="device-tools-row">
          <span>{{ t("device.rotate") }}</span>
          <UiSelect size="sm" variant="ghost" :model-value="orientation" :options="orientationOptions" :placeholder="t('device.tools.rotateTo')" :aria-label="t('device.rotate')" @update:model-value="emit('orientation', String($event) as typeof orientations[number])" />
        </div>
        <div class="device-tools-row">
          <span>{{ t("device.tools.reduceMotion") }}</span>
          <SegmentedTabs :model-value="toggles.reduceMotion ? 'on' : 'off'" :items="onOff" :label="t('device.tools.reduceMotion')" @update:model-value="setToggle('reduceMotion', $event === 'on')" />
        </div>
        <template v-if="ios">
          <div class="device-tools-row"><span>{{ t("device.tools.increaseContrast") }}</span><SegmentedTabs :model-value="toggles.increaseContrast ? 'on' : 'off'" :items="onOff" :label="t('device.tools.increaseContrast')" @update:model-value="setToggle('increaseContrast', $event === 'on')" /></div>
          <div class="device-tools-row"><span>{{ t("device.tools.reduceTransparency") }}</span><SegmentedTabs :model-value="toggles.reduceTransparency ? 'on' : 'off'" :items="onOff" :label="t('device.tools.reduceTransparency')" @update:model-value="setToggle('reduceTransparency', $event === 'on')" /></div>
          <div class="device-tools-row"><span>{{ t("device.tools.showBorders") }}</span><SegmentedTabs :model-value="toggles.showBorders ? 'on' : 'off'" :items="onOff" :label="t('device.tools.showBorders')" @update:model-value="setToggle('showBorders', $event === 'on')" /></div>
          <div class="device-tools-row"><span>VoiceOver</span><SegmentedTabs :model-value="toggles.voiceOver ? 'on' : 'off'" :items="onOff" label="VoiceOver" @update:model-value="setToggle('voiceOver', $event === 'on')" /></div>
        </template>
        <div v-else class="device-tools-row">
          <span>{{ t("device.tools.network") }}</span>
          <SegmentedTabs :model-value="toggles.networkEnabled === false ? 'off' : 'on'" :items="onOff" :label="t('device.tools.network')" @update:model-value="setToggle('networkEnabled', $event === 'on')" />
        </div>
      </section>

      <section>
        <h3>{{ t("device.tools.accessibility") }}</h3>
        <div class="device-tools-row">
          <span>{{ t("device.tools.overlay") }}</span>
          <SegmentedTabs :model-value="overlay ? 'on' : 'off'" :items="onOff" :label="t('device.tools.overlay')" @update:model-value="emit('update:overlay', $event === 'on')" />
        </div>
      </section>

      <section>
        <h3>{{ t("device.tools.location") }}</h3>
        <div class="device-tools-form">
          <UiInput v-model="latitude" :placeholder="t('device.tools.latitude')" :aria-label="t('device.tools.latitude')" />
          <UiInput v-model="longitude" :placeholder="t('device.tools.longitude')" :aria-label="t('device.tools.longitude')" />
        </div>
        <div class="device-tools-actions">
          <UiSelect size="sm" variant="ghost" :model-value="''" :options="cityOptions" :placeholder="t('device.tools.preset')" :aria-label="t('device.tools.preset')" @update:model-value="applyLocation(cities[Number($event)]!.latitude, cities[Number($event)]!.longitude)" />
          <button type="button" @click="submitLocation">{{ t("device.tools.set") }}</button>
          <button v-if="ios" type="button" @click="latitude = ''; longitude = ''; run('clearLocation')">{{ t("device.tools.clearLocation") }}</button>
        </div>
      </section>

      <section>
        <h3>{{ t("device.tools.permissions") }}</h3>
        <UiInput v-model="permissionApp" :placeholder="launchId || t('device.tools.appId')" :aria-label="t('device.tools.appId')" />
        <div class="device-tools-actions">
          <UiSelect v-model="permission" size="sm" variant="ghost" :options="permissionOptions" :aria-label="t('device.tools.permission')" />
          <button type="button" :disabled="!appTarget" @click="run('setPermission', { appId: appTarget, permission, decision: 'grant' })">{{ t("device.tools.grant") }}</button>
          <button type="button" :disabled="!appTarget" @click="run('setPermission', { appId: appTarget, permission, decision: 'revoke' })">{{ t("device.tools.revoke") }}</button>
          <button v-if="ios" type="button" :disabled="!appTarget" @click="run('setPermission', { appId: appTarget, permission, decision: 'reset' })">{{ t("device.tools.reset") }}</button>
        </div>
      </section>

      <section v-if="ios">
        <h3>{{ t("device.tools.push") }}</h3>
        <form class="device-tools-form" @submit.prevent="pushText.trim() && appTarget && run('sendPush', { appId: appTarget, value: pushText.trim() }).then((ok) => { if (ok) pushText = '' })">
          <UiInput v-model="pushText" :placeholder="t('device.tools.alert')" :aria-label="t('device.tools.alert')" :disabled="!appTarget" />
          <button type="submit" :disabled="!pushText.trim() || !appTarget">{{ t("device.tools.send") }}</button>
        </form>
        <p v-if="!appTarget" class="device-tools-note">{{ t("device.tools.openAppFirst") }}</p>
      </section>

      <section v-if="ios">
        <button type="button" class="device-tools-disclosure" @click="logOpen = !logOpen">
          {{ t("device.tools.eventLog") }}
          <DeviceIcon name="chevron" :size="14" :class="{ 'is-open': logOpen }" />
        </button>
        <ol v-if="logOpen" class="device-tools-log">
          <li v-if="!events.length" class="device-tools-note">{{ t("device.tools.noEvents") }}</li>
          <li v-for="entry in events" :key="entry.id">
            <time v-if="entry.timestamp">{{ entry.timestamp }}</time>
            <strong v-if="entry.kind">{{ entry.kind }}</strong>
            <span>{{ entry.summary }}</span>
          </li>
        </ol>
      </section>
    </div>
  </aside>
</template>
