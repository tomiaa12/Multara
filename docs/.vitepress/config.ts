import { defineConfig } from "vitepress"
import { nav, REPO_URL } from "./site"

const base = process.env.DOCS_BASE ?? "/"

export default defineConfig({
  title: "Multara",
  description: "一个窗口，容纳本机上的每一个 AI 编程智能体。",
  lang: "zh-CN",
  base,
  cleanUrls: true,
  appearance: "dark",
  titleTemplate: ":title · Multara",
  head: [["link", { rel: "icon", href: `${base}icon.png` }]],
  themeConfig: {
    logo: "/icon.png",
    siteTitle: "Multara",
    nav,
    socialLinks: [{ icon: "github", link: REPO_URL }],
    sidebar: false,
    outline: { label: "本页目录", level: [2, 3] },
    search: { provider: "local" },
    docFooter: { prev: "上一页", next: "下一页" },
    footer: {
      message: "本地优先的 AI 编程工作台",
      copyright: "Multara",
    },
  },
})
