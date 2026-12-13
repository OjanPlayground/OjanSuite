import { ref, computed } from 'vue'
import { defineStore } from 'pinia'
import { listen } from '@tauri-apps/api/event'
import { save } from '@tauri-apps/plugin-dialog'
import { call, errMsg } from '../lib/ipc'
import { useApp, DOT } from './app'

export type Severity = 'low' | 'medium' | 'high' | 'critical'
export type ScanKind = 'quick' | 'full' | 'persistence' | 'custom_path'
export type PostureStatus = 'secure' | 'warning' | 'critical' | 'unknown'
export interface VulnerabilityCheck { id: string; name: string; status: PostureStatus; detail: string; remediation: string; weight: number }
export interface Posture { score: number; checked_at: string; checks: VulnerabilityCheck[]; protection_mode: 'user_space_monitor' | 'system_extension' }
export interface Threat { id: string; title: string; path: string; severity: Severity; source: string; rule_name: string; sha256: string | null; description: string; detected_at: string }
export interface ScanReport { scan_kind: ScanKind; started_at: string; duration_ms: number; files_scanned: number; threats: Threat[]; restricted_paths: { path: string; error: string }[]; cancelled: boolean }
export interface ScanProgress { phase_label: string; current_path: string; files_scanned: number; threats_found: number; percent: number }
export interface RansomwareStatus { active: boolean; mode: string; protected_folders: string[]; canary_files: string[]; alerts_count: number }
export interface RansomwareAlert { id: string; path: string; kind: string; entropy: number | null; message: string; timestamp: string }
export interface MediaAccess { device: string; active: boolean; processes: string[]; checked_at: string }
export interface Connection { pid: number; process_name: string; protocol: string; local_addr: string; remote_addr: string; state: string; suspicious: boolean; reason: string | null }
export interface ScamResult { input: string; risk_level: Severity; is_suspicious: boolean; reasons: string[] }
export interface Persistence { label: string; plist_path: string; program: string | null; run_at_load: boolean; code_signed: boolean; suspicious: boolean; reason: string }
export interface QuarantineRecord { id: string; original_path: string; encrypted_file: string; threat_name: string; sha256: string; size_bytes: number; quarantined_at: string }
export interface ShredResult { shredded_paths: string[]; rejected_paths: [string, string][]; failed_paths: [string, string][] }
export interface VaultEntry { id: string; title: string; username: string; password: string; url: string; notes: string; updated_at: string }
export interface VaultStatus { initialized: boolean; unlocked: boolean; entry_count: number; vault_path: string }
export interface BreachResult { checked_prefix: string; pwned: boolean; breach_count: number; note: string }

const AUTO_LOCK_MS = 5 * 60 * 1000

export const useShield = defineStore('shield', () => {
  const app = useApp()
  const tab = ref<'postur' | 'monitor' | 'vault' | 'quar'>('postur')
  const posture = ref<Posture | null>(null)
  const auditing = ref(false)
  const scan = ref<ScanReport | null>(null)
  const scanKind = ref<ScanKind | null>(null)
  const progress = ref<ScanProgress | null>(null)
  const guard = ref<RansomwareStatus | null>(null)
  const alerts = ref<RansomwareAlert[]>([])
  const media = ref<MediaAccess[]>([])
  const conns = ref<Connection[]>([])
  const persistence = ref<Persistence[] | null>(null)
  const persistenceAt = ref<Date | null>(null)
  const quarantine = ref<QuarantineRecord[]>([])
  const vault = ref<VaultStatus | null>(null)
  const entries = ref<VaultEntry[]>([])
  let lockTimer: ReturnType<typeof setTimeout> | undefined

  listen<ScanProgress>('shield:scan_progress', (e) => (progress.value = e.payload))
  listen<RansomwareAlert>('shield:ransomware_alert', (e) => {
    alerts.value = [e.payload, ...alerts.value].slice(0, 50)
    app.notify(`Ransomware Guard: ${e.payload.message}`, DOT.bad)
    app.log('shield', `Peringatan ransomware: ${e.payload.message}`)
  })

  const scanning = computed(() => scanKind.value !== null)
  const score = computed(() => posture.value?.score ?? null)

  async function refresh() {
    await Promise.all([
      runAudit(),
      call<[RansomwareStatus, RansomwareAlert[]]>('shield_get_ransomware_status').then(([s, a]) => { guard.value = s; alerts.value = a }).catch(() => {}),
      call<MediaAccess[]>('shield_inspect_media_access').then((m) => (media.value = m)).catch(() => {}),
      loadQuarantine(),
      call<VaultStatus>('shield_vault_status').then((v) => (vault.value = v)).catch(() => {}),
    ])
  }

  async function runAudit() {
    auditing.value = true
    try {
      posture.value = await call<Posture>('shield_run_vulnerability_audit')
    } catch (e) {
      app.fail(e)
    } finally {
      auditing.value = false
    }
  }

  async function startScan(kind: ScanKind, customPath?: string) {
    if (scanning.value) return app.notify('Scan lain sedang berjalan', DOT.warn)
    scanKind.value = kind
    progress.value = null
    tab.value = 'postur'
    try {
      const r = await call<ScanReport>('shield_start_malware_scan', { kind, customPath: customPath ?? null })
      scan.value = r
      const n = r.threats.length
      const label = { quick: 'Quick Scan', full: 'Full Scan', persistence: 'Scan persistence', custom_path: 'Scan file' }[kind]
      if (r.cancelled) app.notify(`${label} dibatalkan`, DOT.warn)
      else {
        app.notify(`${label} selesai • ${r.files_scanned.toLocaleString('id')} file • ${n ? `${n} ancaman` : 'tidak ada ancaman'}`, n ? DOT.bad : DOT.ok)
        app.log('shield', `${label} selesai — ${n ? `${n} ancaman ditemukan` : 'tidak ada ancaman'}`)
      }
    } catch (e) {
      app.fail(e)
    } finally {
      scanKind.value = null
      progress.value = null
    }
  }
  const cancelScan = () => call('shield_cancel_malware_scan').catch(app.fail)

  async function auditPersistence() {
    tab.value = 'monitor'
    try {
      const [list] = await call<[Persistence[], unknown[]]>('shield_audit_persistence')
      persistence.value = list
      persistenceAt.value = new Date()
      const bad = list.filter((p) => p.suspicious).length
      app.notify(`Audit selesai • ${list.length} item • ${bad} mencurigakan`, bad ? DOT.warn : DOT.ok)
    } catch (e) {
      app.fail(e)
    }
  }

  async function toggleGuard() {
    const enable = !guard.value?.active
    try {
      guard.value = await call<RansomwareStatus>('shield_toggle_ransomware_guard', { enable })
      app.notify(enable ? 'Ransomware Guard aktif' : 'Ransomware Guard dimatikan', enable ? DOT.ok : DOT.bad)
      app.log('shield', enable ? 'Ransomware Guard diaktifkan' : 'Ransomware Guard dimatikan')
    } catch (e) {
      app.fail(e)
    }
  }

  async function loadMonitor() {
    await Promise.all([
      call<MediaAccess[]>('shield_inspect_media_access').then((m) => (media.value = m)).catch(app.fail),
      call<Connection[]>('shield_list_network_connections').then((c) => (conns.value = c)).catch(app.fail),
    ])
  }

  const analyzeScam = (input: string) => call<ScamResult>('shield_analyze_scam', { input })

  async function loadQuarantine() {
    quarantine.value = await call<QuarantineRecord[]>('shield_list_quarantine').catch(() => quarantine.value)
  }
  async function quarantineFile(path: string, threat: string) {
    try {
      await call('shield_quarantine_file', { path, threatName: threat })
      await loadQuarantine()
      if (scan.value) scan.value.threats = scan.value.threats.filter((t) => t.path !== path)
      if (persistence.value) persistence.value = persistence.value.filter((p) => p.plist_path !== path)
      app.notify(`Dikarantina (terenkripsi): ${path.split('/').pop()}`)
      app.log('shield', `${path.split('/').pop()} dipindah ke Karantina`)
    } catch (e) {
      app.fail(e)
    }
  }
  async function whitelist(path: string) {
    try {
      await call('shield_whitelist_path', { path })
      if (scan.value) scan.value.threats = scan.value.threats.filter((t) => t.path !== path)
      app.notify('Ditandai aman untuk sesi ini')
    } catch (e) {
      app.fail(e)
    }
  }
  async function restore(id: string) {
    try {
      const p = await call<string>('shield_restore_quarantine', { id })
      await loadQuarantine()
      app.notify(`Dipulihkan ke ${p}`, DOT.warn)
    } catch (e) {
      app.fail(e)
    }
  }
  async function deleteQuarantined(id: string) {
    try {
      await call('shield_delete_quarantine', { id })
      await loadQuarantine()
      app.notify('Dihapus permanen dari karantina')
    } catch (e) {
      app.fail(e)
    }
  }

  const shred = (paths: string[]) => call<ShredResult>('shield_shred_files', { paths })

  // ---- vault ----
  function touch() {
    clearTimeout(lockTimer)
    if (vault.value?.unlocked) lockTimer = setTimeout(() => lock(true), AUTO_LOCK_MS)
  }
  async function unlock(master: string) {
    vault.value = await call<VaultStatus>('shield_vault_unlock', { masterPassword: master })
    entries.value = await call<VaultEntry[]>('shield_vault_list')
    touch()
  }
  async function lock(auto = false) {
    clearTimeout(lockTimer)
    try {
      vault.value = await call<VaultStatus>('shield_vault_lock')
      entries.value = []
      if (auto) app.notify('Brankas dikunci otomatis setelah 5 menit', DOT.info)
      else app.notify('Brankas dikunci')
    } catch (e) {
      app.fail(e)
    }
  }
  async function addEntry(e: { title: string; username: string; password: string; url: string; notes: string }) {
    await call('shield_vault_add', e)
    entries.value = await call<VaultEntry[]>('shield_vault_list')
    vault.value = await call<VaultStatus>('shield_vault_status')
    touch()
  }
  async function deleteEntry(id: string) {
    try {
      await call('shield_vault_delete', { id })
      entries.value = await call<VaultEntry[]>('shield_vault_list')
      vault.value = await call<VaultStatus>('shield_vault_status')
      touch()
    } catch (e) {
      app.fail(e)
    }
  }
  const generate = () => call<string>('shield_generate_password', { length: 20, includeSymbols: true })
  const checkBreach = (password: string) => call<BreachResult>('shield_check_password_breach', { password })

  async function exportReport() {
    const target = await save({ defaultPath: 'OjanSuite-Security-Report.md', filters: [{ name: 'Markdown', extensions: ['md'] }] })
    if (!target) return
    await call('shield_export_security_report', { posture: posture.value, scan: scan.value, targetPath: target })
      .then(() => app.notify('Laporan keamanan tersimpan'), app.fail)
  }

  return {
    tab, posture, auditing, scan, scanKind, progress, guard, alerts, media, conns, persistence, persistenceAt, quarantine, vault, entries,
    scanning, score, refresh, runAudit, startScan, cancelScan, auditPersistence, toggleGuard, loadMonitor, analyzeScam,
    loadQuarantine, quarantineFile, whitelist, restore, deleteQuarantined, shred, unlock, lock, addEntry, deleteEntry, generate, checkBreach, touch, exportReport, errMsg,
  }
})
