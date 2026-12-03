import type { Theme } from "vitepress"
import DefaultTheme from "vitepress/theme"
import Layout from "./Layout.vue"
import SitePage from "./home/SitePage.vue"
import DocPage from "./home/DocPage.vue"
import "./overrides.css"

export default {
  extends: DefaultTheme,
  Layout,
  enhanceApp({ app }) {
    app.component("SitePage", SitePage)
    app.component("DocPage", DocPage)
  },
} satisfies Theme
