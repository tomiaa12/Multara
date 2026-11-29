import type { Locale, MessageCatalog } from "./types";

/** 响应式外壳：应用栏、底部标签、更多抽屉 */
const parts: Record<Locale, MessageCatalog> = {
  "zh-CN": {
    "shell.more": "更多",
  },
  en: {
    "shell.more": "More",
  },
  "zh-TW": {
    "shell.more": "更多",
  },
  ja: {
    "shell.more": "その他",
  },
  ko: {
    "shell.more": "더보기",
  },
};

export function shellMessages(locale: Locale): MessageCatalog {
  return parts[locale];
}
