<script setup lang="ts">
defineProps<{
  /** 进行中时在容器顶部画一条无限进度，对齐 VS Code 的 ProgressBar.infinite。 */
  active?: boolean;
}>();
</script>

<template>
  <div v-if="active" class="ui-progress" role="progressbar">
    <div class="ui-progress-bit" />
  </div>
</template>

<style>
.ui-progress {
  position: absolute;
  z-index: 6;
  top: 0;
  right: 0;
  left: 0;
  height: 2px;
  overflow: hidden;
  pointer-events: none;
}
.ui-progress-bit {
  width: 2%;
  height: 2px;
  background: var(--color-accent);
  animation: ui-progress 4s linear infinite;
  transform: translate3d(0, 0, 0);
}
@keyframes ui-progress {
  from { transform: translateX(0%) scaleX(1); }
  50% { transform: translateX(2500%) scaleX(3); }
  to { transform: translateX(4900%) scaleX(1); }
}
</style>
