<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { Lock, LockOpen, Copy, Upload, File as FileIcon, X, FileDown, Trash2, KeyRound, RefreshCw } from 'lucide-vue-next'
import { useApp, DOT } from '../stores/app'
import { useShield, type PostureStatus, type Severity, type ScamResult, type BreachResult } from '../stores/shield'
import { fmtBytes, relTime, tilde } from '../lib/format'
import { call, errMsg } from '../lib/ipc'

const app = useApp()
const s = useShield()
const line = '1px solid rgba(255,255,255,.06)'

const tabs = computed(() => [
  { id: 'postur', label: 'Postur & Scan', badge: s.scan?.threats.length || null },
  { id: 'monitor', label: 'Monitor', badge: null },
  { id: 'vault', label: 'Brankas & Shredder', badge: null },
  { id: 'quar', label: 'Karantina', badge: s.quarantine.length || null },
] as const)

const STATUS: Record<PostureStatus, [string, string, string]> = {
  secure: ['Aktif', '#34D399', 'rgba(52,211,153,.3)'],
  warning: ['Perlu perhatian', '#FBBF24', 'rgba(251,191,36,.3)'],
  critical: ['Nonaktif', '#F87171', 'rgba(248,113,113,.3)'],
  unknown: ['Tidak diketahui', '#9CA3AF', 'rgba(255,255,255,.12)'],
}
const SEV: Record<Severity, string> = { low: '#9CA3AF', medium: '#FBBF24', high: '#F87171', critical: '#F87171' }
const dash = computed(() => `${((163.36 * (s.score ?? 0)) / 100).toFixed(1)} 200`)
const scanLabel = computed(() => {
  const r = s.scan
  if (!r) return 'Belum ada scan di sesi ini • Quick Scan memeriksa Downloads, Applications, dan LaunchAgents'
  return `Scan terakhir ${relTime(r.started_at)} • ${r.files_scanned.toLocaleString('id')} file • ${r.threats.length ? `${r.threats.length} ancaman` : 'tidak ada ancaman'}${r.restricted_paths.length ? ` • ${r.restricted_paths.length} folder dilewati (TCC)` : ''}`
})
async function scanFile() {
  const p = await open({ title: 'Pilih file atau folder untuk dipindai' })
  if (typeof p === 'string') s.startScan('custom_path', p)
}

// ---- monitor ----
const media = (dev: string) => s.media.find((m) => m.device === dev)
const scamInput = ref('')
const scam = ref<ScamResult | null>(null)
async function checkScam() {
  if (!scamInput.value.trim()) return
  scam.value = await s.analyzeScam(scamInput.value.trim()).catch((e) => { app.fail(e); return null })
}
watch(() => s.tab, (t) => {
  if (t === 'monitor') { s.loadMonitor(); if (!s.persistence) s.auditPersistence() }
  if (t === 'quar') s.loadQuarantine()
}, { immediate: true })

// ---- vault ----
const master = ref('')
const vaultErr = ref('')
const unlocking = ref(false)
async function unlock() {
  if (!master.value) return
  unlocking.value = true
  vaultErr.value = ''
  try {
    await s.unlock(master.value)
    master.value = ''
  } catch (e) {
    vaultErr.value = errMsg(e)
  } finally {
    unlocking.value = false
  }
}
const adding = ref(false)
const form = ref({ title: '', username: '', password: '', url: '', notes: '' })
const breach = ref<BreachResult | null>(null)
async function gen() {
  form.value.password = await s.generate().catch((e) => { app.fail(e); return form.value.password })
  breach.value = null
}
async function checkBreach(pw: string) {
  breach.value = await s.checkBreach(pw).catch((e) => { app.fail(e); return null })
}
async function save() {
  if (!form.value.title || !form.value.password) return app.notify('Judul dan password wajib diisi', DOT.warn)
  try {
    await s.addEntry({ ...form.value })
    form.value = { title: '', username: '', password: '', url: '', notes: '' }
    breach.value = null
    adding.value = false
    app.notify('Kredensial disimpan terenkripsi')
  } catch (e) {
    app.fail(e)
  }
}
function copyPw(title: string, pw: string) {
  s.touch()
  app.copy(pw, `Password ${title} disalin`)
}

// ---- shredder (double confirmation) ----
const shredFiles = ref<string[]>([])
const sh = ref<'idle' | 'confirm' | 'run' | 'done'>('idle')
const shredMsg = ref('')
const over = ref(false)
function addShred(paths: string[]) {
  shredFiles.value = [...new Set([...shredFiles.value, ...paths])]
  sh.value = 'idle'
}
async function pickShred() {
  const p = await open({ multiple: true, title: 'Pilih file untuk dihancurkan' })
  if (Array.isArray(p)) addShred(p)
  else if (typeof p === 'string') addShred([p])
}
async function shredGo() {
  sh.value = 'run'
  try {
    const r = await s.shred(shredFiles.value)
    const bad = [...r.rejected_paths, ...r.failed_paths]
    shredMsg.value = `${r.shredded_paths.length} file dihancurkan (3 pass)` + (bad.length ? ` • ${bad.length} ditolak: ${bad[0][1]}` : '')
    if (r.shredded_paths.length) app.log('shield', shredMsg.value)
    sh.value = 'done'
  } catch (e) {
    app.fail(e)
    sh.value = 'idle'
  }
}
let unlistenDrop: (() => void) | undefined
onMounted(async () => {
  unlistenDrop = await getCurrentWebview().onDragDropEvent(({ payload }) => {
    if (s.tab !== 'vault') return
    over.value = payload.type === 'enter' || payload.type === 'over'
    if (payload.type === 'drop') addShred(payload.paths)
  })
})
onBeforeUnmount(() => unlistenDrop?.())

const qdel = ref<string | null>(null)
</script>

<template>
  <div class="flex flex-col gap-5" style="padding:32px 40px 40px">
    <div class="flex items-end justify-between gap-4">
      <div>
        <h1 class="h1">Shield</h1>
        <p class="sub">Antivirus, privasi, dan brankas — semuanya diproses di perangkat ini.</p>
      </div>
      <button class="b" @click="s.exportReport"><FileDown :size="14" :stroke-width="1.8" />Ekspor laporan</button>
    </div>
    <div role="tablist" class="flex gap-1" style="border-bottom:1px solid rgba(255,255,255,.07)">
      <button v-for="t in tabs" :key="t.id" role="tab" :aria-selected="s.tab === t.id" class="flex items-center gap-1.5" style="height:36px;padding:0 12px;margin-bottom:-1px;font-weight:500" :style="{ color: s.tab === t.id ? '#F3F4F6' : '#9CA3AF', borderBottom: `2px solid ${s.tab === t.id ? '#38BDF8' : 'transparent'}` }" @click="s.tab = t.id">
        {{ t.label }}<span v-if="t.badge" class="m" style="font-size:10.5px;padding:0 6px;border-radius:99px;background:rgba(248,113,113,.12);color:#F87171">{{ t.badge }}</span>
      </button>
    </div>

    <!-- POSTUR & SCAN -->
    <div v-if="s.tab === 'postur'" class="flex flex-col gap-4">
      <div class="card flex items-center gap-[18px]" style="padding:16px 18px">
        <svg width="64" height="64" viewBox="0 0 64 64" role="img" :aria-label="`Skor keamanan ${s.score ?? '—'} dari 100`"><circle cx="32" cy="32" r="26" fill="none" stroke="#232934" stroke-width="5" /><circle cx="32" cy="32" r="26" fill="none" stroke="#38BDF8" stroke-width="5" stroke-linecap="round" :stroke-dasharray="dash" transform="rotate(-90 32 32)" /></svg>
        <div class="flex min-w-0 flex-1 flex-col gap-1">
          <span style="color:#9CA3AF;font-size:12px">Skor keamanan</span>
          <span><span class="m" style="font-size:24px;font-weight:500">{{ s.score ?? '—' }}</span><span class="m" style="color:#6B7280">/100</span></span>
          <span v-if="s.scanning" class="flex items-center gap-2.5">
            <span class="bar" style="width:220px"><span :style="{ width: (s.progress?.percent ?? 0) + '%' }" /></span>
            <span class="m truncate" style="font-size:12px;color:#9CA3AF">{{ s.progress ? `${tilde(s.progress.current_path, app.home)} • ${s.progress.files_scanned.toLocaleString('id')} file • ${s.progress.percent}%` : 'Menyiapkan…' }}</span>
          </span>
          <span v-else style="color:#9CA3AF;font-size:12.5px">{{ scanLabel }}</span>
        </div>
        <template v-if="s.scanning"><button class="b" @click="s.cancelScan">Batalkan</button></template>
        <template v-else>
          <button class="b" @click="s.auditPersistence">Audit Persistence</button>
          <button class="b" @click="scanFile">Scan file…</button>
          <button class="b" @click="s.startScan('full')">Full Scan</button>
          <button class="b p" @click="s.startScan('quick')">Quick Scan</button>
        </template>
      </div>

      <div v-if="s.scan?.threats.length" class="card overflow-hidden">
        <div class="flex items-center" style="padding:14px 16px 6px"><h2 class="h2">Ancaman ditemukan</h2><span class="ml-auto" style="color:#9CA3AF;font-size:12px">Karantina mengenkripsi file (ChaCha20-Poly1305) dan bisa dipulihkan</span></div>
        <div v-for="t in s.scan.threats" :key="t.id" class="row">
          <span class="dot" :style="{ background: SEV[t.severity] }" />
          <div class="flex min-w-0 flex-1 flex-col"><span style="font-weight:500">{{ t.title }}</span><span class="m truncate" style="font-size:11.5px;color:#6B7280" :title="t.description">{{ tilde(t.path, app.home) }} • {{ t.rule_name }}</span></div>
          <span class="badge" :style="{ color: SEV[t.severity], borderColor: SEV[t.severity] + '55' }">{{ t.severity }}</span>
          <button class="b g s" @click="app.reveal(t.path)">Finder</button>
          <button class="b g s" @click="s.whitelist(t.path)">Abaikan</button>
          <button class="b s d" @click="s.quarantineFile(t.path, t.rule_name)">Karantina</button>
        </div>
      </div>

      <div class="grid grid-cols-2 gap-4">
        <div class="card">
          <h2 class="h2" style="padding:14px 16px 10px">Perlindungan real-time</h2>
          <div class="row">
            <div class="flex flex-1 flex-col"><span style="font-weight:500">Ransomware Guard</span><span style="color:#9CA3AF;font-size:12px">{{ s.guard?.protected_folders.length ? `Pantau entropi & file canary di ${s.guard.protected_folders.map((p) => tilde(p, app.home)).join(', ')}` : 'Pantau enkripsi massal di ~/Desktop, ~/Documents, ~/Downloads' }}</span></div>
            <button :class="'sw' + (s.guard?.active ? ' on' : '')" role="switch" :aria-checked="!!s.guard?.active" aria-label="Ransomware Guard" @click="s.toggleGuard" />
          </div>
          <div v-for="d in [['webcam', 'Kamera'], ['microphone', 'Mikrofon']]" :key="d[0]" class="row">
            <div class="flex flex-1 flex-col"><span style="font-weight:500">{{ d[1] }}</span><span style="color:#9CA3AF;font-size:12px">{{ media(d[0])?.active ? `Dipakai ${media(d[0])!.processes.join(', ') || 'aplikasi'}` : media(d[0]) ? 'Tidak ada aplikasi yang memakai' : 'Status belum terbaca' }}</span></div>
            <span class="flex items-center gap-[7px]" style="font-size:12px" :style="{ color: media(d[0])?.active ? '#FBBF24' : '#6B7280' }"><span class="dot" :style="{ background: media(d[0])?.active ? '#FBBF24' : '#6B7280' }" />{{ media(d[0])?.active ? 'Aktif' : 'Idle' }}</span>
          </div>
          <p class="m-0" style="padding:10px 16px;border-top:1px solid rgba(255,255,255,.06);color:#6B7280;font-size:12px">Mode: {{ s.guard?.mode === 'system_extension' ? 'System Extension' : 'monitor user-space (tanpa kernel extension)' }} • {{ s.guard?.alerts_count ?? 0 }} peringatan</p>
        </div>
        <div class="card">
          <div class="flex items-center" style="padding:14px 16px 10px"><h2 class="h2">Kebersihan macOS</h2><button class="b g s ml-auto" :disabled="s.auditing" aria-label="Periksa ulang" @click="s.runAudit"><RefreshCw :size="12" :stroke-width="1.8" />{{ s.auditing ? 'Memeriksa…' : 'Periksa ulang' }}</button></div>
          <div v-for="h in s.posture?.checks ?? []" :key="h.id" class="flex items-center gap-3" style="padding:10px 16px;min-height:52px" :style="{ borderTop: line }" :title="h.remediation">
            <span class="dot" :style="{ background: STATUS[h.status][1] }" />
            <div class="flex min-w-0 flex-1 flex-col"><span style="font-weight:500">{{ h.name }}</span><span style="color:#9CA3AF;font-size:12px">{{ h.status === 'secure' ? h.detail : h.remediation || h.detail }}</span></div>
            <button v-if="h.id === 'firewall' && h.status !== 'secure'" class="b s" @click="call('shared_open_system_settings', { pane: 'firewall' }).catch(app.fail)">Aktifkan</button>
            <span class="badge" :style="{ color: STATUS[h.status][1], borderColor: STATUS[h.status][2] }">{{ STATUS[h.status][0] }}</span>
          </div>
          <p v-if="!s.posture" class="m-0" style="padding:14px 16px;color:#9CA3AF;border-top:1px solid rgba(255,255,255,.06)">{{ s.auditing ? 'Memeriksa SIP, FileVault, Gatekeeper, Firewall…' : 'Belum diperiksa.' }}</p>
        </div>
      </div>
    </div>

    <!-- MONITOR -->
    <div v-else-if="s.tab === 'monitor'" class="flex flex-col gap-4">
      <div class="card overflow-hidden">
        <div class="flex items-center" style="padding:14px 16px 6px"><h2 class="h2">Item persistence</h2><span class="ml-auto" style="color:#9CA3AF;font-size:12px">LaunchAgents &amp; LaunchDaemons • {{ s.persistenceAt ? `diaudit ${relTime(s.persistenceAt)}` : 'mengaudit…' }}</span><button class="b g s ml-2" @click="s.auditPersistence">Audit ulang</button></div>
        <table class="t">
          <thead><tr><th scope="col" style="width:30%">Label</th><th scope="col" style="width:40%">Lokasi</th><th scope="col" style="width:16%">Tanda tangan</th><th scope="col" style="width:14%" /></tr></thead>
          <tbody>
            <tr v-for="p in s.persistence ?? []" :key="p.plist_path" :title="p.reason">
              <td class="m truncate" style="font-size:12px">{{ p.label }}</td>
              <td class="m truncate" style="font-size:11.5px;color:#6B7280">{{ tilde(p.plist_path, app.home) }}</td>
              <td><span class="badge" :style="p.suspicious ? 'color:#FBBF24;border-color:rgba(251,191,36,.3)' : p.code_signed ? 'color:#34D399;border-color:rgba(52,211,153,.3)' : ''">{{ p.suspicious ? 'Mencurigakan' : p.code_signed ? 'Ditandatangani' : 'Tidak ditandatangani' }}</span></td>
              <td class="text-right"><button v-if="p.suspicious" class="b s d" @click="s.quarantineFile(p.plist_path, 'Persistence mencurigakan')">Karantina</button><button v-else class="b g s" @click="app.reveal(p.plist_path)">Finder</button></td>
            </tr>
          </tbody>
        </table>
        <p v-if="s.persistence && !s.persistence.length" class="m-0 text-center" style="padding:20px;color:#9CA3AF">Tidak ada item persistence pihak ketiga.</p>
      </div>
      <div class="grid grid-cols-2 gap-4">
        <div class="card">
          <div class="flex items-center" style="padding:14px 16px 10px"><h2 class="h2">Koneksi jaringan aktif</h2><button class="b g s ml-auto" @click="s.loadMonitor">Muat ulang</button></div>
          <div class="overflow-auto" style="max-height:300px">
            <div v-for="(cn, i) in s.conns" :key="i" class="flex items-center gap-2.5" style="padding:8px 16px" :style="{ borderTop: line }" :title="cn.reason ?? ''">
              <span class="dot" :style="{ background: cn.suspicious ? '#F87171' : '#34D399' }" />
              <span class="truncate" style="width:110px;font-weight:500">{{ cn.process_name }}</span>
              <span class="m flex-1 truncate" style="font-size:11.5px;color:#9CA3AF">{{ cn.remote_addr }}</span>
              <span class="m" style="font-size:11px;color:#6B7280">{{ cn.protocol }} {{ cn.state }}</span>
            </div>
            <p v-if="!s.conns.length" class="m-0" style="padding:12px 16px;color:#9CA3AF;border-top:1px solid rgba(255,255,255,.06)">Tidak ada koneksi keluar.</p>
          </div>
        </div>
        <div class="card flex flex-col">
          <h2 class="h2" style="padding:14px 16px 10px">Cek link &amp; pesan penipuan</h2>
          <div class="flex flex-col gap-2.5" style="padding:12px 16px;border-top:1px solid rgba(255,255,255,.06)">
            <textarea v-model="scamInput" rows="3" class="field" style="height:auto;padding:8px 10px;resize:none" placeholder="Tempel URL atau isi SMS/WhatsApp mencurigakan…" aria-label="Teks untuk dicek" />
            <button class="b self-start" :disabled="!scamInput.trim()" @click="checkScam">Periksa</button>
            <div v-if="scam" class="flex flex-col gap-1">
              <span class="flex items-center gap-2" :style="{ color: scam.is_suspicious ? SEV[scam.risk_level] : '#34D399' }"><span class="dot" :style="{ background: scam.is_suspicious ? SEV[scam.risk_level] : '#34D399' }" />{{ scam.is_suspicious ? `Berisiko (${scam.risk_level})` : 'Tidak ada tanda penipuan' }}</span>
              <span v-for="r in scam.reasons" :key="r" style="color:#9CA3AF;font-size:12px">• {{ r }}</span>
            </div>
          </div>
        </div>
      </div>
      <div class="card">
        <h2 class="h2" style="padding:14px 16px 10px">Akses kamera &amp; mikrofon</h2>
        <div v-for="m in s.media" :key="m.device" class="flex items-center gap-3" style="padding:11px 16px" :style="{ borderTop: line }">
          <span class="dot" :style="{ background: m.active ? '#FBBF24' : '#6B7280' }" />
          <span style="width:90px;color:#9CA3AF">{{ m.device === 'webcam' ? 'Kamera' : 'Mikrofon' }}</span>
          <span class="flex-1" style="font-weight:500">{{ m.active ? m.processes.join(', ') || 'Aktif' : 'Tidak dipakai' }}</span>
          <span class="m" style="color:#9CA3AF;font-size:12px;width:140px">dicek {{ relTime(m.checked_at) }}</span>
        </div>
      </div>
      <div v-if="s.alerts.length" class="card">
        <h2 class="h2" style="padding:14px 16px 10px">Peringatan Ransomware Guard</h2>
        <div v-for="a in s.alerts" :key="a.id" class="row"><span class="dot" style="background:#F87171" /><span class="flex-1">{{ a.message }}</span><span class="m truncate" style="font-size:11.5px;color:#6B7280;max-width:40%">{{ tilde(a.path, app.home) }}</span><span class="m" style="font-size:12px;color:#6B7280">{{ relTime(a.timestamp) }}</span></div>
      </div>
    </div>

    <!-- BRANKAS & SHREDDER -->
    <div v-else-if="s.tab === 'vault'" class="grid grid-cols-2 items-start gap-4">
      <div class="card flex flex-col gap-3.5" style="padding:18px">
        <div class="flex items-center gap-3">
          <span class="grid place-items-center" style="width:36px;height:36px;border-radius:9px;background:#1C212B;border:1px solid rgba(255,255,255,.07)" :style="{ color: s.vault?.unlocked ? '#34D399' : '#9CA3AF' }"><component :is="s.vault?.unlocked ? LockOpen : Lock" :size="17" :stroke-width="1.7" /></span>
          <div class="flex flex-1 flex-col"><span style="font-weight:600">Brankas Password</span><span style="color:#9CA3AF;font-size:12px">{{ s.vault?.unlocked ? `Terbuka • ${s.vault.entry_count} kredensial` : s.vault?.initialized ? 'Terkunci' : 'Belum dibuat' }}</span></div>
          <button v-if="s.vault?.unlocked" class="b s" @click="s.lock()">Kunci</button>
        </div>
        <form v-if="!s.vault?.unlocked" class="flex flex-col items-center gap-3 text-center" style="border:1px dashed rgba(255,255,255,.1);border-radius:10px;padding:22px" @submit.prevent="unlock">
          <span style="color:#9CA3AF">{{ s.vault?.initialized ? `${s.vault.entry_count} kredensial terenkripsi ChaCha20-Poly1305, kunci diturunkan dengan Argon2id.` : 'Buat master password. Tidak bisa dipulihkan jika lupa.' }}</span>
          <input v-model="master" type="password" autocomplete="current-password" class="field w-full" :placeholder="s.vault?.initialized ? 'Master password' : 'Master password baru (min. 8 karakter)'" aria-label="Master password" />
          <span v-if="vaultErr" style="color:#F87171;font-size:12px">{{ vaultErr }}</span>
          <button class="b p" :disabled="!master || unlocking">{{ unlocking ? 'Membuka…' : s.vault?.initialized ? 'Buka Brankas' : 'Buat Brankas' }}</button>
        </form>
        <template v-else>
          <div style="border:1px solid rgba(255,255,255,.07);border-radius:10px">
            <div v-for="(v, i) in s.entries" :key="v.id" class="flex items-center gap-2.5" style="padding:9px 12px" :style="{ borderTop: i ? line : '0' }">
              <div class="flex min-w-0 flex-1 flex-col"><span class="truncate" style="font-weight:500">{{ v.title }}</span><span class="m truncate" style="font-size:11.5px;color:#6B7280">{{ v.username || v.url || '—' }}</span></div>
              <span class="m" style="color:#6B7280;letter-spacing:1px">••••••••••</span>
              <button class="b g s i" :aria-label="`Salin password ${v.title}`" @click="copyPw(v.title, v.password)"><Copy :size="13" :stroke-width="1.8" /></button>
              <button class="b g s i" :aria-label="`Cek kebocoran ${v.title}`" @click="checkBreach(v.password)"><KeyRound :size="13" :stroke-width="1.8" /></button>
              <button class="b g s i" :aria-label="`Hapus ${v.title}`" @click="s.deleteEntry(v.id)"><Trash2 :size="13" :stroke-width="1.8" /></button>
            </div>
            <p v-if="!s.entries.length" class="m-0" style="padding:14px 12px;color:#9CA3AF">Belum ada kredensial.</p>
          </div>
          <span v-if="breach" style="font-size:12px" :style="{ color: breach.pwned ? '#F87171' : '#34D399' }">{{ breach.pwned ? `Bocor di ${breach.breach_count.toLocaleString('id')} kebocoran data — ganti password ini.` : 'Tidak ditemukan di database kebocoran.' }} <span style="color:#6B7280">{{ breach.note }}</span></span>
          <form v-if="adding" class="flex flex-col gap-2" @submit.prevent="save" @input="s.touch()">
            <input v-model="form.title" class="field" placeholder="Judul (mis. github.com)" aria-label="Judul" />
            <input v-model="form.username" class="field" placeholder="Username / email" aria-label="Username" autocomplete="off" />
            <div class="flex gap-2"><input v-model="form.password" type="password" class="field m flex-1" placeholder="Password" aria-label="Password" autocomplete="new-password" /><button type="button" class="b s" @click="gen">Buat acak</button><button type="button" class="b s" :disabled="!form.password" @click="checkBreach(form.password)">Cek bocor</button></div>
            <input v-model="form.url" class="field" placeholder="URL (opsional)" aria-label="URL" />
            <div class="flex justify-end gap-2"><button type="button" class="b" @click="adding = false">Batal</button><button class="b p">Simpan</button></div>
          </form>
          <button v-else class="b self-start" @click="adding = true">Tambah kredensial</button>
          <span style="color:#6B7280;font-size:12px">Terkunci otomatis setelah 5 menit tidak aktif. Cek kebocoran memakai k-anonymity: hanya 5 karakter hash yang dikirim.</span>
        </template>
      </div>

      <div class="card flex flex-col gap-3.5" style="padding:18px">
        <div class="flex flex-col"><span style="font-weight:600">File Shredder</span><span style="color:#9CA3AF;font-size:12px">Hapus permanen, tanpa lewat Trash. Folder sistem selalu ditolak.</span></div>
        <button class="flex flex-col items-center gap-1 text-center" style="border-radius:10px;padding:18px;color:#9CA3AF" :style="{ border: `1px dashed ${over ? '#38BDF8' : 'rgba(255,255,255,.14)'}` }" @click="pickShred">
          <Upload :size="20" :stroke-width="1.6" />
          <span>Tarik file ke sini atau <span style="color:#38BDF8">pilih file</span></span>
        </button>
        <div v-for="f in shredFiles" :key="f" class="flex items-center gap-2.5" style="padding:8px 10px;border-radius:8px;background:#12151B">
          <span class="grid" style="color:#9CA3AF"><FileIcon :size="14" :stroke-width="1.7" /></span>
          <span class="m flex-1 truncate" style="font-size:12px">{{ tilde(f, app.home) }}</span>
          <button v-if="sh === 'idle'" class="b g s i" :aria-label="`Keluarkan ${f}`" @click="shredFiles = shredFiles.filter((x) => x !== f)"><X :size="12" :stroke-width="2" /></button>
        </div>
        <button v-if="sh === 'idle'" class="b d justify-center" :disabled="!shredFiles.length" @click="sh = 'confirm'">Hancurkan {{ shredFiles.length }} file…</button>
        <div v-if="sh === 'confirm'" class="flex flex-col gap-2.5" style="border:1px solid rgba(248,113,113,.35);background:rgba(248,113,113,.06);border-radius:10px;padding:14px">
          <span style="font-weight:600;color:#F87171">Konfirmasi kedua — tidak bisa dibatalkan</span>
          <span style="color:#9CA3AF;font-size:12.5px">{{ shredFiles.length }} file ditimpa 3 kali lalu dihapus. Tidak bisa dipulihkan dari Trash maupun Time Machine. Di SSD, FileVault menjaga sisa blok tetap terenkripsi.</span>
          <div class="flex justify-end gap-2"><button class="b" @click="sh = 'idle'">Batal</button><button class="b d" @click="shredGo">Ya, hancurkan permanen</button></div>
        </div>
        <div v-if="sh === 'run'" class="flex items-center gap-2.5"><span class="bar flex-1"><span style="width:100%;background:#F87171;opacity:.6" /></span><span class="m" style="font-size:12px;color:#9CA3AF">Menimpa 3 pass…</span></div>
        <div v-if="sh === 'done'" class="flex items-center gap-2.5" style="color:#34D399"><span class="dot" style="background:#34D399" /><span class="flex-1">{{ shredMsg }}</span><button class="b s" @click="sh = 'idle'; shredFiles = []">Selesai</button></div>
      </div>
    </div>

    <!-- KARANTINA -->
    <div v-else class="card overflow-hidden">
      <table class="t">
        <thead><tr><th scope="col" style="width:32%">File</th><th scope="col" style="width:24%">Ancaman</th><th scope="col" style="width:16%">Dikarantina</th><th scope="col" style="width:28%" /></tr></thead>
        <tbody>
          <tr v-for="q in s.quarantine" :key="q.id">
            <td><div class="flex flex-col"><span class="m truncate" style="font-size:12px">{{ q.original_path.split('/').pop() }}</span><span class="m truncate" style="font-size:11.5px;color:#6B7280">{{ tilde(q.original_path.split('/').slice(0, -1).join('/'), app.home) }} • {{ fmtBytes(q.size_bytes) }}</span></div></td>
            <td><span class="badge" style="color:#F87171;border-color:rgba(248,113,113,.3)">{{ q.threat_name }}</span></td>
            <td style="color:#9CA3AF">{{ relTime(q.quarantined_at) }}</td>
            <td class="text-right"><div class="flex justify-end gap-1.5"><button class="b g s" @click="s.restore(q.id)">Pulihkan</button><button class="b s d" @click="qdel === q.id ? (s.deleteQuarantined(q.id), (qdel = null)) : (qdel = q.id)">{{ qdel === q.id ? 'Yakin hapus?' : 'Hapus' }}</button></div></td>
          </tr>
        </tbody>
      </table>
      <p v-if="!s.quarantine.length" class="m-0 text-center" style="padding:28px;color:#9CA3AF">Karantina kosong.</p>
    </div>
  </div>
</template>
