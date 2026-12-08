<script setup lang="ts">
import { computed } from "vue"
import { withBase } from "vitepress"
import WindowChrome from "./WindowChrome.vue"
import { locale } from "./locale"
import { siteCopy } from "./copy"
import "./feature-story.css"

const text = computed(() => siteCopy(locale.value))

function shot(file: string) {
  return withBase(`/shots/${locale.value}/${file}`)
}
</script>

<template>
  <section class="story story-inbox">
    <div class="story-copy">
      <p class="kicker">Inbox</p>
      <h2>{{ text.inboxTitle }}</h2>
      <p>{{ text.inboxText }}</p>
    </div>
    <figure class="frame">
      <WindowChrome />
      <img :src="shot('inbox.png')" :alt="text.inboxAlt" />
    </figure>
  </section>

  <section class="story story-migrate">
    <div class="story-copy">
      <p class="kicker">Skills / MCP</p>
      <h2>{{ text.migrateTitle }}</h2>
      <p>{{ text.migrateText }}</p>
    </div>
    <div class="story-pair">
      <figure class="frame">
        <WindowChrome />
        <img :src="shot('skills.png')" :alt="text.skillsAlt" />
      </figure>
      <figure class="frame">
        <WindowChrome />
        <img :src="shot('mcp.png')" :alt="text.mcpAlt" />
      </figure>
    </div>
  </section>

  <section class="story story-channels">
    <div class="story-copy">
      <p class="kicker">Channels</p>
      <h2>{{ text.channelsTitle }}</h2>
      <p>{{ text.channelsText }}</p>
      <ul class="story-platforms">
        <li v-for="name in text.platforms" :key="name">{{ name }}</li>
      </ul>
    </div>
    <figure class="frame">
      <WindowChrome />
      <img :src="shot('channels.png')" :alt="text.channelsAlt" />
    </figure>
  </section>

  <section class="story story-remote">
    <figure class="frame">
      <WindowChrome />
      <img :src="shot('remote.png')" :alt="text.remoteAlt" />
    </figure>
    <div class="story-copy">
      <p class="kicker">Remote</p>
      <h2>{{ text.remoteTitle }}</h2>
      <p>{{ text.remoteText }}</p>
    </div>
  </section>

  <section class="story story-lab">
    <div class="story-copy">
      <p class="kicker">Device</p>
      <h2>{{ text.deviceTitle }}</h2>
      <p>{{ text.deviceText }}</p>
    </div>
    <figure class="frame">
      <WindowChrome />
      <img :src="shot('device-page.png')" :alt="text.deviceAlt" />
    </figure>
  </section>

  <section class="story story-devices">
    <div class="story-copy">
      <p class="kicker">Screens</p>
      <h2>{{ text.screensTitle }}</h2>
      <p>{{ text.screensText }}</p>
    </div>
    <div class="device-row">
      <figure class="device-slot device-slot-phone">
        <div class="device-scale">
        <div class="device device-iphone-14-pro device-black">
          <div class="device-frame">
            <img class="device-screen" :src="shot('screen-phone.png')" :alt="text.phoneAlt" />
          </div>
          <div class="device-stripe"></div>
          <div class="device-header"></div>
          <div class="device-sensors"></div>
          <div class="device-btns"></div>
          <div class="device-power"></div>
        </div>
        </div>
        <figcaption>iPhone</figcaption>
      </figure>
      <figure class="device-slot device-slot-pad">
        <div class="device-scale">
        <div class="device device-ipad-pro device-spacegray">
          <div class="device-frame">
            <img class="device-screen" :src="shot('screen-tablet.png')" :alt="text.padAlt" />
          </div>
          <div class="device-btns"></div>
          <div class="device-sensors"></div>
        </div>
        </div>
        <figcaption>iPad</figcaption>
      </figure>
      <figure class="frame bezel-web">
        <WindowChrome />
        <img :src="shot('tasks.png')" :alt="text.webAlt" />
        <figcaption>{{ text.webCaption }}</figcaption>
      </figure>
    </div>
  </section>
</template>
