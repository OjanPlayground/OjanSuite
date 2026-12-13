<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { Search, Zap, Shield, Lock, FileText, Settings, House, GitBranch, Package, ScanSearch, RefreshCw } from 'lucide-vue-next'
import { useApp, MODULES } from '../stores/app'
import { useCleaner } from '../stores/cleaner'
import { useShield } from '../stores/shield'
import { useRelease, version, build } from '../stores/release'
import { useWorkspace } from '../stores/workspace'
import { MODULE_ICON } from '../lib/icons'

const app = useApp()
const cleaner = useCleaner()
const shield = useShield()
const release = useRelease()
const ws = useWorkspace()

interface Item { g: string; t: string; sub: string; icon: unknown; run: () => void }
const q = ref('')
const idx = ref(0)
const input = ref<HTMLInputElement | null>(null)
onMounted(() => nextTick(() => input.value?.focus()))
watch(q, () => (idx.value = 0))

const all = computed<Item[]>(() => [
  ...MODULES.map((m, i) => ({ g: 'Modul', t: m.label, sub: `⌘${i + 1}`, icon: MODULE_ICON[m.id], run: () => app.go(m.id) })),
  { g: 'Aksi', t: 'Smart Disk Scan', sub: 'Cleaner', icon: Zap, run: () => { app.go('cleaner'); cleaner.scan() } },
  { g: 'Aksi', t: 'Quick Malware Scan', sub: 'Shield', icon: Shield, run: () => { app.go('shield'); shield.startScan('quick') } },
  { g: 'Aksi', t: 'Full Malware Scan', sub: 'Shield', icon: ScanSearch, run: () => { app.go('shield'); shield.startScan('full') } },
  { g: 'Aksi', t: 'Audit Persistence', sub: 'Shield', icon: Shield, run: () => { app.go('shield'); shield.auditPersistence() } },
  { g: 'Aksi', t: shield.vault?.unlocked ? 'Kunci Brankas' : 'Buka Brankas', sub: 'Shield', icon: Lock, run: () => { app.go('shield'); shield.tab = 'vault'; if (shield.vault?.unlocked) shield.lock() } },
  { g: 'Aksi', t: 'Buka PDF', sub: 'PDF', icon: FileText, run: () => app.go('pdf') },
  { g: 'Aksi', t: 'Pindai folder build', sub: 'Release', icon: Package, run: () => { app.go('release'); release.scan() } },
  { g: 'Aksi', t: 'Cek semua repo', sub: 'Workspace', icon: RefreshCw, run: () => { app.go('workspace'); ws.scan() } },
  { g: 'Aksi', t: 'Pengaturan', sub: '⌘,', icon: Settings, run: () => app.go('settings') },
  { g: 'Aksi', t: 'Tampilkan onboarding', sub: 'Bantuan', icon: House, run: () => (app.onboarding = 0) },
  ...ws.checkouts.map((c) => ({ g: 'Repo', t: c.name, sub: c.branch, icon: GitBranch, run: () => { app.go('workspace'); ws.pick(c.path) } })),
  ...release.entries.map((e) => ({ g: 'Build', t: `${release.displayName(e)} ${version(e)} (${build(e)})`, sub: '.' + e.format, icon: Package, run: () => { app.go('release'); release.detail = e.path } })),
])

const list = computed(() => {
  const s = q.value.trim().toLowerCase()
  if (!s) return all.value.filter((x) => x.g === 'Modul' || x.g === 'Aksi')
  const words = s.split(/\s+/)
  return all.value.filter((x) => words.every((w) => `${x.t} ${x.sub} ${x.g}`.toLowerCase().includes(w))).slice(0, 14)
})

function run(i: number) {
  const item = list.value[i]
  if (!item) return
  app.palette = false
  item.run()
}
function onKey(e: KeyboardEvent) {
  if (e.key === 'Escape') { e.preventDefault(); app.palette = false }
  else if (e.key === 'ArrowDown') { e.preventDefault(); idx.value = Math.min(list.value.length - 1, idx.value + 1) }
  else if (e.key === 'ArrowUp') { e.preventDefault(); idx.value = Math.max(0, idx.value - 1) }
  else if (e.key === 'Enter') { e.preventDefault(); run(idx.value) }
}
const head = (i: number) => (i === 0 || list.value[i - 1].g !== list.value[i].g ? list.value[i].g : null)
</script>

<template>
  <div class="fixed inset-0 z-50 flex justify-center" style="background:rgba(5,6,8,.55);padding-top:120px" @click="app.palette = false">
    <div role="dialog" aria-modal="true" aria-label="Command palette" class="self-start overflow-hidden" style="width:600px;background:#151920;border:1px solid rgba(255,255,255,.12);border-radius:14px;box-shadow:0 30px 80px rgba(0,0,0,.6)" @click.stop>
      <div class="flex items-center gap-2.5" style="padding:0 14px;height:52px;border-bottom:1px solid rgba(255,255,255,.07);color:#6B7280">
        <Search :size="16" :stroke-width="1.8" />
        <input ref="input" v-model="q" placeholder="Lompat ke modul, cari repo atau build, jalankan scan…" aria-label="Perintah" autocomplete="off" class="flex-1 bg-transparent outline-none" style="color:#F3F4F6;font-size:15px" @keydown="onKey" />
        <span class="m" style="font-size:11px;padding:1px 6px;border-radius:5px;border:1px solid rgba(255,255,255,.1)">esc</span>
      </div>
      <div role="listbox" class="overflow-auto" style="max-height:360px;padding:6px">
        <template v-for="(x, i) in list" :key="x.g + x.t + x.sub">
          <div v-if="head(i)" style="padding:8px 10px 4px;font-size:11.5px;color:#6B7280">{{ head(i) }}</div>
          <button role="option" :aria-selected="i === idx" class="flex w-full items-center gap-2.5" style="height:38px;padding:0 10px;border-radius:8px" :style="{ background: i === idx ? 'rgba(56,189,248,.12)' : 'transparent' }" @click="run(i)" @mousemove="idx = i">
            <span class="grid" :style="{ color: i === idx ? '#38BDF8' : '#9CA3AF' }"><component :is="x.icon" :size="15" :stroke-width="1.7" /></span>
            <span class="flex-1 truncate text-left">{{ x.t }}</span>
            <span class="m" style="font-size:11.5px;color:#6B7280">{{ x.sub }}</span>
          </button>
        </template>
        <p v-if="!list.length" class="m-0 text-center" style="padding:18px;color:#9CA3AF">Tidak ada hasil.</p>
      </div>
      <div class="flex gap-4" style="padding:9px 14px;border-top:1px solid rgba(255,255,255,.07);font-size:11.5px;color:#6B7280">
        <span><span class="m">↑↓</span> navigasi</span><span><span class="m">↵</span> jalankan</span><span><span class="m">⌘1–6</span> modul</span>
      </div>
    </div>
  </div>
</template>
