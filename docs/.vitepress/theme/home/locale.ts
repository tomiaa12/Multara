import { ref } from "vue"

export const DOCS_LOCALES = ["zh-CN", "en", "zh-TW", "ja", "ko"] as const

export type DocsLocale = (typeof DOCS_LOCALES)[number]

export const LOCALE_LABEL: Record<DocsLocale, string> = {
  "zh-CN": "简体中文",
  en: "English",
  "zh-TW": "繁體中文",
  ja: "日本語",
  ko: "한국어",
}

const STORAGE_KEY = "multara-docs-locale"

export const locale = ref<DocsLocale>("zh-CN")

let booted = false

export function isDocsLocale(value: string): value is DocsLocale {
  return DOCS_LOCALES.some((item) => item === value)
}

export function resolveSystemLocale(language: string): DocsLocale {
  const raw = language.toLowerCase().replaceAll("_", "-")
  if (raw === "zh-tw" || raw === "zh-hk" || raw === "zh-mo" || raw.startsWith("zh-hant")) return "zh-TW"
  if (raw === "zh-cn" || raw.startsWith("zh")) return "zh-CN"
  if (raw === "ja" || raw.startsWith("ja-")) return "ja"
  if (raw === "ko" || raw.startsWith("ko-")) return "ko"
  if (raw === "en" || raw.startsWith("en-")) return "en"
  return "en"
}

export function bootDocsLocale() {
  if (booted || typeof window === "undefined") return
  booted = true
  const saved = window.localStorage.getItem(STORAGE_KEY) ?? ""
  const next = isDocsLocale(saved) ? saved : resolveSystemLocale(window.navigator.language)
  locale.value = next
  document.documentElement.lang = next
}

export function setDocsLocale(next: string) {
  if (!isDocsLocale(next)) return
  locale.value = next
  window.localStorage.setItem(STORAGE_KEY, next)
  document.documentElement.lang = next
}
