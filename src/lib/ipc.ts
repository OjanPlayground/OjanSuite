import { invoke } from '@tauri-apps/api/core'

/** Typed IPC call; backend errors arrive as plain strings, rethrown as Error. */
export async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args)
  } catch (e) {
    throw new Error(typeof e === 'string' ? e : e instanceof Error ? e.message : JSON.stringify(e))
  }
}

export const errMsg = (e: unknown) => (e instanceof Error ? e.message : String(e))
