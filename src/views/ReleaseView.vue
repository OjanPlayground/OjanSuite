<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { Search, Upload, X, Plus, Shield as ShieldIcon } from 'lucide-vue-next'
import { useApp } from '../stores/app'
import { useRelease, appKey, version, build, type Entry } from '../stores/release'
import { useShield } from '../stores/shield'
import { fmtBytes, relTime, tilde } from '../lib/format'

const app = useApp()
const r = useRelease()
const shield = useShield()
const line = '1px solid rgba(255,255,255,.06)'

const PALETTE = [['#0F2A3A', '#38BDF8'], ['#2A2140', '#C4B5FD'], ['#3A2216', '#FDBA74'], ['#13301F', '#6EE7B7'], ['#33202A', '#F9A8D4']]
const tint = (e: Entry) => PALETTE[[...appKey(e)].reduce((a, ch) => a + ch.charCodeAt(0), 0) % PALETTE.length]
const sources = computed(() => [...(r.snap?.settings.roots ?? []), ...(r.snap?.settings.files ?? [])])
const plats = [['all', 'Semua'], ['android', 'Android .apk/.aab'], ['ios', 'iOS .ipa']] as const
const uploadTarget = (e: Entry) => (e.format === 'ipa' ? 'testflight' : e.format === 'aab' ? 'play' : null)
const destLabel = (e: Entry) => (e.format === 'ipa' ? 'TestFlight' : e.format === 'aab' ? 'Google Play' : null)

async function addFolder() {
  const dir = await open({ directory: true, multiple: true, title: 'Tambah folder build' })
  const folders = Array.isArray(dir) ? dir : typeof dir === 'string' ? [dir] : []
  if (folders.length && (await r.run('release_add_sources', { folders, files: [] }))) r.scan()
}
async function addFiles() {
  const f = await open({ multiple: true, title: 'Tambah file build', filters: [{ name: 'Build', extensions: ['apk', 'aab', 'ipa'] }] })
  const files = Array.isArray(f) ? f : typeof f === 'string' ? [f] : []
  if (files.length && (await r.run('release_add_sources', { folders: [], files }))) r.scan()
}

// ---- detail drawer ----
const det = computed(() => r.entries.find((e) => e.path === r.detail) ?? null)
const note = ref('')
const alias = ref('')
const man = ref({ version: '', build: '' })
const pkg = ref('')
const status = ref<'completed' | 'draft'>('completed')
const confirmUp = ref(false)
watch(det, (e) => {
  if (!e) return
  note.value = e.note
  alias.value = r.snap?.settings.aliases[appKey(e)] ?? ''
  man.value = { version: e.manual.version ?? '', build: e.manual.build ?? '' }
  pkg.value = r.snap?.settings.play_packages[appKey(e)] ?? e.meta.app_id?.value ?? ''
  confirmUp.value = false
}, { immediate: true })
const info = computed(() => {
  const e = det.value
  if (!e) return []
  const f = (x: { value: string; source: string } | null) => (x ? `${x.value}  (${x.source})` : '—')
  return [
    [e.format === 'ipa' ? 'Bundle ID' : 'Package', f(e.meta.app_id)], ['Nama app', f(e.meta.app_name)],
    ['Versi', f(e.meta.version)], ['Build', f(e.meta.build)], ['Ukuran', fmtBytes(e.size)],
    ['Diubah', new Date(e.modified * 1000).toLocaleString('id')], ['Path', tilde(e.path, app.home)],
    ...(e.meta.issue ? [['Catatan baca', e.meta.issue]] : []),
  ]
})
const ready = computed(() => {
  const e = det.value
  if (!e) return null
  if (e.format === 'ipa') return r.snap?.settings.asc_key_id ? null : 'Atur API key App Store Connect di Pengaturan → Release.'
  if (e.format === 'aab') return r.snap?.settings.play_account ? null : 'Atur service account Google Play di Pengaturan → Release.'
  return 'APK tidak bisa diunggah langsung; Play Console memakai AAB.'
})
function upload(e: Entry) {
  if (!uploadTarget(e)) return app.notify('APK tidak bisa diunggah langsung; gunakan AAB untuk Play Console.', '#FBBF24')
  r.detail = e.path
  confirmUp.value = true
}
function doUpload() {
  const e = det.value
  const t = e && uploadTarget(e)
  if (!e || !t) return
  r.startUpload(e, t, t === 'play' ? pkg.value : undefined, t === 'play' ? status.value : undefined)
  confirmUp.value = false
}
function scanWithShield(e: Entry) {
  r.detail = null
  app.go('shield')
  shield.startScan('custom_path', e.path)
}
</script>

<template>
  <div class="flex flex-col gap-5" style="padding:32px 40px 40px">
    <div class="flex items-end justify-between gap-4">
      <div>
        <h1 class="h1">Release</h1>
        <p class="sub">Katalog build Android &amp; iOS dari folder lokalmu. Metadata dibaca dari file, tidak ada yang diubah.</p>
      </div>
      <button class="b p" :disabled="!!r.progress" @click="r.scan">{{ r.progress ? `Memindai ${r.progress.done}/${r.progress.total || '…'}` : 'Pindai ulang' }}</button>
    </div>

    <div class="flex flex-wrap items-center gap-2">
      <span style="color:#6B7280;font-size:12px">Sumber:</span>
      <span v-for="p in sources" :key="p" class="m inline-flex items-center gap-1" style="font-size:11.5px;padding:2px 4px 2px 9px;border-radius:99px;background:#12151B;border:1px solid rgba(255,255,255,.08)">
        {{ tilde(p, app.home) }}<button class="b g s i" style="width:20px;height:20px" :aria-label="`Hapus sumber ${p}`" @click="r.run('release_remove_source', { path: p })"><X :size="11" :stroke-width="2" /></button>
      </span>
      <button class="b g s" @click="addFolder"><Plus :size="12" :stroke-width="2" />Folder</button>
      <button class="b g s" @click="addFiles"><Plus :size="12" :stroke-width="2" />File</button>
      <template v-if="!sources.length && r.snap?.suggested.length">
        <button v-for="sg in r.snap.suggested" :key="sg" class="b s" @click="r.run('release_add_sources', { folders: [sg], files: [] }).then((ok) => { if (ok) r.scan() })">Pakai {{ tilde(sg, app.home) }}</button>
      </template>
    </div>

    <div class="flex items-center gap-3">
      <label class="flex max-w-[420px] flex-1 items-center gap-2" style="height:34px;border-radius:8px;background:#12151B;border:1px solid rgba(255,255,255,.09);padding:0 10px;color:#6B7280">
        <Search :size="14" :stroke-width="1.8" />
        <input v-model="r.query" placeholder="Cari nama app, bundle ID, versi…" aria-label="Cari build" class="flex-1 bg-transparent outline-none" style="color:#F3F4F6;font-size:13px" />
      </label>
      <div role="group" aria-label="Platform" class="flex gap-1.5">
        <button v-for="p in plats" :key="p[0]" :class="'pl' + (r.plat === p[0] ? ' on' : '')" :aria-pressed="r.plat === p[0]" @click="r.plat = p[0]">{{ p[1] }}</button>
      </div>
      <span class="m ml-auto" style="color:#6B7280;font-size:12px">{{ r.shown.length }} build</span>
    </div>

    <div class="card">
      <div v-for="(e, i) in r.shown" :key="e.path" class="hv flex items-center gap-3.5" style="padding:14px 16px" :style="{ borderTop: i ? line : '0', opacity: e.missing ? 0.55 : 1 }">
        <img v-if="r.iconOf(e)" :src="r.iconOf(e)!" alt="" class="flex-none" style="width:40px;height:40px;border-radius:10px;border:1px solid rgba(255,255,255,.06)" />
        <span v-else class="grid flex-none place-items-center" style="width:40px;height:40px;border-radius:10px;font-weight:600;font-size:16px;border:1px solid rgba(255,255,255,.06)" :style="{ background: tint(e)[0], color: tint(e)[1] }">{{ r.displayName(e)[0]?.toUpperCase() }}</span>
        <div class="flex min-w-0 flex-1 flex-col gap-[3px]">
          <div class="flex items-center gap-2">
            <button style="font-weight:500;text-decoration:underline;text-decoration-color:rgba(255,255,255,.2);text-underline-offset:3px" @click="r.detail = e.path">{{ r.displayName(e) }}</button>
            <span class="chip">v{{ version(e) }} • {{ build(e) }}</span>
            <span class="m" style="font-size:11px;color:#9CA3AF">.{{ e.format }}</span>
            <span v-if="e.missing" class="badge" style="color:#F87171;border-color:rgba(248,113,113,.3)">File hilang</span>
            <span v-if="e.uploads.some((u) => u.ok)" class="badge" style="color:#34D399;border-color:rgba(52,211,153,.3)">Terunggah</span>
          </div>
          <span class="m truncate" style="font-size:11.5px;color:#6B7280">{{ e.meta.app_id?.value ?? e.file_name }}</span>
          <span v-if="e.note || e.meta.issue" class="truncate" style="font-size:12px;color:#9CA3AF">{{ e.note || e.meta.issue }}</span>
        </div>
        <span class="m text-right" style="width:80px">{{ fmtBytes(e.size) }}</span>
        <span class="text-right" style="width:96px;color:#6B7280;font-size:12px">{{ relTime(e.modified) }}</span>
        <div class="flex gap-0.5">
          <button class="b g s" @click="r.detail = e.path">Detail</button>
          <button class="b g s" :disabled="e.missing" @click="r.reveal(e.path)">Finder</button>
          <button class="b g s" @click="r.copyPath(e.path)">Salin Path</button>
          <button class="b g s" :disabled="e.missing || !uploadTarget(e) || r.snap?.uploading" @click="upload(e)"><Upload :size="13" :stroke-width="1.8" />{{ r.upload?.path === e.path ? `${Math.round((r.upload.sent / (r.upload.total || 1)) * 100)}%` : 'Upload' }}</button>
        </div>
      </div>
      <p v-if="!r.shown.length" class="m-0 text-center" style="padding:28px;color:#9CA3AF">{{ r.entries.length ? 'Tidak ada build yang cocok.' : sources.length ? 'Belum ada .apk, .aab, atau .ipa di folder sumber.' : 'Tambahkan folder tempat build disimpan, misalnya ~/Desktop atau ~/Downloads.' }}</p>
      <p v-if="r.snap?.report?.problems.length" class="m-0" style="padding:10px 16px;border-top:1px solid rgba(255,255,255,.06);color:#FBBF24;font-size:12px" :title="r.snap.report.problems.map((p) => `${p.path}: ${p.message}`).join('\n')">{{ r.snap.report.problems.length }} masalah saat memindai — arahkan kursor untuk detail.</p>
    </div>
  </div>

  <div v-if="det" class="fixed inset-0 z-[35]" style="background:rgba(5,6,8,.5)" @click="r.detail = null">
    <aside role="dialog" aria-modal="true" aria-label="Detail build" class="absolute top-0 right-0 bottom-0 flex flex-col" style="width:460px;background:#12151B;border-left:1px solid rgba(255,255,255,.1);box-shadow:-20px 0 60px rgba(0,0,0,.45)" @click.stop>
      <div class="flex items-center gap-3.5" style="padding:20px 20px 16px;border-bottom:1px solid rgba(255,255,255,.07)">
        <img v-if="r.iconOf(det)" :src="r.iconOf(det)!" alt="" style="width:48px;height:48px;border-radius:12px" />
        <span v-else class="grid flex-none place-items-center" style="width:48px;height:48px;border-radius:12px;font-weight:600;font-size:19px" :style="{ background: tint(det)[0], color: tint(det)[1] }">{{ r.displayName(det)[0]?.toUpperCase() }}</span>
        <div class="flex min-w-0 flex-1 flex-col gap-0.5"><span class="truncate" style="font-weight:600;font-size:15px">{{ r.displayName(det) }}</span><span class="m truncate" style="font-size:12px;color:#6B7280">{{ det.meta.app_id?.value ?? det.file_name }}</span></div>
        <button class="b g i" aria-label="Tutup detail" @click="r.detail = null"><X :size="14" :stroke-width="2" /></button>
      </div>
      <div class="flex flex-1 flex-col gap-5 overflow-auto" style="padding:18px 20px">
        <div class="flex flex-wrap items-center gap-2">
          <span class="chip" style="font-size:11.5px;padding:2px 8px">v{{ version(det) }} • build {{ build(det) }}</span>
          <span class="badge m">.{{ det.format }}</span>
          <span class="badge" :style="det.uploads.some((u) => u.ok) ? 'color:#34D399;border-color:rgba(52,211,153,.3)' : ''">{{ det.uploads.some((u) => u.ok) ? `Terunggah ke ${destLabel(det)}` : uploadTarget(det) ? 'Siap diunggah' : 'Hanya katalog' }}</span>
        </div>
        <section class="flex flex-col gap-2">
          <h3 class="m-0" style="font-size:12px;font-weight:600;color:#9CA3AF">Info</h3>
          <div style="background:#161A22;border:1px solid rgba(255,255,255,.07);border-radius:10px">
            <div v-for="(kv, i) in info" :key="kv[0]" class="flex gap-3" style="padding:8px 12px" :style="{ borderTop: i ? line : '0' }"><span class="flex-none" style="width:110px;color:#9CA3AF">{{ kv[0] }}</span><span class="m sel-text flex-1" style="font-size:12px;overflow-wrap:anywhere">{{ kv[1] }}</span></div>
          </div>
        </section>
        <section class="flex flex-col gap-2">
          <h3 class="m-0" style="font-size:12px;font-weight:600;color:#9CA3AF">Catatan rilis</h3>
          <textarea v-model="note" rows="3" class="field" style="height:auto;padding:8px 10px;resize:vertical" placeholder="Mis. dikirim ke QA, perbaikan printer Bluetooth…" aria-label="Catatan rilis" @blur="note !== det.note && r.run('release_set_note', { path: det.path, note })" />
        </section>
        <section class="flex flex-col gap-2">
          <h3 class="m-0" style="font-size:12px;font-weight:600;color:#9CA3AF">Koreksi manual</h3>
          <div class="flex gap-2">
            <input v-model="alias" class="field flex-1" placeholder="Nama tampilan" aria-label="Nama tampilan" @change="r.run('release_set_alias', { key: appKey(det), alias })" />
            <input v-model="man.version" class="field m" style="width:90px" placeholder="Versi" aria-label="Versi manual" @change="r.run('release_set_manual', { path: det.path, version: man.version, build: man.build })" />
            <input v-model="man.build" class="field m" style="width:70px" placeholder="Build" aria-label="Build manual" @change="r.run('release_set_manual', { path: det.path, version: man.version, build: man.build })" />
          </div>
        </section>
        <section class="flex flex-col gap-2">
          <h3 class="m-0" style="font-size:12px;font-weight:600;color:#9CA3AF">Riwayat distribusi</h3>
          <div v-for="u in [...det.uploads].reverse()" :key="u.at" class="flex items-center gap-2.5" :title="u.message"><span class="dot" :style="{ background: u.ok ? '#34D399' : '#F87171' }" /><span class="flex-1 truncate">{{ u.target === 'play' ? 'Google Play (internal)' : 'TestFlight' }} • {{ u.ok ? u.message : `gagal: ${u.message}` }}</span><span class="m" style="font-size:12px;color:#6B7280">{{ relTime(u.at) }}</span></div>
          <div v-if="!det.uploads.length" class="flex items-center gap-2.5"><span class="dot" style="background:#6B7280" /><span class="flex-1">Belum pernah diunggah</span></div>
        </section>
        <section v-if="confirmUp" class="flex flex-col gap-2.5" style="border:1px solid rgba(56,189,248,.35);background:rgba(56,189,248,.06);border-radius:10px;padding:14px">
          <span style="font-weight:600">Unggah ke {{ destLabel(det) }}?</span>
          <span v-if="ready" style="color:#FBBF24;font-size:12.5px">{{ ready }}</span>
          <template v-else-if="det.format === 'aab'">
            <input v-model="pkg" class="field m" placeholder="Package ID (com.contoh.app)" aria-label="Package ID" />
            <select v-model="status" class="sel self-start" aria-label="Status rilis"><option value="completed">Rilis ke internal testing</option><option value="draft">Simpan sebagai draf</option></select>
          </template>
          <span v-else style="color:#9CA3AF;font-size:12.5px">Diunggah lewat xcrun altool memakai API key yang tersimpan di Keychain.</span>
          <div class="flex justify-end gap-2"><button class="b" @click="confirmUp = false">Batal</button><button class="b p" :disabled="!!ready" @click="doUpload">Unggah sekarang</button></div>
        </section>
      </div>
      <div class="flex gap-2" style="padding:14px 20px;border-top:1px solid rgba(255,255,255,.07)">
        <button class="b" :disabled="det.missing" @click="r.reveal(det.path)">Finder</button>
        <button class="b" @click="r.copyPath(det.path)">Salin Path</button>
        <button class="b" :disabled="det.missing" @click="scanWithShield(det)"><ShieldIcon :size="13" :stroke-width="1.8" />Pindai</button>
        <span class="flex-1" />
        <button v-if="uploadTarget(det)" class="b p" :disabled="det.missing || r.snap?.uploading" @click="confirmUp = true">Upload ke {{ destLabel(det) }}</button>
      </div>
    </aside>
  </div>
</template>
