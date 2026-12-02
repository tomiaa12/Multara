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

watch(locale, () => {
  if (typeof document === "undefined") return
  document.documentElement.lang = locale.value
  const copy = siteCopy(locale.value)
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
