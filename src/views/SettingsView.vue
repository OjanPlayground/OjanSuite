<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { useApp } from '../stores/app'
import { useShield } from '../stores/shield'
import { useRelease } from '../stores/release'
import { useWorkspace, EDITORS, type ToolPaths } from '../stores/workspace'
import { call } from '../lib/ipc'
import { tilde } from '../lib/format'

const app = useApp()
const shield = useShield()
const rel = useRelease()
const ws = useWorkspace()

const SECS = [['umum', 'Umum'], ['cleaner', 'Cleaner'], ['shield', 'Shield'], ['release', 'Release'], ['workspace', 'Workspace'], ['pintasan', 'Pintasan keyboard'], ['tentang', 'Tentang']] as const
const cur = ref<string>('umum')
const scroller = ref<HTMLElement | null>(null)
function jump(id: string) {
  cur.value = id
  scroller.value?.querySelector(`[data-sec="${id}"]`)?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

const cl = computed(() => (app.prefs.cleaner ??= { dormancyDays: 60, minAppMb: 500, minPersonalMb: 300, apps: true, dev: true, personal: true, repoRoots: [] }))
async function addRepoRoot() {
  const d = await open({ directory: true, title: 'Folder repo tambahan' })
  if (typeof d === 'string' && !cl.value.repoRoots.includes(d)) cl.value.repoRoots.push(d)
}

async function pickTool(kind: 'aapt' | 'bundletool') {
  const f = await open({ title: kind === 'aapt' ? 'Pilih aapt / aapt2' : 'Pilih bundletool (.jar atau executable)' })
  if (typeof f === 'string') rel.run('release_set_tool_path', { kind, path: f }, 'Path tool disimpan')
}
async function pickPlay() {
  const f = await open({ title: 'Pilih JSON service account Google Play', filters: [{ name: 'JSON', extensions: ['json'] }] })
  if (typeof f === 'string') rel.run('release_set_play_credentials', { path: f }, 'Akun Play disimpan ke Keychain')
}
const asc = ref({ keyId: '', issuer: '' })
async function pickAsc() {
  if (!asc.value.keyId || !asc.value.issuer) return app.notify('Isi Key ID dan Issuer ID dulu', '#FBBF24')
  const f = await open({ title: 'Pilih kunci AuthKey_XXXX.p8', filters: [{ name: 'P8', extensions: ['p8'] }] })
  if (typeof f === 'string' && (await rel.run('release_set_asc_credentials', { keyId: asc.value.keyId, issuerId: asc.value.issuer, path: f }, 'API key disimpan ke Keychain'))) asc.value = { keyId: '', issuer: '' }
}

const tp = ref<ToolPaths>({ go: '', flutter: '', node: '', pod: '' })
const goList = ref('')
const flList = ref('')
watch(() => ws.settings, (s) => {
  if (!s) return
  tp.value = { ...s.toolPaths }
  goList.value = s.goChecklist.join('\n')
  flList.value = s.flutterChecklist.join('\n')
}, { immediate: true })
async function saveWs() {
  const split = (t: string) => t.split('\n').map((x) => x.trim()).filter(Boolean)
  if (await ws.savePreferences(tp.value, split(goList.value), split(flList.value))) app.notify('Pengaturan Workspace disimpan')
}
async function pickRoot() {
  const d = await open({ directory: true, defaultPath: ws.settings?.root ?? undefined, title: 'Folder proyek' })
  if (typeof d === 'string') ws.setRoot(d)
}

const KEYS = [['Command palette', '⌘K'], ['Pindah modul', '⌘1 – ⌘6'], ['Pengaturan', '⌘,'], ['Smart Disk Scan', '⇧⌘D'], ['Quick Malware Scan', '⇧⌘S'], ['Kunci Brankas', '⌃⌘L'], ['Buka PDF', '⌘O'], ['Undo / Redo di editor PDF', '⌘Z / ⇧⌘Z']]
const line = '1px solid rgba(255,255,255,.06)'
</script>

<template>
  <div class="flex h-full">
    <nav aria-label="Bagian pengaturan" class="flex flex-none flex-col gap-0.5" style="width:200px;border-right:1px solid rgba(255,255,255,.07);background:#0E1116;padding:24px 10px">
      <button v-for="s in SECS" :key="s[0]" :class="'nv' + (cur === s[0] ? ' on' : '')" @click="jump(s[0])">{{ s[1] }}</button>
    </nav>
    <div ref="scroller" class="flex flex-1 flex-col gap-7 overflow-auto" style="padding:32px 40px 60px">
      <div>
        <h1 class="h1">Pengaturan</h1>
        <p class="sub">Semua preferensi disimpan lokal di <span class="m">{{ tilde(app.dataDir, app.home) || '~/Library/Application Support' }}</span>.</p>
      </div>

      <section data-sec="umum" class="flex flex-col gap-2.5">
        <h2 class="h2">Umum</h2>
        <div class="card">
          <div class="row" style="border-top:0;min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Full Disk Access</span><span style="color:#9CA3AF;font-size:12px">Agar Cleaner & Shield bisa membaca ~/Library. Tanpa ini folder terlindungi dilewati.</span></div><button class="b s" @click="call('shared_open_fda_settings').catch(app.fail)">Buka System Settings</button></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Panduan awal</span><span style="color:#9CA3AF;font-size:12px">Tampilkan lagi onboarding 3 langkah</span></div><button class="b s" @click="app.onboarding = 0">Tampilkan</button></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Riwayat aktivitas</span><span style="color:#9CA3AF;font-size:12px">{{ app.prefs.acts?.length ?? 0 }} entri di Home</span></div><button class="b g s" :disabled="!app.prefs.acts?.length" @click="app.prefs.acts = []">Bersihkan</button></div>
        </div>
      </section>

      <section data-sec="cleaner" class="flex flex-col gap-2.5">
        <h2 class="h2">Cleaner</h2>
        <div class="card">
          <div class="row" style="border-top:0;min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Ambang tidak aktif</span><span style="color:#9CA3AF;font-size:12px">Item tanpa akses selama ini dianggap dorman</span></div>
            <select v-model.number="cl.dormancyDays" class="sel" aria-label="Ambang tidak aktif"><option :value="30">30 hari</option><option :value="60">60 hari</option><option :value="90">90 hari</option><option :value="180">180 hari</option></select></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Ukuran app minimum</span><span style="color:#9CA3AF;font-size:12px">App lebih kecil dari ini tidak ditandai</span></div>
            <select v-model.number="cl.minAppMb" class="sel" aria-label="Ukuran app minimum"><option :value="200">200 MB</option><option :value="500">500 MB</option><option :value="1000">1 GB</option></select></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Ukuran file pribadi minimum</span><span style="color:#9CA3AF;font-size:12px">File besar di Downloads, Movies, Desktop</span></div>
            <select v-model.number="cl.minPersonalMb" class="sel" aria-label="Ukuran file minimum"><option :value="100">100 MB</option><option :value="300">300 MB</option><option :value="1000">1 GB</option></select></div>
          <div v-for="[k, n] in [['apps', 'Pindai aplikasi'], ['dev', 'Pindai cache developer'], ['personal', 'Pindai file pribadi besar']] as const" :key="k" class="row" style="min-height:54px">
            <span class="flex-1" style="font-weight:500">{{ n }}</span><button :class="'sw' + (cl[k] ? ' on' : '')" role="switch" :aria-checked="cl[k]" :aria-label="n" @click="cl[k] = !cl[k]" />
          </div>
          <div v-for="p in cl.repoRoots" :key="p" class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span class="m" style="font-weight:500">{{ tilde(p, app.home) }}</span><span style="color:#9CA3AF;font-size:12px">Dicari repo dorman</span></div><button class="b g s" @click="cl.repoRoots = cl.repoRoots.filter((x) => x !== p)">Hapus</button></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Folder repo tambahan</span><span style="color:#9CA3AF;font-size:12px">Repo Git tanpa commit lama di sini ditandai dorman</span></div><button class="b s" @click="addRepoRoot">Pilih folder…</button></div>
        </div>
        <p class="m-0" style="color:#6B7280;font-size:12px">Folder sistem (/System, /usr, /bin, /sbin, /private/var/vm, /Library/Apple), root $HOME, dan symlink selalu ditolak oleh backend.</p>
      </section>

      <section data-sec="shield" class="flex flex-col gap-2.5">
        <h2 class="h2">Shield</h2>
        <div class="card">
          <div class="row" style="border-top:0;min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Ransomware Guard</span><span style="color:#9CA3AF;font-size:12px">Aktif selama OjanSuite berjalan</span></div><button :class="'sw' + (shield.guard?.active ? ' on' : '')" role="switch" :aria-checked="!!shield.guard?.active" aria-label="Ransomware Guard" @click="shield.toggleGuard" /></div>
          <div v-for="f in shield.guard?.protected_folders ?? []" :key="f" class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span class="m" style="font-weight:500">{{ tilde(f, app.home) }}</span><span style="color:#9CA3AF;font-size:12px">Dilindungi</span></div></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Brankas password</span><span class="m" style="color:#9CA3AF;font-size:12px">{{ shield.vault ? tilde(shield.vault.vault_path, app.home) : '—' }}</span></div><button v-if="shield.vault?.unlocked" class="b s" @click="shield.lock()">Kunci sekarang</button></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Laporan keamanan</span><span style="color:#9CA3AF;font-size:12px">Postur dan hasil scan terakhir sebagai Markdown</span></div><button class="b s" @click="shield.exportReport">Ekspor…</button></div>
        </div>
      </section>

      <section data-sec="release" class="flex flex-col gap-2.5">
        <h2 class="h2">Release</h2>
        <div class="card">
          <div v-for="(k, i) in ['aapt', 'bundletool'] as const" :key="k" class="row" style="min-height:54px" :style="{ borderTop: i ? line : '0' }">
            <div class="flex min-w-0 flex-1 flex-col"><span style="font-weight:500">{{ k }}</span><span class="m truncate" style="color:#9CA3AF;font-size:12px">{{ rel.snap?.tools[k] ? tilde(rel.snap.tools[k]!, app.home) : `Tidak ditemukan — metadata ${k === 'aapt' ? 'APK' : 'AAB'} dibaca dari nama file` }}</span></div>
            <button v-if="rel.snap?.settings[k === 'aapt' ? 'aapt_path' : 'bundletool_path']" class="b g s" @click="rel.run('release_set_tool_path', { kind: k, path: null })">Deteksi otomatis</button>
            <button class="b s" @click="pickTool(k)">Pilih…</button>
          </div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Google Play Console</span><span class="m" style="color:#9CA3AF;font-size:12px">{{ rel.snap?.settings.play_account ?? 'Belum diatur' }}</span></div>
            <button v-if="rel.snap?.settings.play_account" class="b g s" @click="rel.run('release_clear_credentials', { kind: 'play' }, 'Akun Play dihapus dari Keychain')">Hapus</button>
            <button class="b s" @click="pickPlay">Pilih JSON…</button></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">App Store Connect</span><span class="m" style="color:#9CA3AF;font-size:12px">{{ rel.snap?.settings.asc_key_id ? `Key ${rel.snap.settings.asc_key_id}` : 'Belum diatur' }}</span></div>
            <template v-if="rel.snap?.settings.asc_key_id"><button class="b g s" @click="rel.run('release_clear_credentials', { kind: 'asc' }, 'API key dihapus dari Keychain')">Hapus</button></template>
            <template v-else><input v-model="asc.keyId" class="field m" style="width:120px;height:28px" placeholder="Key ID" aria-label="Key ID" /><input v-model="asc.issuer" class="field m" style="width:160px;height:28px" placeholder="Issuer ID" aria-label="Issuer ID" /><button class="b s" @click="pickAsc">Pilih .p8…</button></template>
          </div>
        </div>
        <p class="m-0" style="color:#6B7280;font-size:12px">Kredensial upload disimpan di Keychain macOS, tidak di file.</p>
      </section>

      <section data-sec="workspace" class="flex flex-col gap-2.5">
        <h2 class="h2">Workspace</h2>
        <div class="card">
          <div class="row" style="border-top:0;min-height:54px"><div class="flex flex-1 flex-col"><span class="m" style="font-weight:500">{{ ws.settings?.root ? tilde(ws.settings.root, app.home) : 'Belum dipilih' }}</span><span style="color:#9CA3AF;font-size:12px">{{ ws.checkouts.length }} repo</span></div><button class="b s" @click="pickRoot">Ganti…</button></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Editor default</span><span style="color:#9CA3AF;font-size:12px">Dipakai tombol Buka di Editor</span></div>
            <select :value="app.prefs.editor ?? 'VS Code'" class="sel" aria-label="Editor default" @change="app.prefs.editor = ($event.target as HTMLSelectElement).value"><option v-for="e in Object.keys(EDITORS)" :key="e" :value="e">{{ e }}</option></select></div>
          <div v-for="k in ['go', 'flutter', 'node', 'pod'] as const" :key="k" class="row" style="min-height:54px">
            <span class="flex-1" style="font-weight:500">Path {{ k }}</span>
            <input v-model="tp[k]" class="field m" style="width:280px;height:28px" placeholder="Otomatis dari PATH" :aria-label="`Path ${k}`" />
          </div>
          <div class="row items-start" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Perintah cepat Go</span><span style="color:#9CA3AF;font-size:12px">Satu perintah per baris</span></div><textarea v-model="goList" rows="2" class="field m" style="width:280px;height:auto;padding:6px 8px;font-size:12px" aria-label="Perintah Go" /></div>
          <div class="row items-start" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Perintah cepat Flutter</span><span style="color:#9CA3AF;font-size:12px">Satu perintah per baris</span></div><textarea v-model="flList" rows="2" class="field m" style="width:280px;height:auto;padding:6px 8px;font-size:12px" aria-label="Perintah Flutter" /></div>
          <div class="flex justify-end" style="padding:10px 16px;border-top:1px solid rgba(255,255,255,.06)"><button class="b p s" @click="saveWs">Simpan</button></div>
        </div>
      </section>

      <section data-sec="pintasan" class="flex flex-col gap-2.5">
        <h2 class="h2">Pintasan keyboard</h2>
        <div class="card">
          <div v-for="(k, i) in KEYS" :key="k[0]" class="row" style="min-height:48px" :style="{ borderTop: i ? line : '0' }"><span class="flex-1" style="font-weight:500">{{ k[0] }}</span><span class="kb">{{ k[1] }}</span></div>
        </div>
      </section>

      <section data-sec="tentang" class="flex flex-col gap-2.5">
        <h2 class="h2">Tentang</h2>
        <div class="card">
          <div class="row" style="border-top:0;min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">OjanSuite 0.1.0</span><span style="color:#9CA3AF;font-size:12px">Tauri 2 • Rust • Vue 3 • Cleaner, Shield, PDF, Release, Workspace</span></div></div>
          <div class="row" style="min-height:54px"><div class="flex flex-1 flex-col"><span style="font-weight:500">Data &amp; privasi</span><span style="color:#9CA3AF;font-size:12px">Tanpa telemetri. Jaringan hanya dipakai saat kamu mengunggah build atau cek kebocoran password.</span></div></div>
        </div>
      </section>
    </div>
  </div>
</template>
