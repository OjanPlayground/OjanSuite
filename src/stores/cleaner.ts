import { ref, computed } from 'vue'
import { defineStore } from 'pinia'
import { listen } from '@tauri-apps/api/event'
import { save } from '@tauri-apps/plugin-dialog'
import { call } from '../lib/ipc'
import { fmtBytes } from '../lib/format'
import { useApp, DOT } from './app'

export type Category = 'safe_to_delete' | 'uninstall_reinstall' | 'move_to_icloud' | 'move_to_external' | 'safe_maintenance' | 'keep_local'
export type MaintenanceCmd = 'brew_cleanup' | 'go_clean_modcache' | 'docker_system_prune' | 'xcrun_simctl_delete_unavailable' | 'npm_cache_verify'
export interface ScanItem {
  id: string; name: string; path: string; size_bytes: number; last_used: string | null; last_modified: string | null
  module: 'disk' | 'apps' | 'developer' | 'personal'; category: Category; usage_status: string; reason: string
  bundle_id: string | null; maintenance_cmd: MaintenanceCmd | null; is_directory: boolean
}
export interface DiskOverview { mount_point: string; total_bytes: number; used_bytes: number; available_bytes: number; used_percent: number; time_machine_snapshots: string[] }
export interface ScanReport {
  generated_at: string; duration_ms: number; disk: DiskOverview; items: ScanItem[]
  summaries: { category: Category; label_id: string; item_count: number; total_bytes: number }[]
  total_reclaimable_bytes: number; restricted_paths: { path: string; module: string; error: string }[]; cancelled: boolean
}
export interface ScanProgress { module: string; phase_label: string; current_path: string; found_items: number; found_bytes: number; percent: number }
export interface DryRunPreview { valid_paths: string[]; rejected_paths: [string, string][]; total_bytes: number; item_count: number }
export interface CleanupResult { trashed_paths: string[]; failed_paths: [string, string][]; freed_bytes: number }
export interface MaintenanceResult { cmd_id: MaintenanceCmd; command_display: string; exit_code: number | null; success: boolean; output_lines: string[] }

export const CATS: { id: 'all' | Category; label: string }[] = [
  { id: 'all', label: 'Semua' },
  { id: 'safe_to_delete', label: 'Safe to Delete' },
  { id: 'uninstall_reinstall', label: 'Unused Apps' },
  { id: 'safe_maintenance', label: 'Maintenance CLI' },
  { id: 'move_to_icloud', label: 'iCloud' },
  { id: 'move_to_external', label: 'External' },
  { id: 'keep_local', label: 'Keep Local' },
]
export const CAT_LABEL: Record<Category, string> = {
  safe_to_delete: 'Safe to Delete', uninstall_reinstall: 'Unused App', safe_maintenance: 'Maintenance CLI',
  move_to_icloud: 'iCloud', move_to_external: 'External', keep_local: 'Keep Local',
}
/** Only these categories may go to Trash (mirrors ActionCategory::is_selectable_for_trash). */
export const trashable = (c: Category) => c === 'safe_to_delete' || c === 'uninstall_reinstall'

export const useCleaner = defineStore('cleaner', () => {
  const app = useApp()
  const disk = ref<DiskOverview | null>(null)
  const report = ref<ScanReport | null>(null)
  const progress = ref<ScanProgress | null>(null)
  const scanning = ref(false)
  const filter = ref<'all' | Category>('all')
  const selected = ref<Set<string>>(new Set())
  const preview = ref<DryRunPreview | null>(null)
  const busy = ref(false)
  const maint = ref<{ cmd: MaintenanceCmd; lines: string[]; result: MaintenanceResult | null } | null>(null)

  listen<ScanProgress>('cleaner:scan_progress', (e) => (progress.value = e.payload))
  listen<{ cmd_id: MaintenanceCmd; stream: string; line: string }>('cleaner:maintenance_log', (e) => {
    if (maint.value?.cmd === e.payload.cmd_id) maint.value.lines.push(e.payload.line)
  })

  const items = computed(() => report.value?.items ?? [])
  const shown = computed(() => items.value.filter((i) => filter.value === 'all' || i.category === filter.value))
  const reclaimable = computed(() => report.value?.total_reclaimable_bytes ?? 0)
  const selItems = computed(() => items.value.filter((i) => selected.value.has(i.id)))
  const selBytes = computed(() => selItems.value.reduce((a, i) => a + i.size_bytes, 0))

  async function loadDisk() {
    disk.value = await call<DiskOverview>('cleaner_get_disk_overview').catch(() => disk.value)
  }

  function options() {
    const c = app.prefs.cleaner
    return {
      scan_apps: c?.apps ?? true,
      scan_developer: c?.dev ?? true,
      scan_personal: c?.personal ?? true,
      dormancy_days: c?.dormancyDays ?? 60,
      min_app_mb: c?.minAppMb ?? 500,
      min_personal_file_mb: c?.minPersonalMb ?? 300,
      custom_repo_roots: c?.repoRoots ?? [],
    }
  }

  async function scan() {
    if (scanning.value) return
    scanning.value = true
    progress.value = null
    selected.value = new Set()
    app.notify('Smart Disk Scan berjalan…', DOT.info)
    try {
      const r = await call<ScanReport>('cleaner_start_scan', { options: options() })
      report.value = r
      disk.value = r.disk
      if (r.cancelled) app.notify('Scan dibatalkan', DOT.warn)
      else {
        app.notify(`Smart Disk Scan selesai • ${fmtBytes(r.total_reclaimable_bytes)} bisa dibebaskan`)
        app.log('cleaner', `Smart Disk Scan: ${r.items.length} item, ${fmtBytes(r.total_reclaimable_bytes)} bisa dibebaskan`)
      }
    } catch (e) {
      app.fail(e)
    } finally {
      scanning.value = false
      progress.value = null
    }
  }
  const cancel = () => call('cleaner_cancel_scan').catch(app.fail)

  function toggle(id: string) {
    const s = new Set(selected.value)
    s.has(id) ? s.delete(id) : s.add(id)
    selected.value = s
  }
  function setMany(ids: string[], on: boolean) {
    const s = new Set(selected.value)
    ids.forEach((id) => (on ? s.add(id) : s.delete(id)))
    selected.value = s
  }

  /** Dry-run first: the backend re-validates every path against the safety blocklist. */
  async function openPreview() {
    busy.value = true
    try {
      preview.value = await call<DryRunPreview>('cleaner_preview_cleanup', { paths: selItems.value.map((i) => i.path) })
    } catch (e) {
      app.fail(e)
    } finally {
      busy.value = false
    }
  }

  async function trash() {
    if (!preview.value) return
    busy.value = true
    try {
      const r = await call<CleanupResult>('cleaner_execute_trash', { paths: preview.value.valid_paths })
      const gone = new Set(r.trashed_paths)
      if (report.value) report.value.items = report.value.items.filter((i) => !gone.has(i.path))
      if (report.value) report.value.total_reclaimable_bytes = Math.max(0, report.value.total_reclaimable_bytes - r.freed_bytes)
      selected.value = new Set()
      preview.value = null
      await loadDisk()
      const msg = `${fmtBytes(r.freed_bytes)} (${r.trashed_paths.length} item) dipindah ke Trash`
      app.log('cleaner', msg)
      if (r.failed_paths.length) app.notify(`${msg} • ${r.failed_paths.length} gagal: ${r.failed_paths[0][1]}`, DOT.warn)
      else app.notify(`${msg} • bisa dipulihkan dari Trash`)
    } catch (e) {
      app.fail(e)
    } finally {
      busy.value = false
    }
  }

  async function runMaintenance(cmd: MaintenanceCmd) {
    maint.value = { cmd, lines: [], result: null }
    try {
      const r = await call<MaintenanceResult>('cleaner_run_maintenance', { cmdId: cmd })
      if (maint.value?.cmd === cmd) maint.value.result = r
      app.log('cleaner', `${r.command_display} ${r.success ? 'selesai' : 'gagal'}`)
      app.notify(`${r.command_display} ${r.success ? 'selesai' : `gagal (exit ${r.exit_code ?? '?'})`}`, r.success ? DOT.ok : DOT.bad)
      loadDisk()
    } catch (e) {
      app.fail(e)
    }
  }

  async function exportReport() {
    if (!report.value) return
    const target = await save({ defaultPath: 'OjanSuite-Cleaner-Report.md', filters: [{ name: 'Markdown', extensions: ['md'] }] })
    if (!target) return
    await call('cleaner_export_markdown_report', { report: report.value, targetPath: target })
      .then(() => app.notify('Laporan Markdown tersimpan'), app.fail)
  }

  return { disk, report, progress, scanning, filter, selected, preview, busy, maint, items, shown, reclaimable, selItems, selBytes, loadDisk, scan, cancel, toggle, setMany, openPreview, trash, runMaintenance, exportReport }
})
