import { ref, computed } from 'vue'
import { defineStore } from 'pinia'
import { listen } from '@tauri-apps/api/event'
import { call } from '../lib/ipc'
import { useApp, DOT } from './app'

export interface Field { value: string; source: string }
export interface Meta { app_id: Field | null; app_name: Field | null; version: Field | null; build: Field | null; issue: string | null }
export interface UploadRecord { target: string; at: number; ok: boolean; message: string }
export interface Entry {
  path: string; file_name: string; format: 'apk' | 'aab' | 'ipa'; size: number; modified: number; missing: boolean
  meta: Meta; manual: { version: string | null; build: string | null }; note: string; icon: string | null; uploads: UploadRecord[]
}
export interface Settings {
  roots: string[]; files: string[]; aapt_path: string | null; bundletool_path: string | null; aliases: Record<string, string>
  play_account: string | null; asc_key_id: string | null; asc_issuer_id: string | null; play_packages: Record<string, string>
}
export interface Snapshot {
  entries: Entry[]; settings: Settings; report: { finished_at: number; found: number; reread: number; missing: number; problems: { path: string; message: string }[] } | null
  scanning: boolean; tools: { aapt: string | null; bundletool: string | null }; suggested: string[]; icons: Record<string, string>; uploading: boolean
}

/** Stable key for aliases/packages: package or bundle ID, else the file-name app name. */
export const appKey = (e: Entry) => e.meta.app_id?.value ?? e.meta.app_name?.value ?? e.file_name
export const version = (e: Entry) => e.manual.version ?? e.meta.version?.value ?? '?'
export const build = (e: Entry) => e.manual.build ?? e.meta.build?.value ?? '?'

export const useRelease = defineStore('release', () => {
  const app = useApp()
  const snap = ref<Snapshot | null>(null)
  const progress = ref<{ done: number; total: number; file: string } | null>(null)
  const upload = ref<{ path: string; sent: number; total: number } | null>(null)
  const query = ref('')
  const plat = ref<'all' | 'android' | 'ios'>('all')
  const detail = ref<string | null>(null)

  listen<{ done: number; total: number; file: string }>('release:scan_progress', (e) => (progress.value = e.payload))
  listen('release:scan_done', async () => {
    progress.value = null
    await load()
    const r = snap.value?.report
    if (r) {
      app.notify(`${r.found} build ditemukan${r.problems.length ? ` • ${r.problems.length} masalah` : ''}`, r.problems.length ? DOT.warn : DOT.ok)
      app.log('release', `Katalog dipindai: ${r.found} build`)
    }
  })
  listen<{ path: string; sent: number; total: number }>('release:upload_progress', (e) => (upload.value = e.payload))
  listen<{ path: string; target: string; ok: boolean; message: string }>('release:upload_done', async (e) => {
    upload.value = null
    await load()
    const dest = e.payload.target === 'play' ? 'Google Play' : 'TestFlight'
    app.notify(e.payload.ok ? `Terunggah ke ${dest} • ${e.payload.message}` : `Upload gagal: ${e.payload.message}`, e.payload.ok ? DOT.ok : DOT.bad)
    if (e.payload.ok) app.log('release', `${e.payload.path.split('/').pop()} terunggah ke ${dest}`)
  })

  const entries = computed(() => [...(snap.value?.entries ?? [])].sort((a, b) => b.modified - a.modified))
  const latest = computed(() => entries.value.find((e) => !e.missing) ?? null)
  const shown = computed(() => {
    const q = query.value.trim().toLowerCase()
    return entries.value.filter((e) =>
      (plat.value === 'all' || (plat.value === 'ios' ? e.format === 'ipa' : e.format !== 'ipa')) &&
      (!q || [displayName(e), appKey(e), version(e), build(e), e.file_name, '.' + e.format].join(' ').toLowerCase().includes(q)))
  })

  function displayName(e: Entry) {
    return snap.value?.settings.aliases[appKey(e)] ?? e.meta.app_name?.value ?? e.file_name.replace(/\.(apk|aab|ipa)$/i, '')
  }
  const iconOf = (e: Entry) => (e.icon ? snap.value?.icons[e.icon] ?? null : null)

  async function load() {
    snap.value = await call<Snapshot>('release_get_state').catch((e) => { app.fail(e); return snap.value })
  }
  /** Every mutating command returns a fresh snapshot. */
  async function run(cmd: string, args?: Record<string, unknown>, ok?: string) {
    try {
      snap.value = await call<Snapshot>(cmd, args)
      if (ok) app.notify(ok)
      return true
    } catch (e) {
      app.fail(e)
      return false
    }
  }
  async function scan() {
    if (!snap.value?.settings.roots.length && !snap.value?.settings.files.length) return app.notify('Tambahkan folder build dulu', DOT.warn)
    try {
      await call('release_start_scan')
      progress.value = { done: 0, total: 0, file: '' }
      app.notify('Memindai folder build…', DOT.info)
    } catch (e) {
      app.fail(e)
    }
  }
  const reveal = (path: string) => call('release_reveal', { path }).catch(app.fail)
  const copyPath = (path: string) => call('release_copy_path', { path }).then(() => app.notify(`Path disalin: ${path}`), app.fail)
  async function startUpload(e: Entry, target: 'play' | 'testflight', pkg?: string, status?: string) {
    try {
      await call('release_start_upload', { path: e.path, target, appKey: appKey(e), package: pkg ?? null, status: status ?? null })
      upload.value = { path: e.path, sent: 0, total: e.size }
      app.notify(`Mengunggah ke ${target === 'play' ? 'Google Play (internal)' : 'TestFlight'}…`, DOT.info)
    } catch (err) {
      app.fail(err)
    }
  }

  return { snap, progress, upload, query, plat, detail, entries, latest, shown, displayName, iconOf, load, run, scan, reveal, copyPath, startUpload }
})
