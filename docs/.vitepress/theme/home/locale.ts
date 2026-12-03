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

export const locale = ref<DocsLocale>("zh-CN")

export function isDocsLocale(value: string): value is DocsLocale {
  return DOCS_LOCALES.some((item) => item === value)
}
