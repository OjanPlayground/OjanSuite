<script setup lang="ts">
import { onMounted, onBeforeUnmount } from 'vue'
import { Search, Settings as Gear } from 'lucide-vue-next'
import { useApp, MODULES, DOT, type View } from './stores/app'
import { useCleaner } from './stores/cleaner'
import { useShield } from './stores/shield'
import { useRelease } from './stores/release'
import { useWorkspace } from './stores/workspace'
import { MODULE_ICON } from './lib/icons'
import HomeView from './views/HomeView.vue'
import CleanerView from './views/CleanerView.vue'
import ShieldView from './views/ShieldView.vue'
import PdfView from './modules/pdf/PdfView.vue'
import ReleaseView from './views/ReleaseView.vue'
import WorkspaceView from './views/WorkspaceView.vue'
import { call } from './lib/ipc'
import ResourcesView from './views/ResourcesView.vue'
import SettingsView from './views/SettingsView.vue'
import CommandPalette from './components/CommandPalette.vue'
import Onboarding from './components/Onboarding.vue'
import ToastHost from './components/ToastHost.vue'

const app = useApp()
const cleaner = useCleaner()
const shield = useShield()
const release = useRelease()
const ws = useWorkspace()

let menuTimer: number
async function menuRequest() {
  if (await call<boolean>('resources_requested').catch(() => false)) app.go('resources')
}
onMounted(async () => {
  await app.load()
  await menuRequest()
  window.addEventListener('focus', menuRequest)
  menuTimer = window.setInterval(() => { if (document.hasFocus()) menuRequest() }, 3000)
  cleaner.loadDisk()
  shield.refresh()
  release.load()
  ws.init()
})

function onKey(e: KeyboardEvent) {
  const m = e.metaKey || e.ctrlKey
  const k = e.key.toLowerCase()
  if (m && !e.shiftKey && k === 'k') { e.preventDefault(); app.palette = !app.palette; return }
  if (m && e.key === ',') { e.preventDefault(); app.go('settings'); return }
  if (m && e.shiftKey && k === 'd') { e.preventDefault(); app.go('cleaner'); cleaner.scan(); return }
  if (m && e.shiftKey && k === 's') { e.preventDefault(); app.go('shield'); shield.startScan('quick'); return }
  if (e.ctrlKey && e.metaKey && k === 'l') { e.preventDefault(); if (shield.vault?.unlocked) shield.lock(); return }
  if (m && !e.shiftKey && !e.altKey && e.key >= '1' && e.key <= String(MODULES.length)) { e.preventDefault(); app.go(MODULES[+e.key - 1].id); return }
}
onMounted(() => window.addEventListener('keydown', onKey))
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKey)
  window.removeEventListener('focus', menuRequest)
  clearInterval(menuTimer)
})

const nav = (id: View) => ({ cls: 'nv' + (app.view === id ? ' on' : ''), cur: app.view === id ? ('page' as const) : undefined })
</script>

<template>
  <div class="flex h-full" style="background:#0B0D10">
    <aside class="flex w-[220px] flex-none flex-col" style="background:#12151B;border-right:1px solid rgba(255,255,255,.07);padding:16px 10px 12px">
      <!-- Native traffic lights sit here (overlay title bar); the area drags the window. -->
      <div data-tauri-drag-region class="h-4" />
      <div data-tauri-drag-region class="flex items-center gap-[9px]" style="padding:24px 10px 14px">
        <svg width="22" height="22" viewBox="0 0 24 24" fill="none" aria-hidden="true"><rect x="2.5" y="2.5" width="19" height="19" rx="6" stroke="#38BDF8" stroke-width="1.6" /><circle cx="12" cy="12" r="4" stroke="#F3F4F6" stroke-width="1.6" /></svg>
        <span class="pointer-events-none" style="font-weight:600;font-size:14px;letter-spacing:-.01em">OjanSuite</span>
      </div>
      <nav aria-label="Modul" class="flex flex-col gap-0.5">
        <button v-for="(m, i) in MODULES" :key="m.id" :class="nav(m.id).cls" :aria-current="nav(m.id).cur" @click="app.go(m.id)">
          <component :is="MODULE_ICON[m.id]" :size="16" :stroke-width="1.7" aria-hidden="true" />
          <span class="flex-1">{{ m.label }}</span>
          <span class="m" style="font-size:11px;color:#6B7280">⌘{{ i + 1 }}</span>
        </button>
      </nav>
      <div class="mt-auto flex items-center gap-1.5" style="padding:0 2px 0 6px">
        <span class="m inline-flex items-center gap-[7px]" style="height:26px;padding:0 10px;border-radius:99px;border:1px solid rgba(255,255,255,.08);font-size:11px;color:#9CA3AF">
          <span class="dot" style="width:6px;height:6px;background:#34D399" />Local-First • Rust
        </span>
        <button :class="'b g i ml-auto' + (app.view === 'settings' ? ' on' : '')" aria-label="Pengaturan" :aria-current="app.view === 'settings' ? 'page' : undefined" @click="app.go('settings')">
          <Gear :size="16" :stroke-width="1.7" />
        </button>
      </div>
    </aside>

    <div class="relative flex min-w-0 flex-1 flex-col">
      <header data-tauri-drag-region class="relative flex flex-none items-center" style="height:52px;padding:0 20px 0 28px;border-bottom:1px solid rgba(255,255,255,.07)">
        <span class="pointer-events-none" style="color:#6B7280">OjanSuite</span>
        <span class="pointer-events-none" style="color:#6B7280;padding:0 8px">/</span>
        <span class="pointer-events-none" style="font-weight:500">{{ app.crumb }}</span>
        <button aria-label="Buka command palette" class="absolute left-1/2 flex -translate-x-1/2 items-center gap-2" style="width:340px;height:30px;border-radius:8px;background:#12151B;border:1px solid rgba(255,255,255,.09);padding:0 8px 0 11px;color:#6B7280" @click="app.palette = true">
          <Search :size="14" :stroke-width="1.8" />
          <span class="flex-1 text-left">Cari modul, repo, build…</span>
          <span class="m" style="font-size:11px;padding:1px 6px;border-radius:5px;border:1px solid rgba(255,255,255,.1);color:#9CA3AF">⌘K</span>
        </button>
        <span class="ml-auto flex items-center gap-[7px]" style="color:#9CA3AF;font-size:12px">
          <span class="dot" style="width:6px;height:6px" :style="{ background: shield.guard?.active ? DOT.ok : DOT.bad }" />
          {{ shield.guard?.active ? 'Ransomware Guard aktif' : 'Ransomware Guard mati' }}
        </span>
      </header>

      <main class="min-h-0 flex-1 overflow-auto">
        <HomeView v-if="app.view === 'home'" />
        <CleanerView v-else-if="app.view === 'cleaner'" />
        <ShieldView v-else-if="app.view === 'shield'" />
        <KeepAlive><PdfView v-if="app.view === 'pdf'" /></KeepAlive>
        <ReleaseView v-if="app.view === 'release'" />
        <WorkspaceView v-else-if="app.view === 'workspace'" />
        <ResourcesView v-else-if="app.view === 'resources'" />
        <SettingsView v-else-if="app.view === 'settings'" />
      </main>
    </div>

    <Onboarding v-if="app.onboarding !== null" />
    <CommandPalette v-if="app.palette" />
    <ToastHost />
  </div>
</template>
