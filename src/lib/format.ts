/** Bytes in decimal GB/MB like Finder. */
export function fmtBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  const u = ['B', 'KB', 'MB', 'GB', 'TB']
  let i = Math.min(u.length - 1, Math.floor(Math.log10(bytes) / 3))
  const v = bytes / 1000 ** i
  if (i === 0) return `${bytes} B`
  return `${v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2)} ${u[i]}`
}

const RTF = new Intl.RelativeTimeFormat('id', { numeric: 'auto' })

/** "2 jam lalu", "kemarin" from a Date, ISO string or unix seconds. */
export function relTime(input: Date | string | number | null | undefined): string {
  if (input == null || input === '') return '—'
  const d = typeof input === 'number' ? new Date(input * 1000) : new Date(input)
  const s = (d.getTime() - Date.now()) / 1000
  if (!Number.isFinite(s)) return '—'
  const a = Math.abs(s)
  if (a < 45) return 'baru saja'
  if (a < 3600) return RTF.format(Math.round(s / 60), 'minute')
  if (a < 86400) return RTF.format(Math.round(s / 3600), 'hour')
  if (a < 86400 * 30) return RTF.format(Math.round(s / 86400), 'day')
  if (a < 86400 * 365) return RTF.format(Math.round(s / (86400 * 30)), 'month')
  return RTF.format(Math.round(s / (86400 * 365)), 'year')
}

export const clock = (d = new Date()) =>
  `Hari ini ${String(d.getHours()).padStart(2, '0')}.${String(d.getMinutes()).padStart(2, '0')}`

/** Replaces $HOME with ~ for display. */
export function tilde(path: string, home: string | null): string {
  return home && path.startsWith(home) ? '~' + path.slice(home.length) : path
}
