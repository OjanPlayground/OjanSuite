<script setup lang="ts">
import { computed, ref } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { Activity, Trash2, Shield, FileText, Package, GitBranch, Folder } from 'lucide-vue-next'
import { useApp, DOT } from '../stores/app'
import { useWorkspace } from '../stores/workspace'
import { call } from '../lib/ipc'
import { tilde } from '../lib/format'

const app = useApp()
const ws = useWorkspace()
const step = computed(() => app.onboarding ?? 0)
const fdaOpened = ref(false)

const mods = [
  { n: 'Cleaner', d: 'Audit penyimpanan & Trash yang aman', icon: Trash2 },
  { n: 'Shield', d: 'Antivirus, privasi, dan brankas', icon: Shield },
  { n: 'PDF', d: 'Lihat, anotasi, tanda tangan, konversi', icon: FileText },
  { n: 'Release', d: 'Katalog .apk, .aab, dan .ipa', icon: Package },
  { n: 'Resources', d: 'CPU, memori, dan otomatisasi lokal', icon: Activity },
  { n: 'Workspace', d: 'Repo Git dan kesiapan toolchain', icon: GitBranch },
]

function openFda() {
  call('shared_open_fda_settings').then(() => (fdaOpened.value = true), app.fail)
}
async function pickRoot() {
  const dir = await open({ directory: true, defaultPath: ws.settings?.root ?? ws.suggested ?? undefined, title: 'Pilih folder proyek' })
  if (typeof dir === 'string') await ws.setRoot(dir)
}
function finish() {
  app.onboarding = null
  app.prefs.onboarded = true
}
function next() {
  if (step.value < 2) app.onboarding = step.value + 1
  else { finish(); app.notify('OjanSuite siap dipakai', DOT.ok) }
}
</script>

<template>
  <div class="fixed inset-0 z-[45] grid place-items-center" style="background:rgba(5,6,8,.72)">
    <div role="dialog" aria-modal="true" aria-label="Selamat datang di OjanSuite" class="flex flex-col gap-[18px]" style="width:640px;background:#151920;border:1px solid rgba(255,255,255,.12);border-radius:16px;box-shadow:0 30px 80px rgba(0,0,0,.6);padding:26px 30px 22px">
      <div class="flex items-center gap-2">
        <span class="m" style="font-size:12px;color:#6B7280">Langkah {{ step + 1 }} dari 3</span>
        <span class="ml-auto flex gap-1.5"><span v-for="i in 3" :key="i" class="block" style="height:6px;border-radius:99px" :style="{ width: (i - 1 === step ? 18 : 6) + 'px', background: i - 1 <= step ? '#38BDF8' : '#2A303B' }" /></span>
      </div>

      <div v-if="step === 0" class="flex flex-col gap-3.5">
        <svg width="40" height="40" viewBox="0 0 24 24" fill="none" aria-hidden="true"><rect x="2.5" y="2.5" width="19" height="19" rx="6" stroke="#38BDF8" stroke-width="1.4" /><circle cx="12" cy="12" r="4" stroke="#F3F4F6" stroke-width="1.4" /></svg>
        <h2 class="m-0" style="font-size:22px;font-weight:600;letter-spacing:-.015em">Selamat datang di OjanSuite</h2>
        <p class="m-0" style="color:#9CA3AF">Lima alat developer &amp; macOS dalam satu jendela. Semuanya berjalan lokal — tanpa akun, tanpa cloud.</p>
        <div class="grid grid-cols-2 gap-2">
          <div v-for="m in mods" :key="m.n" class="flex gap-2.5" style="padding:12px;border-radius:10px;background:#12151B;border:1px solid rgba(255,255,255,.06)">
            <span class="grid pt-0.5" style="color:#38BDF8"><component :is="m.icon" :size="16" :stroke-width="1.7" /></span>
            <div class="flex flex-col"><span style="font-weight:500">{{ m.n }}</span><span style="color:#9CA3AF;font-size:12px">{{ m.d }}</span></div>
          </div>
        </div>
      </div>

      <div v-else-if="step === 1" class="flex flex-col gap-3.5">
        <h2 class="m-0" style="font-size:22px;font-weight:600;letter-spacing:-.015em">Beri izin yang dibutuhkan</h2>
        <p class="m-0" style="color:#9CA3AF">OjanSuite hanya membaca yang perlu untuk audit dan tidak pernah meminta sudo. Izin bisa dicabut kapan saja di System Settings.</p>
        <div style="background:#12151B;border:1px solid rgba(255,255,255,.07);border-radius:12px">
          <div class="flex items-center gap-3" style="padding:12px 14px">
            <span class="dot" :style="{ background: fdaOpened ? DOT.info : DOT.warn }" />
            <div class="flex flex-1 flex-col"><span style="font-weight:500">Full Disk Access</span><span style="color:#9CA3AF;font-size:12px">{{ fdaOpened ? 'Aktifkan OjanSuite di daftar, lalu buka ulang app.' : 'Cleaner & Shield membaca ~/Library untuk audit. Tanpa ini, folder terlindungi dilewati.' }}</span></div>
            <button class="b s" @click="openFda">Buka System Settings</button>
          </div>
          <div class="flex items-center gap-3" style="padding:12px 14px;border-top:1px solid rgba(255,255,255,.06)">
            <span class="dot" :style="{ background: DOT.ok }" />
            <div class="flex flex-1 flex-col"><span style="font-weight:500">Tanpa hak administrator</span><span style="color:#9CA3AF;font-size:12px">Folder yang ditolak macOS (TCC) dicatat dan dilewati, tidak dipaksa.</span></div>
          </div>
        </div>
      </div>

      <div v-else class="flex flex-col gap-3.5">
        <h2 class="m-0" style="font-size:22px;font-weight:600;letter-spacing:-.015em">Di mana proyekmu disimpan?</h2>
        <p class="m-0" style="color:#9CA3AF">Workspace memindai checkout Git dan memeriksa toolchain dari folder ini.</p>
        <div style="background:#12151B;border:1px solid rgba(255,255,255,.07);border-radius:12px">
          <div class="flex items-center gap-3" style="padding:11px 14px">
            <span class="grid" style="color:#9CA3AF"><Folder :size="15" :stroke-width="1.7" /></span>
            <span class="m flex-1">{{ ws.settings?.root ? tilde(ws.settings.root, app.home) : 'Belum dipilih' }}</span>
            <span style="color:#9CA3AF;font-size:12px">{{ ws.scanning ? 'Memindai…' : ws.settings?.root ? `${ws.checkouts.length} repo ditemukan` : '' }}</span>
          </div>
        </div>
        <div class="flex gap-2">
          <button class="b" @click="pickRoot">Pilih folder…</button>
          <button v-if="!ws.settings?.root && ws.suggested" class="b g" @click="ws.setRoot(ws.suggested)">Pakai {{ tilde(ws.suggested, app.home) }}</button>
        </div>
      </div>

      <div class="flex items-center gap-2 pt-1">
        <button class="b g" @click="finish">Lewati</button><span class="flex-1" />
        <button v-if="step > 0" class="b" @click="app.onboarding = step - 1">Kembali</button>
        <button class="b p" @click="next">{{ step === 2 ? 'Mulai pakai OjanSuite' : 'Lanjut' }}</button>
      </div>
    </div>
  </div>
</template>
