import type { Locale, MessageCatalog } from "./types";

/** 响应式页面与浮层：底部弹层、列表详情、工作台视图切换、任务紧凑列表 */
const parts: Record<Locale, MessageCatalog> = {
  "zh-CN": {
    "responsive.sheet.dismiss": "关闭面板",
    "responsive.sheet.actions": "操作",
  },
  en: {
    "responsive.sheet.dismiss": "Close panel",
    "responsive.sheet.actions": "Actions",
  },
  "zh-TW": {
    "responsive.sheet.dismiss": "關閉面板",
    "responsive.sheet.actions": "操作",
  },
  ja: {
    "responsive.sheet.dismiss": "パネルを閉じる",
    "responsive.sheet.actions": "操作",
  },
  ko: {
    "responsive.sheet.dismiss": "패널 닫기",
    "responsive.sheet.actions": "작업",
  },
};

export function responsiveMessages(locale: Locale): MessageCatalog {
  return parts[locale];
}
