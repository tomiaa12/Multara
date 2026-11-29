import type { Locale, MessageCatalog } from "./types";

/** 响应式外壳：应用栏、底部标签、更多抽屉 */
const parts: Record<Locale, MessageCatalog> = {
  "zh-CN": {},
  en: {},
  "zh-TW": {},
  ja: {},
  ko: {},
};

export function shellMessages(locale: Locale): MessageCatalog {
  return parts[locale];
}