<script setup lang="ts">
import { computed } from 'vue'
import { Zap, Lock, Folder, Play, FileDown, TriangleAlert } from 'lucide-vue-next'
import { useApp } from '../stores/app'
import { useCleaner, CATS, CAT_LABEL, trashable, type Category, type ScanItem } from '../stores/cleaner'
import { fmtBytes, relTime, tilde } from '../lib/format'
import { call } from '../lib/ipc'

const app = useApp()
const c = useCleaner()

const BADGE: Partial<Record<Category, [string, string]>> = {
  safe_to_delete: ['#34D399', 'rgba(52,211,153,.3)'],
  uninstall_reinstall: ['#FBBF24', 'rgba(251,191,36,.3)'],
  keep_local: ['#6B7280', 'rgba(255,255,255,.1)'],
}
const badge = (cat: Category) => BADGE[cat] ?? ['#9CA3AF', 'rgba(255,255,255,.12)']

const disk = computed(() => {
  const d = c.disk
  if (!d) return null
  const total = d.total_bytes || 1
  const rec = Math.min(c.reclaimable, d.used_bytes)
  return {
    usedPct: ((d.used_bytes - rec) / total) * 100, recPct: (rec / total) * 100,
    used: fmtBytes(d.used_bytes), rec: fmtBytes(rec), free: fmtBytes(d.available_bytes), total: fmtBytes(d.total_bytes),
  }
})
const selectable = computed(() => c.shown.filter((i) => trashable(i.category)))
const allSel = computed(() => selectable.value.length > 0 && selectable.value.every((i) => c.selected.has(i.id)))
const count = (id: string) => (id === 'all' ? c.items.length : c.items.filter((i) => i.category === id).length)
const lastUsed = (i: ScanItem) => relTime(i.last_used ?? i.last_modified)
const ws = computed(() => app.prefs.cleaner?.repoRoots ?? [])
</script>

<template>
  <div class="flex flex-col gap-5" style="padding:32px 40px 110px">
    <div class="flex items-end justify-between gap-4">
      <div>
        <h1 class="h1">Cleaner</h1>
        <p class="sub">Audit penyimpanan. Tidak ada yang dihapus permanen — semua lewat preview lalu masuk Trash.</p>
      </div>
      <div class="flex gap-2">
        <button v-if="c.report" class="b" @click="c.exportReport"><FileDown :size="14" :stroke-width="1.8" />Ekspor laporan</button>
        <button v-if="c.scanning" class="b" @click="c.cancel">Batalkan</button>
        <button class="b p" :disabled="c.scanning" @click="c.scan"><Zap :size="14" :stroke-width="1.9" />{{ c.scanning ? 'Memindai…' : 'Smart Scan' }}</button>
      </div>
    </div>

    <div class="card flex flex-col gap-3" style="padding:16px 18px">
      <div class="flex items-baseline gap-2.5">
        <span style="font-weight:500">Macintosh HD</span><span class="m" style="color:#6B7280;font-size:12px">{{ disk?.total ?? '—' }} • {{ c.disk?.mount_point ?? '/' }}</span>
        <span class="ml-auto" style="color:#6B7280;font-size:12px">{{ c.report ? `Dipindai ${relTime(c.report.generated_at)} • ${(c.report.duration_ms / 1000).toFixed(1)} dtk` : 'Belum dipindai' }}</span>
      </div>
      <div role="img" :aria-label="disk ? `Terpakai ${disk.used}, bisa dibebaskan ${disk.rec}, tersisa ${disk.free}` : 'Info disk'" class="flex overflow-hidden" style="height:8px;border-radius:99px;background:#232934">
        <span :style="{ width: (disk?.usedPct ?? 0) + '%', background: '#4B5563' }" />
        <span :style="{ width: (disk?.recPct ?? 0) + '%', background: '#38BDF8' }" />
      </div>
      <div class="flex gap-6" style="font-size:12px;color:#9CA3AF">
        <span class="flex items-center gap-[7px]"><span style="width:8px;height:8px;border-radius:2px;background:#4B5563" />Terpakai <span class="m" style="color:#F3F4F6">{{ disk?.used ?? '—' }}</span></span>
        <span class="flex items-center gap-[7px]"><span style="width:8px;height:8px;border-radius:2px;background:#38BDF8" />Bisa dibebaskan <span class="m" style="color:#F3F4F6">{{ c.report ? disk?.rec : '—' }}</span></span>
        <span class="flex items-center gap-[7px]"><span style="width:8px;height:8px;border-radius:2px;background:#232934;outline:1px solid rgba(255,255,255,.15)" />Tersisa <span class="m" style="color:#F3F4F6">{{ disk?.free ?? '—' }}</span></span>
        <span v-if="c.disk?.time_machine_snapshots.length" class="ml-auto">{{ c.disk.time_machine_snapshots.length }} snapshot Time Machine lokal</span>
      </div>
      <div v-if="c.scanning" class="flex items-center gap-2.5">
        <span class="bar flex-1"><span :style="{ width: (c.progress?.percent ?? 0) + '%' }" /></span>
        <span class="m truncate" style="font-size:12px;color:#9CA3AF;max-width:60%">{{ c.progress ? `${c.progress.phase_label} • ${tilde(c.progress.current_path, app.home)} • ${c.progress.percent}%` : 'Menyiapkan…' }}</span>
      </div>
    </div>

    <div v-if="c.report?.restricted_paths.length" class="flex items-center gap-3" style="padding:10px 14px;border-radius:10px;border:1px solid rgba(251,191,36,.3);background:rgba(251,191,36,.06)">
      <TriangleAlert :size="15" :stroke-width="1.8" style="color:#FBBF24" />
      <span class="flex-1" :title="c.report.restricted_paths.map((r) => r.path).join('\n')">{{ c.report.restricted_paths.length }} folder dilewati karena dibatasi macOS. Beri Full Disk Access agar audit lengkap.</span>
      <button class="b s" @click="call('shared_open_fda_settings').catch(app.fail)">Buka System Settings</button>
    </div>

    <div class="flex flex-wrap gap-2" role="group" aria-label="Filter kategori">
      <button v-for="cat in CATS" :key="cat.id" :class="'pl' + (c.filter === cat.id ? ' on' : '')" :aria-pressed="c.filter === cat.id" @click="c.filter = cat.id">
        {{ cat.label }}<span class="m" style="font-size:11px;opacity:.7">{{ count(cat.id) }}</span>
      </button>
    </div>

    <div class="card overflow-hidden">
      <table class="t">
        <thead><tr>
          <th scope="col" style="width:5%"><input type="checkbox" aria-label="Pilih semua yang terlihat" :checked="allSel" :disabled="!selectable.length" @change="c.setMany(selectable.map((i) => i.id), !allSel)" /></th>
          <th scope="col" style="width:45%">Nama</th>
          <th scope="col" style="width:14%">Kategori</th>
          <th scope="col" style="width:11%;text-align:right">Ukuran</th>
          <th scope="col" style="width:13%">Terakhir dipakai</th>
          <th scope="col" style="width:12%" />
        </tr></thead>
        <tbody>
          <tr v-for="i in c.shown" :key="i.id" :style="{ background: c.selected.has(i.id) ? 'rgba(56,189,248,.05)' : 'transparent' }">
            <td>
              <input v-if="trashable(i.category)" type="checkbox" :aria-label="`Pilih ${i.name}`" :checked="c.selected.has(i.id)" @change="c.toggle(i.id)" />
              <span v-else-if="i.category === 'keep_local'" title="Keep Local — dikunci" aria-label="Dikunci (Keep Local)" class="grid" style="color:#6B7280"><Lock :size="14" :stroke-width="1.8" /></span>
            </td>
            <td :title="i.reason">
              <div class="flex flex-col gap-0.5">
                <span style="font-weight:500">{{ i.name }}</span>
                <span class="m truncate" style="font-size:11.5px;color:#6B7280">{{ tilde(i.path, app.home) }}</span>
              </div>
            </td>
            <td><span class="badge" :style="{ color: badge(i.category)[0], borderColor: badge(i.category)[1] }">{{ CAT_LABEL[i.category] }}</span></td>
            <td class="m text-right">{{ fmtBytes(i.size_bytes) }}</td>
            <td style="color:#9CA3AF">{{ lastUsed(i) }}</td>
            <td class="text-right">
              <button v-if="i.maintenance_cmd" class="b g s" :aria-label="`Jalankan perintah untuk ${i.name}`" @click="c.runMaintenance(i.maintenance_cmd)"><Play :size="12" :stroke-width="1.8" />Jalankan</button>
              <button v-else class="b g s" :aria-label="`Tampilkan ${i.name} di Finder`" @click="app.reveal(i.path)"><Folder :size="13" :stroke-width="1.8" />Finder</button>
            </td>
          </tr>
        </tbody>
      </table>
      <p v-if="!c.report && !c.scanning" class="m-0 text-center" style="padding:28px;color:#9CA3AF">Jalankan Smart Scan untuk mengaudit cache, aplikasi jarang dipakai, sisa build, dan file besar.</p>
      <p v-else-if="c.report && !c.shown.length" class="m-0 text-center" style="padding:28px;color:#9CA3AF">Kategori ini sudah bersih.</p>
      <p v-if="c.report && ws.length" class="m-0" style="padding:10px 16px;border-top:1px solid rgba(255,255,255,.05);color:#6B7280;font-size:12px">Repo dorman juga dicari di: <span class="m">{{ ws.map((p) => tilde(p, app.home)).join(', ') }}</span></p>
    </div>
  </div>

  <div v-if="c.selected.size" class="fixed flex items-center gap-3 whitespace-nowrap" style="left:calc(50% + 110px);bottom:22px;transform:translateX(-50%);padding:8px 8px 8px 16px;background:#1A1F28;border:1px solid rgba(255,255,255,.12);border-radius:12px;box-shadow:0 16px 40px rgba(0,0,0,.55);z-index:20">
    <span><span class="m">{{ c.selected.size }}</span> item <span class="m" style="color:#9CA3AF">({{ fmtBytes(c.selBytes) }})</span></span>
    <button class="b g s" @click="c.selected = new Set()">Batal</button>
    <button class="b p" :disabled="c.busy" @click="c.openPreview">Preview &amp; Pindah ke Trash</button>
  </div>

  <div v-if="c.preview" class="fixed inset-0 z-30 grid place-items-center" style="background:rgba(5,6,8,.6)" @click="c.preview = null">
    <div role="dialog" aria-modal="true" aria-label="Preview pindah ke Trash" class="flex flex-col gap-3.5" style="width:540px;background:#151920;border:1px solid rgba(255,255,255,.12);border-radius:14px;box-shadow:0 30px 80px rgba(0,0,0,.6);padding:22px" @click.stop>
      <h2 class="m-0" style="font-size:16px;font-weight:600">Pindahkan {{ c.preview.item_count }} item ke Trash?</h2>
      <p class="m-0" style="color:#9CA3AF">Bisa dipulihkan dari Trash. Tidak ada yang dihapus permanen. Setiap path sudah divalidasi ulang terhadap daftar folder sistem yang dilindungi.</p>
      <div class="overflow-auto" style="border:1px solid rgba(255,255,255,.07);border-radius:10px;max-height:240px">
        <div v-for="(p, k) in c.preview.valid_paths" :key="p" class="flex items-center gap-3" style="padding:9px 12px" :style="{ borderTop: k ? '1px solid rgba(255,255,255,.06)' : '0' }">
          <span class="m flex-1 truncate" style="font-size:12px">{{ tilde(p, app.home) }}</span>
          <span class="m">{{ fmtBytes(c.items.find((i) => i.path === p)?.size_bytes ?? 0) }}</span>
        </div>
        <div v-for="[p, why] in c.preview.rejected_paths" :key="p" class="flex items-center gap-3" style="padding:9px 12px;border-top:1px solid rgba(255,255,255,.06)">
          <span class="dot" style="background:#F87171" />
          <span class="m flex-1 truncate" style="font-size:12px;color:#9CA3AF">{{ tilde(p, app.home) }}</span>
          <span style="font-size:12px;color:#F87171">Ditolak: {{ why }}</span>
        </div>
      </div>
      <div class="flex items-center gap-2">
        <span class="flex-1" style="color:#9CA3AF">Total <span class="m" style="color:#F3F4F6">{{ fmtBytes(c.preview.total_bytes) }}</span></span>
        <button class="b" @click="c.preview = null">Batal</button>
        <button class="b p" :disabled="c.busy || !c.preview.valid_paths.length" @click="c.trash">Pindah ke Trash</button>
      </div>
    </div>
  </div>

  <div v-if="c.maint" class="fixed inset-0 z-30 grid place-items-center" style="background:rgba(5,6,8,.6)" @click="c.maint.result && (c.maint = null)">
    <div role="dialog" aria-modal="true" aria-label="Perintah maintenance" class="flex flex-col gap-3" style="width:600px;background:#151920;border:1px solid rgba(255,255,255,.12);border-radius:14px;padding:22px" @click.stop>
      <h2 class="m-0" style="font-size:16px;font-weight:600">Perintah maintenance</h2>
      <code class="m" style="font-size:12px;color:#9CA3AF">$ {{ c.maint.result?.command_display ?? c.maint.cmd }}</code>
      <pre class="m sel-text m-0 overflow-auto" style="font-size:11.5px;max-height:260px;background:#0F1217;border:1px solid rgba(255,255,255,.06);border-radius:8px;padding:10px 12px;color:#C3C8D0;white-space:pre-wrap">{{ c.maint.lines.join('\n') || 'Menjalankan…' }}</pre>
      <div class="flex items-center gap-2">
        <span class="flex-1" :style="{ color: c.maint.result ? (c.maint.result.success ? '#34D399' : '#F87171') : '#9CA3AF' }">{{ c.maint.result ? (c.maint.result.success ? 'Selesai' : `Gagal (exit ${c.maint.result.exit_code ?? '?'})`) : 'Berjalan…' }}</span>
        <button class="b" :disabled="!c.maint.result" @click="c.maint = null">Tutup</button>
      </div>
    </div>
  </div>
</template>
