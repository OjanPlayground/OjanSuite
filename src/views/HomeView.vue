<script setup lang="ts">
import { computed } from 'vue'
import { Zap, Shield, FileText, GitBranch } from 'lucide-vue-next'
import { useApp, DOT } from '../stores/app'
import { useCleaner } from '../stores/cleaner'
import { useShield } from '../stores/shield'
import { useRelease, version, build } from '../stores/release'
import { useWorkspace } from '../stores/workspace'
import { MODULE_ICON } from '../lib/icons'
import { fmtBytes, relTime } from '../lib/format'

const app = useApp()
const cleaner = useCleaner()
const shield = useShield()
const release = useRelease()
const ws = useWorkspace()

const hr = new Date().getHours()
const greet = hr < 11 ? 'Selamat pagi' : hr < 15 ? 'Selamat siang' : hr < 19 ? 'Selamat sore' : 'Selamat malam'
const line = '1px solid rgba(255,255,255,.06)'

const tiles = computed(() => {
  const d = cleaner.disk, r = cleaner.report
  const latest = release.latest
  return [
    { go: 'cleaner', label: 'Penyimpanan', val: d ? `${fmtBytes(d.available_bytes)} tersisa` : '—', sub: r ? `${fmtBytes(cleaner.reclaimable)} bisa dibebaskan` : 'Belum dipindai • jalankan Smart Scan', dot: !r ? DOT.idle : cleaner.reclaimable > 0 ? DOT.warn : DOT.ok },
    { go: 'shield', label: 'Keamanan', val: shield.score === null ? (shield.auditing ? 'Memeriksa…' : '—') : `Skor ${shield.score}/100`, sub: `Ransomware Guard ${shield.guard?.active ? 'Aktif' : 'Nonaktif'}`, dot: shield.guard?.active ? DOT.ok : DOT.bad },
    { go: 'workspace', label: 'Workspace', val: ws.settings?.root ? `${ws.checkouts.length} Repo Git` : 'Belum diatur', sub: ws.settings?.root ? `${ws.dirtyCount} perubahan belum commit` : 'Pilih folder proyek', dot: !ws.settings?.root ? DOT.idle : ws.dirtyCount ? DOT.warn : DOT.ok },
    { go: 'release', label: 'Rilis Terbaru', val: latest ? `v${version(latest)} (build ${build(latest)})` : 'Belum ada build', sub: latest ? `.${latest.format} • ${release.displayName(latest)}` : 'Tambahkan folder build', dot: latest ? DOT.ok : DOT.idle },
  ] as const
})

const quick = [
  { label: 'Smart Disk Scan', sub: 'Cache & sisa build', icon: Zap, run: () => { app.go('cleaner'); cleaner.scan() } },
  { label: 'Quick Malware Scan', sub: 'Folder berisiko tinggi', icon: Shield, run: () => { app.go('shield'); shield.startScan('quick') } },
  { label: 'Buka PDF', sub: 'Viewer & editor', icon: FileText, run: () => app.go('pdf') },
  { label: 'Cek Repo', sub: `${ws.checkouts.length || 'Semua'} checkout lokal`, icon: GitBranch, run: () => { app.go('workspace'); ws.scan() } },
]
const acts = computed(() => app.prefs.acts ?? [])
</script>

<template>
  <div class="flex flex-col gap-7" style="padding:36px 40px 40px">
    <div class="flex items-end justify-between gap-4">
      <div>
        <h1 class="m-0" style="font-size:24px;font-weight:600;letter-spacing:-.015em">{{ greet }}</h1>
        <p v-if="cleaner.report" class="sub">Ada <span class="m" style="color:#F3F4F6">{{ fmtBytes(cleaner.reclaimable) }}</span> yang bisa dibebaskan dengan aman.</p>
        <p v-else class="sub">Jalankan Smart Scan untuk melihat ruang yang bisa dibebaskan dengan aman.</p>
      </div>
      <button class="b p" @click="cleaner.report ? app.go('cleaner') : (app.go('cleaner'), cleaner.scan())">{{ cleaner.report ? 'Tinjau Pembersihan' : 'Smart Scan' }}</button>
    </div>

    <div class="grid grid-cols-4 gap-3">
      <button v-for="t in tiles" :key="t.label" class="tile card flex flex-col gap-2" style="padding:16px 16px 14px;min-height:124px" @click="app.go(t.go)">
        <span class="flex items-center gap-2" style="color:#9CA3AF;font-size:12px"><span class="dot" :style="{ background: t.dot }" />{{ t.label }}</span>
        <span class="m" style="font-size:19px;font-weight:500;letter-spacing:-.01em;margin-top:6px">{{ t.val }}</span>
        <span style="color:#9CA3AF;font-size:12.5px">{{ t.sub }}</span>
      </button>
    </div>

    <section>
      <h2 class="h2" style="margin-bottom:10px">Aksi cepat</h2>
      <div class="card grid grid-cols-4 overflow-hidden">
        <button v-for="(q, i) in quick" :key="q.label" class="hv flex items-center gap-3 text-left" style="padding:14px 16px" :style="{ borderLeft: i ? line : '0' }" @click="q.run">
          <span class="grid flex-none place-items-center" style="width:32px;height:32px;border-radius:8px;background:#1C212B;border:1px solid rgba(255,255,255,.07);color:#38BDF8"><component :is="q.icon" :size="16" :stroke-width="1.7" /></span>
          <span class="flex flex-col"><span style="font-weight:500">{{ q.label }}</span><span style="color:#9CA3AF;font-size:12px">{{ q.sub }}</span></span>
        </button>
      </div>
    </section>

    <section>
      <h2 class="h2" style="margin-bottom:10px">Aktivitas terbaru</h2>
      <div class="card">
        <div v-for="(a, i) in acts" :key="a.at + a.text" class="flex items-center gap-3" style="padding:12px 16px" :style="{ borderTop: i ? line : '0' }">
          <span class="grid" style="color:#9CA3AF"><component :is="MODULE_ICON[a.kind]" :size="16" :stroke-width="1.7" /></span>
          <span class="flex-1">{{ a.text }}</span>
          <span style="color:#9CA3AF;font-size:12px;width:90px">{{ a.mod }}</span>
          <span class="m text-right" style="color:#6B7280;font-size:12px;width:120px">{{ relTime(a.at) }}</span>
        </div>
        <p v-if="!acts.length" class="m-0 text-center" style="padding:24px;color:#9CA3AF">Belum ada aktivitas. Scan, upload, dan pembersihan akan tercatat di sini.</p>
      </div>
    </section>
  </div>
</template>
