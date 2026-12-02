<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue"
import { useRoute, withBase } from "vitepress"
import { RELEASES_URL, REPO_URL } from "../../site"
import ProviderLogo from "../../../../src/components/ProviderLogo.vue"
import WindowChrome from "./WindowChrome.vue"
import FeatureStory from "./FeatureStory.vue"
import LangSwitch from "./LangSwitch.vue"
import catalog from "../../../../shared/cli-catalog.json"
import { bootDocsLocale, locale } from "./locale"
import { siteCopy } from "./copy"
import "./home.css"

const TICKER_SECONDS_PER_BRAND = 3.2

const brands = catalog.entries.filter((item) => item.runtime && item.command && item.protocol)
const tickerCopies = [0, 1]
const tickerDuration = `${brands.length * TICKER_SECONDS_PER_BRAND}s`

const text = computed(() => siteCopy(locale.value))
const navItems = computed(() => [
  { text: text.value.nav.download, link: "/download/" },
])
const features = computed(() => [
  {
    id: "agents",
    kicker: "Agents",
    title: text.value.agentsTitle,
    text: text.value.agentsText,
    shot: "agents.png",
    video: "agents.webm",
    alt: text.value.agentsAlt,
  },
  {
    id: "tasks",
    kicker: "Tasks",
    title: text.value.tasksTitle,
    text: text.value.tasksText,
    shot: "tasks.png",
    video: "",
    alt: text.value.tasksAlt,
  },
])

const SHOT_FLAT = "none"
const SHOT_CLOSE_DELAY_MS = 80
const PLAY_CHAT = 0.4
const PLAY_REST = 0.62

const demoCues = ref<{ until: number; focus?: string; tilt?: string }[]>([])
const frameEl = ref<HTMLElement | null>(null)
const slotEl = ref<HTMLElement | null>(null)
const lifted = ref(false)
const frameStyle = ref<Record<string, string>>({})
let origin: DOMRect | null = null
let closing = false
let closeTimer = 0

function cueFocus(time: number) {
  const cue = demoCues.value.find((item) => time < item.until)
  if (cue?.focus) return cue.focus
  if (cue?.tilt === "left") return "chat"
  if (cue?.tilt === "right") return "tree"
  return "full"
}

function onDemoTime(event: Event) {
  const video = event.target
  if (!(video instanceof HTMLVideoElement)) return
  const rate = cueFocus(video.currentTime) === "chat" ? PLAY_CHAT : PLAY_REST
  if (video.playbackRate !== rate) video.playbackRate = rate
}

async function loadCues() {
  try {
    const response = await fetch(withBase(`/shots/${locale.value}/workbench.cues.json`))
    demoCues.value = response.ok ? await response.json() : []
  } catch {
    demoCues.value = []
  }
}

onMounted(() => {
  bootDocsLocale()
  void loadCues()
})

watch(locale, () => {
  void loadCues()
})

function mainBox(rect: DOMRect) {
  const main = frameEl.value?.closest("main")
  const base = main instanceof HTMLElement ? main.getBoundingClientRect() : new DOMRect()
  return new DOMRect(rect.left - base.left, rect.top - base.top, rect.width, rect.height)
}

function placeShot(box: DOMRect, transform: string, animate: boolean) {
  const style: Record<string, string> = {
    position: "absolute",
    top: `${box.top}px`,
    left: `${box.left}px`,
    width: `${box.width}px`,
    height: `${box.height}px`,
    margin: "0",
    transform,
  }
  if (!animate) style.transition = "none"
  frameStyle.value = style
}

function shotChrome() {
  const frame = frameEl.value
  const video = frame?.querySelector("video")
  if (!frame || !(video instanceof HTMLVideoElement) || !video.offsetWidth || !video.offsetHeight) return null
  return {
    horizontal: frame.offsetWidth - video.offsetWidth,
    vertical: frame.offsetHeight - video.offsetHeight,
    ratio: video.offsetHeight / video.offsetWidth,
  }
}

function heightForWidth(width: number) {
  const chrome = shotChrome()
  if (!chrome || !origin) return origin ? origin.height * (width / origin.width) : width
  return chrome.vertical + Math.max(0, width - chrome.horizontal) * chrome.ratio
}

function widthForHeight(height: number) {
  const chrome = shotChrome()
  if (!chrome || !origin || !chrome.ratio) return origin ? origin.width * (height / origin.height) : height
  return chrome.horizontal + Math.max(0, height - chrome.vertical) / chrome.ratio
}

function centerShot() {
  if (!origin) return
  const maxHeight = window.innerHeight - 16
  let width = Math.min(window.innerWidth - 16, Math.max(origin.width * 1.9, window.innerWidth * 0.92))
  let height = heightForWidth(width)
  if (height > maxHeight) {
    height = maxHeight
    width = widthForHeight(height)
  }
  const top = Math.max(8, (window.innerHeight - height) / 2)
  const left = (window.innerWidth - width) / 2
  placeShot(mainBox(new DOMRect(left, top, width, height)), SHOT_FLAT, true)
}

function openShot() {
  window.clearTimeout(closeTimer)
  closing = false
  const el = frameEl.value
  if (!el) return
  if (lifted.value) {
    centerShot()
    return
  }
  const rect = el.getBoundingClientRect()
  if (!el.offsetWidth || !el.offsetHeight) return
  origin = mainBox(new DOMRect(rect.left, rect.top, el.offsetWidth, el.offsetHeight))
  if (slotEl.value) slotEl.value.style.height = `${el.offsetHeight}px`
  lifted.value = true
  placeShot(origin, SHOT_FLAT, false)
  requestAnimationFrame(() => {
    requestAnimationFrame(() => centerShot())
  })
}

function scheduleClose() {
  window.clearTimeout(closeTimer)
  closeTimer = window.setTimeout(() => {
    if (!origin || !lifted.value) return
    closing = true
    placeShot(origin, SHOT_FLAT, true)
  }, SHOT_CLOSE_DELAY_MS)
}

function onFrameTransition(event: TransitionEvent) {
  if (event.propertyName !== "width" || !closing) return
  closing = false
  lifted.value = false
  frameStyle.value = {}
  origin = null
  if (slotEl.value) slotEl.value.style.height = ""
}

onBeforeUnmount(() => window.clearTimeout(closeTimer))

const route = useRoute()

function current(link: string) {
  return route.path === link || route.path.startsWith(link)
}
</script>

<template>
  <div class="home">
    <div class="home-bg" aria-hidden="true">
      <span class="orb orb-green" />
      <span class="orb orb-teal" />
      <span class="grid" />
    </div>

    <header class="nav">
      <a class="brand" :href="withBase('/')">
        <img :src="withBase('/icon.png')" width="28" height="28" alt="" />
        Multara
      </a>
      <nav class="nav-links">
        <a
          v-for="item in navItems"
          :key="item.link"
          :href="withBase(item.link)"
          :class="{ on: current(item.link) }"
          :aria-current="current(item.link) ? 'page' : undefined"
        >
          {{ item.text }}
        </a>
      </nav>
      <div class="nav-actions">
        <a class="ghost" :href="REPO_URL">GitHub</a>
        <a class="solid" :href="withBase('/download/')">{{ text.download }}</a>
        <LangSwitch />
      </div>
    </header>

    <main>
      <section class="hero">
        <div class="copy">
          <p class="kicker">Local-first</p>
          <h1>{{ text.heroTitle }}<br /><span>{{ text.heroTitleEm }}</span></h1>
          <p class="lead">{{ text.lead }}</p>
          <div class="cta">
            <a class="solid" :href="withBase('/download/')">{{ text.downloadApp }}</a>
            <a class="ghost" :href="withBase('/workbench/')">{{ text.seeWorkbench }}</a>
          </div>
        </div>
        <div
          ref="slotEl"
          class="hero-slot"
          @mouseenter="openShot"
          @mouseleave="scheduleClose"
        >
          <div
            ref="frameEl"
            class="frame hero-frame"
            :class="{ lifted }"
            :style="frameStyle"
            @transitionend="onFrameTransition"
          >
            <WindowChrome />
            <div class="frame-view">
              <video
                autoplay
                muted
                loop
                playsinline
                :key="`${locale}-workbench`"
                :poster="withBase(`/shots/${locale}/workbench.png`)"
                :src="withBase(`/shots/${locale}/workbench.webm`)"
                @timeupdate="onDemoTime"
              />
            </div>
          </div>
        </div>
      </section>

      <div class="ticker" aria-hidden="true">
        <div class="ticker-track" :style="{ animationDuration: tickerDuration }">
          <div v-for="copy in tickerCopies" :key="copy" class="ticker-group">
            <span v-for="brand in brands" :key="`${copy}-${brand.id}`">
              <ProviderLogo :provider="brand.icon || brand.id" :size="22" />
              {{ brand.label }}
            </span>
          </div>
        </div>
      </div>

      <section v-for="feature in features" :key="feature.id" class="feature">
        <p class="kicker">{{ feature.kicker }}</p>
        <h2>{{ feature.title }}</h2>
        <p>{{ feature.text }}</p>
        <figure class="frame">
          <WindowChrome />
          <video
            v-if="feature.video"
            autoplay
            muted
            loop
            playsinline
            :key="`${locale}-${feature.video}`"
            :poster="withBase(`/shots/${locale}/${feature.shot}`)"
            :src="withBase(`/shots/${locale}/${feature.video}`)"
            :aria-label="feature.alt"
          />
          <img v-else :src="withBase(`/shots/${locale}/${feature.shot}`)" :alt="feature.alt" />
        </figure>
      </section>

      <FeatureStory />
    </main>

    <footer class="foot">
      <span>{{ text.footer }}</span>
      <a :href="RELEASES_URL">GitHub Releases</a>
    </footer>
  </div>
</template>
