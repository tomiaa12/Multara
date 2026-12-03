<script setup lang="ts">
import { computed, watch } from "vue"
import { useData } from "vitepress"
import { isDocsLocale } from "./locale"
import { docsOutline, type DocSectionId } from "./docs-outline"

const props = defineProps<{ page: DocSectionId }>()
const { lang } = useData()
const page = computed(() => {
  const id = isDocsLocale(lang.value) ? lang.value : "zh-CN"
  return docsOutline(id).pages[props.page]
})

watch(page, (value) => {
  if (typeof document === "undefined") return
  document.title = `${value.title} · Multara`
}, { immediate: true })
</script>

<template>
  <h1>{{ page.title }}</h1>
  <p>{{ page.note }}</p>
</template>
