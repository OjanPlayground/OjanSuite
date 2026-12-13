<script setup lang="ts">
import { useApp } from '../stores/app'
const app = useApp()
</script>

<template>
  <div v-if="app.toast" role="status" class="fixed z-[60] flex items-center gap-3" style="right:18px;bottom:18px;max-width:460px;padding:10px 10px 10px 14px;background:#1A1F28;border:1px solid rgba(255,255,255,.12);border-radius:10px;box-shadow:0 16px 40px rgba(0,0,0,.5)">
    <span class="dot" :style="{ background: app.toast.dot }" />
    <span class="flex-1 sel-text" style="overflow-wrap:anywhere">{{ app.toast.msg }}</span>
    <button v-if="app.toast.fn" class="b s" @click="app.toast.fn">{{ app.toast.act }}</button>
    <button class="b g s i" aria-label="Tutup notifikasi" @click="app.toast = null">×</button>
  </div>
</template>
