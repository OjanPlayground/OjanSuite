import { ref, computed, watch } from 'vue'
import { defineStore } from 'pinia'
import { homeDir } from '@tauri-apps/api/path'
import { call, errMsg } from '../lib/ipc'
import { clock } from '../lib/format'

export type View = 'home' | 'cleaner' | 'shield' | 'pdf' | 'release' | 'workspace' | 'resources' | 'settings'
export const MODULES: { id: View; label: string }[] = [
  { id: 'home', label: 'Home' },
  { id: 'cleaner', label: 'Cleaner' },
  { id: 'shield', label: 'Shield' },
  { id: 'pdf', label: 'PDF' },
  { id: 'release', label: 'Release' },
  { id: 'workspace', label: 'Workspace' },
  { id: 'resources', label: 'Resources' },
]

export type ActKind = 'cleaner' | 'shield' | 'pdf' | 'release' | 'workspace'
export interface Activity { kind: ActKind; text: string; mod: string; at: string }

export interface Prefs {
  onboarded?: boolean
  editor?: string
  acts?: Activity[]
  cleaner?: { dormancyDays: number; minAppMb: number; minPersonalMb: number; apps: boolean; dev: boolean; personal: boolean; repoRoots: string[] }
}

export interface Toast { msg: string; dot: string; act?: string; fn?: () => void }

export const DOT = { ok: '#34D399', warn: '#FBBF24', bad: '#F87171', info: '#38BDF8', idle: '#6B7280' }

export const useApp = defineStore('app', () => {
  const view = ref<View>('home')
  const palette = ref(false)
  const onboarding = ref<number | null>(null)
  const toast = ref<Toast | null>(null)
  const home = ref<string | null>(null)
  const dataDir = ref('')
  const prefs = ref<Prefs>({})
  const loaded = ref(false)
  let timer: ReturnType<typeof setTimeout> | undefined

  const crumb = computed(() => MODULES.find((m) => m.id === view.value)?.label ?? 'Pengaturan')

  function go(v: View) {
    view.value = v
    palette.value = false
  }

  function notify(msg: string, dot: string = DOT.ok, act?: string, fn?: () => void) {
    clearTimeout(timer)
    toast.value = { msg, dot, act, fn: fn ? () => { fn(); toast.value = null } : undefined }
    timer = setTimeout(() => (toast.value = null), fn ? 6000 : 3600)
  }
  const fail = (e: unknown) => notify(errMsg(e), DOT.bad)

  function log(kind: ActKind, text: string) {
    const mod = { cleaner: 'Cleaner', shield: 'Shield', pdf: 'PDF', release: 'Release', workspace: 'Workspace' }[kind]
    prefs.value.acts = [{ kind, text, mod, at: new Date().toISOString() }, ...(prefs.value.acts ?? [])].slice(0, 8)
  }

  async function load() {
    try {
      const [p, dir] = await call<[Prefs, string]>('shared_get_prefs')
      prefs.value = p ?? {}
      dataDir.value = dir
    } catch (e) {
      fail(e)
    }
    home.value = (await homeDir().catch(() => null))?.replace(/\/$/, '') ?? null
    loaded.value = true
    if (!prefs.value.onboarded) onboarding.value = 0
  }

  // Persist every preference change (debounced).
  let saveTimer: ReturnType<typeof setTimeout> | undefined
  watch(prefs, (p) => {
    if (!loaded.value) return
    clearTimeout(saveTimer)
    saveTimer = setTimeout(() => call('shared_set_prefs', { prefs: p }).catch(fail), 300)
  }, { deep: true })

  const copy = (text: string, msg?: string) =>
    call('shared_copy_text', { text }).then(() => notify(msg ?? `Disalin: ${text}`), fail)
  const reveal = (path: string) => call('shared_reveal_in_finder', { path }).catch(fail)

  return { view, palette, onboarding, toast, home, dataDir, prefs, crumb, go, notify, fail, log, load, copy, reveal, clock }
})
