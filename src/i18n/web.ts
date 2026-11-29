import type { Locale, MessageCatalog } from "./types";

/** 网页设备：配对页、连接状态、主机端网页访问设置 */
const parts: Record<Locale, MessageCatalog> = {
  "zh-CN": {},
  en: {},
  "zh-TW": {},
  ja: {},
  ko: {},
};

export function webMessages(locale: Locale): MessageCatalog {
  return parts[locale];
}