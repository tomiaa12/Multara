<script setup lang="ts">
import { watch } from "vue"
import { useData } from "vitepress"
import DefaultTheme from "vitepress/theme"
import HomeView from "./home/HomeView.vue"
import LangSwitch from "./home/LangSwitch.vue"
import { bootDocsLocale, locale } from "./home/locale"
import { siteCopy } from "./home/copy"

const { frontmatter } = useData()
const DocLayout = DefaultTheme.Layout
const navLinks = ["/download/"]

watch(locale, () => {
  if (typeof document === "undefined") return
  document.documentElement.lang = locale.value
  const copy = siteCopy(locale.value)
  const labels = copy.nav
  const names = [labels.download]
  const nodes = document.querySelectorAll<HTMLAnchorElement>(".VPNavBarMenuLink")
  nodes.forEach((node, index) => {
    const href = node.getAttribute("href") ?? ""
    const match = navLinks.findIndex((link) => href.endsWith(link) || href.endsWith(link.slice(0, -1)))
    if (match >= 0) node.textContent = names[match]
    else if (names[index]) node.textContent = names[index]
  })
  const foot = document.querySelector(".VPFooter .message")
  if (foot) foot.textContent = copy.footer
}, { flush: "post" })

bootDocsLocale()
</script>

<template>
  <HomeView v-if="frontmatter.shell" />
  <DocLayout v-else>
    <template #nav-bar-content-after>
      <LangSwitch />
    </template>
  </DocLayout>
</template>
