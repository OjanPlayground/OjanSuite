import { ref, computed } from 'vue'
import { defineStore } from 'pinia'
import { call } from '../lib/ipc'
import { useApp, DOT } from './app'

export interface ToolPaths { go: string; flutter: string; node: string; pod: string }
export interface Settings { root: string | null; toolPaths: ToolPaths; ports: Record<string, number[]>; goChecklist: string[]; flutterChecklist: string[] }
export interface Checkout {
  name: string; path: string; group: string; branch: string; detached: boolean; head: string | null; upstream: string | null
  ahead: number | null; behind: number | null; staged: number; unstaged: number; untracked: number; dirty: boolean
}
export interface Tool { name: string; requested: string | null; detected: string | null; path: string | null; source: string | null; status: 'match' | 'attention' | 'unverified'; note: string | null }
export interface Readiness { tools: Tool[]; ports: { port: number; status: 'used' | 'free' | 'unknown'; process: string | null }[]; issues: string[]; hasGo: boolean; hasFlutter: boolean; hasSonar: boolean }

export const EDITORS: Record<string, string> = { 'VS Code': 'Visual Studio Code', Zed: 'Zed', Cursor: 'Cursor', Xcode: 'Xcode' }

export const useWorkspace = defineStore('workspace', () => {
  const app = useApp()
  const settings = ref<Settings | null>(null)
  const suggested = ref<string | null>(null)
  const checkouts = ref<Checkout[]>([])
  const issues = ref<string[]>([])
  const scanning = ref(false)
  const scannedAt = ref<Date | null>(null)
  const current = ref<string | null>(null)
  const readiness = ref<Record<string, Readiness | 'loading' | string>>({})

  const repo = computed(() => checkouts.value.find((c) => c.path === current.value) ?? checkouts.value[0] ?? null)
  const dirtyCount = computed(() => checkouts.value.filter((c) => c.dirty).length)
  const behindCount = computed(() => checkouts.value.filter((c) => (c.behind ?? 0) > 0).length)

  async function init() {
    try {
      const s = await call<{ settings: Settings; suggestedRoot: string | null; warning: string | null }>('workspace_startup')
      settings.value = s.settings
      suggested.value = s.suggestedRoot
      if (s.warning) app.notify(s.warning, DOT.warn)
      if (s.settings.root) await scan(true)
    } catch (e) {
      app.fail(e)
    }
  }

  async function setRoot(path: string) {
    try {
      settings.value = await call<Settings>('workspace_choose_root_path', { path })
      readiness.value = {}
      await scan()
      return true
    } catch (e) {
      app.fail(e)
      return false
    }
  }

  async function scan(quiet = false) {
    if (scanning.value) return
    scanning.value = true
    try {
      const r = await call<{ checkouts: Checkout[]; issues: string[] }>('workspace_scan_repositories')
      checkouts.value = r.checkouts.sort((a, b) => Number(b.dirty) - Number(a.dirty) || a.name.localeCompare(b.name))
      issues.value = r.issues
      scannedAt.value = new Date()
      if (!checkouts.value.some((c) => c.path === current.value)) current.value = checkouts.value[0]?.path ?? null
      if (!quiet) {
        const msg = `${checkouts.value.length} repo dicek • ${dirtyCount.value} belum commit • ${behindCount.value} tertinggal dari remote`
        app.notify(msg, dirtyCount.value || behindCount.value ? DOT.warn : DOT.ok)
        app.log('workspace', msg)
      }
      if (repo.value) loadReadiness(repo.value.path)
    } catch (e) {
      if (!quiet) app.fail(e)
    } finally {
      scanning.value = false
    }
  }

  async function loadReadiness(path: string, force = false) {
    if (!force && readiness.value[path] && readiness.value[path] !== 'loading') return
    readiness.value[path] = 'loading'
    try {
      readiness.value[path] = await call<Readiness>('workspace_checkout_readiness', { path })
    } catch (e) {
      readiness.value[path] = e instanceof Error ? e.message : String(e)
    }
  }

  function pick(path: string) {
    current.value = path
    loadReadiness(path)
  }

  async function savePorts(path: string, ports: number[]) {
    try {
      settings.value = await call<Settings>('workspace_save_ports', { path, ports })
      await loadReadiness(path, true)
      app.notify('Port disimpan')
    } catch (e) {
      app.fail(e)
    }
  }
  async function savePreferences(toolPaths: ToolPaths, goChecklist: string[], flutterChecklist: string[]) {
    try {
      settings.value = await call<Settings>('workspace_save_preferences', { toolPaths, goChecklist, flutterChecklist })
      readiness.value = {}
      if (repo.value) loadReadiness(repo.value.path)
      return true
    } catch (e) {
      app.fail(e)
      return false
    }
  }
  const openFinder = (path: string) => call('workspace_open_in_finder', { path }).catch(app.fail)
  const openEditor = (path: string) => {
    const label = app.prefs.editor ?? 'VS Code'
    return call('workspace_open_in_editor', { path, editor: EDITORS[label] ?? label })
      .then(() => app.notify(`Membuka ${path.split('/').pop()} di ${label}`, DOT.info), app.fail)
  }

  return { settings, suggested, checkouts, issues, scanning, scannedAt, current, readiness, repo, dirtyCount, behindCount, init, setRoot, scan, loadReadiness, pick, savePorts, savePreferences, openFinder, openEditor }
})
