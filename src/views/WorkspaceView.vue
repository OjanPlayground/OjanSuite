<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { Copy, RefreshCw, Trash2 } from 'lucide-vue-next'
import { useApp } from '../stores/app'
import { useWorkspace, type Readiness } from '../stores/workspace'
import { useCleaner } from '../stores/cleaner'
import { relTime, tilde } from '../lib/format'

const app = useApp()
const ws = useWorkspace()
const cleaner = useCleaner()
const line = '1px solid rgba(255,255,255,.05)'

const repo = computed(() => ws.repo)
const rd = computed<Readiness | 'loading' | string | null>(() => (repo.value ? ws.readiness[repo.value.path] ?? null : null))
const ready = computed(() => (rd.value && typeof rd.value === 'object' ? rd.value : null))
const TOOL: Record<string, string> = { match: '#34D399', attention: '#FBBF24', unverified: '#6B7280' }
const summary = computed(() => {
  const c = repo.value
  if (!c) return ''
  const parts = [c.staged && `${c.staged} staged`, c.unstaged && `${c.unstaged} diubah`, c.untracked && `${c.untracked} untracked`].filter(Boolean)
  return parts.length ? parts.join(' • ') : 'Working tree bersih'
})
const cmds = computed(() => {
  const s = ws.settings, r = ready.value
  if (!s || !r) return []
  return [...(r.hasGo ? s.goChecklist : []), ...(r.hasFlutter ? s.flutterChecklist : [])]
})

async function changeRoot() {
  const dir = await open({ directory: true, defaultPath: ws.settings?.root ?? ws.suggested ?? undefined, title: 'Pilih folder untuk dipindai' })
  if (typeof dir === 'string') ws.setRoot(dir)
}

// Port editor (saved per checkout group).
const editPorts = ref(false)
const portText = ref('')
watch(repo, () => (editPorts.value = false))
function startPorts() {
  portText.value = (ready.value?.ports ?? []).map((p) => p.port).join(', ')
  editPorts.value = true
}
function savePorts() {
  const ports = portText.value.split(/[\s,]+/).filter(Boolean).map(Number)
  if (ports.some((p) => !Number.isInteger(p) || p < 1 || p > 65535)) return app.notify('Port harus angka 1–65535', '#FBBF24')
  ws.savePorts(repo.value!.path, ports)
  editPorts.value = false
}

/** Workspace → Cleaner: look for dormant repos under this root with a Smart Scan. */
function dormantInCleaner() {
  const root = ws.settings?.root
  if (!root) return
  const c = (app.prefs.cleaner ??= { dormancyDays: 60, minAppMb: 500, minPersonalMb: 300, apps: true, dev: true, personal: true, repoRoots: [] })
  if (!c.repoRoots.includes(root)) c.repoRoots.push(root)
  app.go('cleaner')
  cleaner.filter = 'all'
  cleaner.scan()
}
</script>

<template>
  <div v-if="!ws.settings?.root" class="grid h-full place-items-center">
    <div class="flex flex-col items-center gap-3 text-center" style="max-width:420px">
      <h1 class="h1">Workspace</h1>
      <p class="sub m-0">Pilih folder tempat checkout Git disimpan. Workspace memeriksa status Git dan kesiapan toolchain Go, Flutter, dan Node.js — tanpa mengubah repo.</p>
      <div class="flex gap-2"><button class="b p" @click="changeRoot">Pilih folder…</button><button v-if="ws.suggested" class="b" @click="ws.setRoot(ws.suggested)">Pakai {{ tilde(ws.suggested, app.home) }}</button></div>
    </div>
  </div>
  <div v-else class="flex h-full">
    <div class="flex-none overflow-auto" style="width:290px;border-right:1px solid rgba(255,255,255,.07);background:#0E1116;padding:16px 10px">
      <div class="flex items-center" style="padding:0 8px 10px">
        <button class="m truncate" style="font-size:12px;color:#9CA3AF" title="Ganti folder" @click="changeRoot">{{ tilde(ws.settings.root, app.home) }}</button>
        <span class="m ml-auto" style="font-size:11px;color:#6B7280">{{ ws.checkouts.length }} repo</span>
        <button class="b g s i ml-1" :disabled="ws.scanning" aria-label="Pindai ulang" @click="ws.scan()"><RefreshCw :size="12" :stroke-width="1.8" :class="ws.scanning && 'animate-spin'" /></button>
      </div>
      <button v-for="c in ws.checkouts" :key="c.path" :aria-current="c.path === repo?.path ? 'true' : undefined" class="flex w-full items-center gap-2.5 text-left" style="padding:8px 10px;border-radius:8px" :style="{ background: c.path === repo?.path ? 'rgba(56,189,248,.1)' : 'transparent' }" @click="ws.pick(c.path)">
        <span class="dot" :style="{ background: c.dirty ? '#FBBF24' : '#34D399' }" :aria-label="c.dirty ? 'Ada perubahan' : 'Bersih'" />
        <span class="flex min-w-0 flex-1 flex-col"><span class="truncate" style="font-weight:500">{{ c.name }}</span><span class="m truncate" style="font-size:11px;color:#6B7280">{{ c.detached ? 'detached' : c.branch }}</span></span>
        <span v-if="c.ahead || c.behind" class="m" style="font-size:11px;color:#6B7280">↑{{ c.ahead ?? 0 }} ↓{{ c.behind ?? 0 }}</span>
      </button>
      <p v-if="!ws.checkouts.length && !ws.scanning" style="padding:8px 10px;color:#9CA3AF">Tidak ada checkout Git di folder ini.</p>
      <p v-for="i in ws.issues" :key="i" style="padding:4px 10px;color:#FBBF24;font-size:11.5px">{{ i }}</p>
    </div>

    <div v-if="repo" class="flex flex-1 flex-col gap-4 overflow-auto" style="padding:28px 32px 40px">
      <div class="flex items-end gap-4">
        <div class="min-w-0 flex-1">
          <h1 class="h1 truncate">{{ repo.name }}</h1>
          <div class="mt-1.5 flex items-center gap-2.5"><span class="m truncate" style="font-size:12px;color:#6B7280">{{ tilde(repo.path, app.home) }}</span><span class="chip" style="padding:1px 8px">{{ repo.detached ? 'detached' : repo.branch }}</span><span class="m" style="font-size:12px;color:#9CA3AF">↑{{ repo.ahead ?? '–' }} ↓{{ repo.behind ?? '–' }}</span></div>
        </div>
        <button class="b" title="Cari repo dorman di folder ini dengan Smart Scan Cleaner" @click="dormantInCleaner"><Trash2 :size="13" :stroke-width="1.8" />Repo dorman</button>
        <button class="b" @click="ws.openFinder(repo.path)">Finder</button>
        <button class="b p" @click="ws.openEditor(repo.path)">Buka di Editor</button>
      </div>

      <div class="card">
        <div class="flex items-center gap-2" style="padding:14px 16px 10px"><span class="dot" :style="{ background: repo.dirty ? '#FBBF24' : '#34D399' }" /><h2 class="h2">Status Git</h2><span class="ml-auto" style="color:#9CA3AF;font-size:12px">{{ summary }}</span></div>
        <div v-for="[k, n, c] in [['M', repo.unstaged, '#FBBF24'], ['S', repo.staged, '#34D399'], ['??', repo.untracked, '#9CA3AF']] as const" v-show="n" :key="k" class="flex items-center gap-3" style="padding:7px 16px" :style="{ borderTop: line }">
          <span class="m" style="width:20px;font-size:12px;font-weight:500" :style="{ color: c }">{{ k }}</span><span class="m" style="font-size:12px">{{ n }} file {{ k === 'M' ? 'diubah belum di-stage' : k === 'S' ? 'siap di-commit' : 'belum dilacak' }}</span>
        </div>
        <div class="flex gap-2" style="padding:10px 16px;border-top:1px solid rgba(255,255,255,.06);color:#9CA3AF;font-size:12px">
          <span>HEAD:</span><span class="m sel-text" style="color:#F3F4F6">{{ repo.head?.slice(0, 12) ?? '—' }}</span>
          <span class="ml-auto">{{ repo.upstream ? `upstream ${repo.upstream}` : 'tanpa upstream' }} • dicek {{ relTime(ws.scannedAt) }}</span>
        </div>
      </div>

      <div class="grid grid-cols-2 gap-4">
        <div class="card">
          <div class="flex items-center" style="padding:14px 16px 10px"><h2 class="h2">Toolchain Readiness</h2><button class="b g s ml-auto" aria-label="Periksa ulang toolchain" @click="ws.loadReadiness(repo.path, true)"><RefreshCw :size="12" :stroke-width="1.8" /></button></div>
          <p v-if="rd === 'loading'" class="m-0" style="padding:10px 16px;color:#9CA3AF" :style="{ borderTop: line }">Memeriksa toolchain…</p>
          <p v-else-if="typeof rd === 'string'" class="m-0" style="padding:10px 16px;color:#F87171" :style="{ borderTop: line }">{{ rd }}</p>
          <template v-else-if="ready">
            <div v-for="t in ready.tools" :key="t.name" class="flex items-center gap-2.5" style="padding:8px 16px" :style="{ borderTop: line }" :title="[t.note, t.path, t.source].filter(Boolean).join('\n')">
              <span class="dot" :style="{ background: TOOL[t.status] }" /><span style="width:96px;font-weight:500">{{ t.name }}</span>
              <span class="m flex-1 truncate" style="font-size:12px;color:#9CA3AF">{{ t.detected ?? 'tidak ditemukan' }}{{ t.requested ? ` • butuh ${t.requested}` : '' }}</span>
              <button v-if="t.note" class="b g s" @click="app.copy(t.note!, 'Catatan disalin')">Salin catatan</button>
            </div>
            <p v-if="!ready.tools.length" class="m-0" style="padding:10px 16px;color:#9CA3AF" :style="{ borderTop: line }">Tidak ada manifest Go, Flutter, atau Node.js di checkout ini.</p>
            <p v-for="i in ready.issues" :key="i" class="m-0" style="padding:8px 16px;color:#FBBF24;font-size:12px" :style="{ borderTop: line }">{{ i }}</p>
          </template>
        </div>
        <div class="card">
          <div class="flex items-center" style="padding:14px 16px 10px"><h2 class="h2">Port localhost</h2><button class="b g s ml-auto" @click="startPorts">Atur port</button></div>
          <div v-if="editPorts" class="flex gap-2" style="padding:10px 16px" :style="{ borderTop: line }">
            <input v-model="portText" class="field m flex-1" placeholder="3000, 8080" aria-label="Daftar port" @keydown.enter="savePorts" /><button class="b s" @click="savePorts">Simpan</button>
          </div>
          <div v-for="p in ready?.ports ?? []" :key="p.port" class="flex items-center gap-2.5" style="padding:8px 16px" :style="{ borderTop: line }">
            <span class="dot" :style="{ background: p.status === 'used' ? '#34D399' : '#6B7280' }" /><span class="m" style="width:56px;font-weight:500">:{{ p.port }}</span>
            <span class="flex-1" style="color:#9CA3AF;font-size:12px">{{ p.status === 'used' ? p.process ?? 'dipakai' : p.status === 'free' ? 'kosong' : 'tidak diketahui' }}</span>
          </div>
          <p v-if="ready && !ready.ports.length && !editPorts" class="m-0" style="padding:12px 16px;color:#9CA3AF" :style="{ borderTop: line }">Belum ada port yang dipantau untuk repo ini.</p>
        </div>
      </div>

      <div v-if="cmds.length" class="card flex flex-col gap-2" style="padding:14px 16px">
        <h2 class="h2" style="margin-bottom:2px">Perintah cepat</h2>
        <div v-for="c in cmds" :key="c" class="flex items-center gap-2.5" style="padding:6px 6px 6px 12px;border-radius:8px;background:#0F1217;border:1px solid rgba(255,255,255,.06)">
          <span class="m" style="color:#6B7280;font-size:12px">$</span><code class="m flex-1" style="font-size:12px">{{ c }}</code>
          <button class="b g s" :aria-label="`Salin ${c}`" @click="app.copy(`cd ${repo.path} && ${c}`, `Disalin: ${c}`)"><Copy :size="13" :stroke-width="1.8" />Salin</button>
        </div>
      </div>
    </div>
  </div>
</template>
