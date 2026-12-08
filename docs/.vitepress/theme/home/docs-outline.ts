import type { DocsLocale } from "./locale"
import { siteCopy } from "./copy"

export const DOC_SECTIONS = [
  { id: "guide", link: "/guide/" },
  { id: "workspace", link: "/guide/workspace/" },
  { id: "agents", link: "/guide/agents/" },
  { id: "integrations", link: "/guide/integrations/" },
  { id: "devices", link: "/guide/devices/" },
] as const

export type DocSectionId = (typeof DOC_SECTIONS)[number]["id"]

const SECTION_TEXT: Record<DocsLocale, Record<DocSectionId, string>> = {
  "zh-CN": {
    guide: "介绍",
    workspace: "需求开发",
    agents: "智能体",
    integrations: "集成",
    devices: "多设备",
  },
  en: {
    guide: "Introduction",
    workspace: "Project development",
    agents: "Agents",
    integrations: "Integrations",
    devices: "Devices",
  },
  "zh-TW": {
    guide: "介紹",
    workspace: "需求開發",
    agents: "智能體",
    integrations: "整合",
    devices: "多裝置",
  },
  ja: {
    guide: "紹介",
    workspace: "プロジェクト開発",
    agents: "エージェント",
    integrations: "連携",
    devices: "複数デバイス",
  },
  ko: {
    guide: "소개",
    workspace: "요구사항 개발",
    agents: "에이전트",
    integrations: "연동",
    devices: "여러 기기",
  },
}

const OUTLINE: Record<DocsLocale, string> = {
  "zh-CN": "本页目录",
  en: "On this page",
  "zh-TW": "本頁目錄",
  ja: "このページの内容",
  ko: "이 페이지에서",
}

const PAGER: Record<DocsLocale, { prev: string; next: string }> = {
  "zh-CN": { prev: "上一页", next: "下一页" },
  en: { prev: "Previous page", next: "Next page" },
  "zh-TW": { prev: "上一頁", next: "下一頁" },
  ja: { prev: "前のページ", next: "次のページ" },
  ko: { prev: "이전 페이지", next: "다음 페이지" },
}

const NOTE: Record<DocsLocale, string> = {
  "zh-CN": "这一节的正文还没写。",
  en: "This section is not written yet.",
  "zh-TW": "這一節的正文還沒寫。",
  ja: "この節の本文はまだありません。",
  ko: "이 절의 본문은 아직 없습니다.",
}

export function docsLocalePrefix(id: DocsLocale) {
  return id === "zh-CN" ? "" : `/${id}`
}

const RUNTIME_TEXT: Record<DocsLocale, string> = {
  "zh-CN": "运行时",
  en: "Runtimes",
  "zh-TW": "執行環境",
  ja: "ランタイム",
  ko: "런타임",
}

const SQUAD_TEXT: Record<DocsLocale, string> = {
  "zh-CN": "小队",
  en: "Squads",
  "zh-TW": "小隊",
  ja: "スクワッド",
  ko: "스쿼드",
}

const TASK_TEXT: Record<DocsLocale, string> = {
  "zh-CN": "任务",
  en: "Tasks",
  "zh-TW": "任務",
  ja: "タスク",
  ko: "작업",
}

const SIMULATOR_TEXT: Record<DocsLocale, string> = {
  "zh-CN": "设备",
  en: "Device",
  "zh-TW": "裝置",
  ja: "デバイス",
  ko: "기기",
}

export function docsNavItems(id: DocsLocale) {
  const prefix = docsLocalePrefix(id)
  return DOC_SECTIONS.map((section) => ({
    text: SECTION_TEXT[id][section.id],
    link: `${prefix}${section.link}`,
  }))
}

function sectionHref(id: DocsLocale, section: DocSectionId) {
  return `${docsLocalePrefix(id)}${DOC_SECTIONS.find((item) => item.id === section)!.link}`
}

export function docsSidebar(id: DocsLocale) {
  const prefix = docsLocalePrefix(id)
  return [
    { text: SECTION_TEXT[id].guide, link: sectionHref(id, "guide") },
    { text: RUNTIME_TEXT[id], link: `${prefix}/guide/runtimes/` },
    { text: "Skills & MCP", link: `${prefix}/guide/skills/` },
    { text: SECTION_TEXT[id].agents, link: sectionHref(id, "agents") },
    { text: SQUAD_TEXT[id], link: `${prefix}/guide/squads/` },
    { text: TASK_TEXT[id], link: `${prefix}/guide/tasks/` },
    { text: SECTION_TEXT[id].workspace, link: sectionHref(id, "workspace") },
    { text: SECTION_TEXT[id].integrations, link: sectionHref(id, "integrations") },
    { text: SIMULATOR_TEXT[id], link: `${prefix}/guide/simulator/` },
    { text: SECTION_TEXT[id].devices, link: sectionHref(id, "devices") },
  ]
}

export function docsOutline(id: DocsLocale) {
  const items = docsNavItems(id)
  const pages = {} as Record<DocSectionId, { title: string; note: string }>
  for (const section of DOC_SECTIONS) {
    pages[section.id] = { title: SECTION_TEXT[id][section.id], note: NOTE[id] }
  }
  return { nav: items, sidebar: docsSidebar(id), pages, outline: OUTLINE[id] }
}

export function docsTheme(id: DocsLocale) {
  return {
    nav: docsNavItems(id),
    sidebar: docsSidebar(id),
    outline: { label: OUTLINE[id], level: [2, 3] as [number, number] },
    docFooter: PAGER[id],
    footer: { message: siteCopy(id).footer, copyright: "Multara" },
  }
}
