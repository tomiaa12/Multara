<script setup lang="ts">
import { watch } from "vue"
import { useData } from "vitepress"
import DefaultTheme from "vitepress/theme"
import HomeView from "./home/HomeView.vue"
import { isDocsLocale, locale } from "./home/locale"

const { frontmatter, lang } = useData()
const DocLayout = DefaultTheme.Layout

watch(lang, (value) => {
  if (isDocsLocale(value)) locale.value = value
  if (typeof document === "undefined") return
  document.documentElement.lang = value
}, { immediate: true })
</script>

<template>
  <HomeView v-if="frontmatter.shell" />
  <DocLayout v-else />
</template>
