import { defineConfig } from "vitepress"
import { REPO_URL } from "./site"
import { DOCS_LOCALES, LOCALE_LABEL, type DocsLocale } from "./theme/home/locale"
import { docsTheme } from "./theme/home/docs-outline"

const base = process.env.DOCS_BASE ?? "/"

const locales: Record<string, { label: string; lang: DocsLocale; themeConfig: ReturnType<typeof docsTheme> }> = {}
for (const id of DOCS_LOCALES) {
  locales[id === "zh-CN" ? "root" : id] = {
    label: LOCALE_LABEL[id],
    lang: id,
    themeConfig: docsTheme(id),
  }
}

export default defineConfig({
  title: "Multara",
  description: "一个窗口，容纳本机上的每一个 AI 编程智能体。",
  lang: "zh-CN",
  base,
  cleanUrls: true,
  appearance: "dark",
  titleTemplate: ":title · Multara",
  head: [["link", { rel: "icon", href: `${base}icon.png` }]],
  locales,
  themeConfig: {
    logo: "/icon.png",
    siteTitle: "Multara",
    socialLinks: [{ icon: "github", link: REPO_URL }],
    search: { provider: "local" },
  },
})
