<script setup lang="ts">
import { computed } from "vue"
import { locale } from "./locale"
import { siteCopy } from "./copy"

const props = defineProps<{ page: "product" | "workbench" | "agents" | "tasks" | "download" }>()
const page = computed(() => siteCopy(locale.value).pages[props.page])
const download = computed(() => props.page === "download")
</script>

<template>
  <h1>{{ page.title }}</h1>
  <p>{{ page.lead }}</p>
  <h2>{{ page.empty }}</h2>
  <p>{{ page.note }}</p>
  <p v-if="download">
    <a href="https://github.com/tomiaa12/Multara/releases/latest">GitHub Releases</a>
  </p>
</template>
