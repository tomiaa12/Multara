import type { Locale, MessageCatalog } from "./types";

/** 响应式页面与浮层：底部弹层、列表详情、工作台视图切换、任务紧凑列表 */
const parts: Record<Locale, MessageCatalog> = {
  "zh-CN": {},
  en: {},
  "zh-TW": {},
  ja: {},
  ko: {},
};

export function responsiveMessages(locale: Locale): MessageCatalog {
  return parts[locale];
}