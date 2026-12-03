<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue"
import { useRoute, useRouter, withBase } from "vitepress"
import { DOCS_LOCALES, LOCALE_LABEL, isDocsLocale, locale, type DocsLocale } from "./locale"
import { docsLocalePrefix } from "./docs-outline"
import "./lang.css"

const open = ref(false)
const root = ref<HTMLElement | null>(null)
const route = useRoute()
const router = useRouter()

function toggle() {
  open.value = !open.value
}

function barePath() {
  const base = withBase("/").replace(/\/$/, "")
  if (!base || route.path === base) return "/"
  if (route.path.startsWith(`${base}/`)) return route.path.slice(base.length)
  return route.path
}

function targetPath(next: DocsLocale) {
  let path = barePath()
  if (path.length > 1 && path.endsWith("/")) path = path.slice(0, -1)
  for (const id of DOCS_LOCALES) {
    const prefix = docsLocalePrefix(id)
    if (!prefix) continue
    if (path === prefix) {
      path = "/"
      break
    }
    if (!path.startsWith(`${prefix}/`)) continue
    path = path.slice(prefix.length) || "/"
    break
  }
  if (path.length > 1 && path.endsWith("/")) path = path.slice(0, -1)
  const joined = path === "/" ? `${docsLocalePrefix(next)}/` : `${docsLocalePrefix(next)}${path}/`
  return withBase(joined)
}

function pick(next: string) {
  open.value = false
  if (!isDocsLocale(next) || next === locale.value) return
  void router.go(targetPath(next))
}

function onPointerDown(event: PointerEvent) {
  const target = event.target
  if (!(target instanceof Node) || root.value?.contains(target)) return
  open.value = false
}

onMounted(() => document.addEventListener("pointerdown", onPointerDown))
onBeforeUnmount(() => document.removeEventListener("pointerdown", onPointerDown))
</script>

<template>
  <div ref="root" class="lang-switch">
    <button type="button" :aria-expanded="open" aria-haspopup="listbox" @click="toggle">
      {{ LOCALE_LABEL[locale] }}
    </button>
    <ul v-if="open" class="lang-menu" role="listbox">
      <li v-for="id in DOCS_LOCALES" :key="id">
        <button type="button" role="option" :aria-selected="id === locale" :class="{ on: id === locale }" @click="pick(id)">
          {{ LOCALE_LABEL[id] }}
        </button>
      </li>
    </ul>
  </div>
</template>
