<script setup lang="ts">
// OjanPDF's App.vue, restyled into OjanSuite's PDF toolbar layout. Components, stores and the
// transport are reused as-is; IPC goes to the namespaced `pdf_*` commands.
import { onActivated, onDeactivated, onMounted, onBeforeUnmount, ref, watch } from 'vue'
import { onKeyStroke, useDropZone } from '@vueuse/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { FolderOpen, PenLine, Signature, Columns2, FileDown, X } from 'lucide-vue-next'
import { isSupported, needsConversion, useBackendTransport } from './composables/useBackendTransport'
import { defaultOfficeOptions, useJobs } from './stores/jobs'
import { useDocuments } from './stores/documents'
import { useOrganizer } from './stores/organizer'
import { useEditor, type Tool } from './stores/editor'
import ConvertPanel from './components/ConvertPanel.vue'
import PdfViewer from './components/PdfViewer.vue'
import PageOrganizer from './components/PageOrganizer.vue'
import SplitPanel from './components/SplitPanel.vue'
import PageEditor from './components/PageEditor.vue'
import EditInspector from './components/EditInspector.vue'
import { useApp, DOT } from '../../stores/app'

const app = useApp()
const transport = useBackendTransport()
const docs = useDocuments()
const org = useOrganizer()
const jobs = useJobs()
const ed = useEditor()

// KeepAlive keeps this view (and open documents) while other modules are shown;
// its shortcuts and drop handling only apply while it is the active view.
const active = ref(true)
onActivated(() => (active.value = true))
onDeactivated(() => (active.value = false))

// Mirror PDF notices/errors into the suite toast.
watch(() => docs.error, (e) => { if (e) { app.notify(e, DOT.bad); docs.error = null } })
watch(() => docs.notice, (n) => { if (n) { app.notify(n); docs.notice = null } })
watch(() => jobs.jobs.filter((j) => j.state === 'done').length, (n, o) => {
  if (n > (o ?? 0)) { const j = jobs.jobs.find((x) => x.state === 'done'); if (j) app.log('pdf', `${j.name} selesai dikonversi`) }
})

watch(() => docs.activeId, (id, old) => {
  if (id && old && !ed.owns(id)) ed.reset()
})

const typing = (e: KeyboardEvent) => e.target instanceof Element && !!e.target.closest('input, textarea, select, [contenteditable]')
onKeyStroke('z', (e) => {
  if (!active.value || docs.view !== 'edit' || !(e.metaKey || e.ctrlKey) || typing(e)) return
  e.preventDefault()
  if (e.shiftKey) ed.redo()
  else ed.undo()
})
onKeyStroke('s', (e) => {
  if (!active.value || docs.view !== 'edit' || !(e.metaKey || e.ctrlKey) || e.shiftKey) return
  e.preventDefault()
  ed.save()
})
const toolKeys: Record<string, Tool> = { v: 'select', h: 'highlight', n: 'note', t: 'text', p: 'ink', r: 'redact' }
onKeyStroke(Object.keys(toolKeys), (e) => {
  if (!active.value || docs.view !== 'edit' || e.metaKey || e.ctrlKey || e.altKey || typing(e)) return
  ed.tool = toolKeys[e.key]
})
onKeyStroke('o', (e) => {
  if (!active.value || !(e.metaKey || e.ctrlKey)) return
  e.preventDefault()
  docs.open()
})

const password = ref('')
const passwordInput = ref<HTMLInputElement | null>(null)
watch(() => docs.locked, (l) => { if (l) { password.value = ''; setTimeout(() => passwordInput.value?.focus()) } })
async function submitPassword() {
  if (!(await docs.unlock(password.value))) app.notify('Kata sandi salah', DOT.bad)
}

async function openDropped(src: File | string) {
  const name = typeof src === 'string' ? src : src.name
  if (needsConversion(name) || (docs.view === 'convert' && !name.toLowerCase().endsWith('.pdf'))) {
    return jobs.toPdf([src], defaultOfficeOptions(), docs.view === 'organize' ? 'organize' : docs.view === 'convert' ? undefined : 'open')
  }
  const doc = await docs.open(src)
  if (doc && docs.view === 'organize') org.add(doc)
}
const dropTarget = ref<HTMLElement | null>(null)
const { isOverDropZone } = useDropZone(dropTarget, {
  onDrop: (files) => files?.filter((f) => isSupported(f.name) || needsConversion(f.name)).forEach(openDropped),
})
const isOverNative = ref(false)
let unlisten: (() => void) | undefined
onMounted(async () => {
  if (transport.mode !== 'local') return
  unlisten = await getCurrentWebview().onDragDropEvent(({ payload }) => {
    if (!active.value) return
    isOverNative.value = payload.type === 'enter' || payload.type === 'over'
    if (payload.type === 'drop') payload.paths.filter((p) => isSupported(p) || needsConversion(p)).forEach(openDropped)
  })
})
onBeforeUnmount(() => unlisten?.())

function organize() {
  if (docs.active && !org.pages.length) org.add(docs.active)
  docs.view = 'organize'
}
function sign() {
  if (!docs.active) return app.notify('Buka PDF dulu', DOT.warn)
  docs.view = 'edit'
  ed.tool = 'signature'
}
function toDocx() {
  if (!docs.active) return app.notify('Buka PDF dulu', DOT.warn)
  jobs.toDocx([docs.active], { layout: true, pages: null, ocr: 'auto', langs: ['ind', 'eng'] })
  app.notify(`Mengonversi ${docs.active.name} ke DOCX… hasil disimpan di samping file`, DOT.info)
}
const running = () => jobs.jobs.some((j) => j.state === 'running' || j.state === 'queued')
const fmtSize = (pt: number) => `${Math.round((pt / 72) * 25.4)} mm`
const sep = 'width:1px;height:18px;background:rgba(255,255,255,.1);margin:0 4px'
</script>

<template>
  <div class="flex h-full flex-col text-sm">
    <div role="toolbar" aria-label="Alat PDF" class="flex flex-none items-center gap-1" style="height:46px;padding:0 12px;border-bottom:1px solid rgba(255,255,255,.07);background:#12151B">
      <button class="b g s" @click="docs.open()"><FolderOpen :size="14" :stroke-width="1.8" />Buka PDF</button>
      <span class="m truncate" style="font-size:12px;color:#9CA3AF;padding:0 8px;max-width:220px" :title="docs.active?.name">{{ docs.active?.name ?? 'Belum ada file' }}</span>
      <span :style="sep" />
      <button :class="'b g s' + (docs.view === 'read' ? ' on' : '')" :aria-pressed="docs.view === 'read'" @click="docs.view = 'read'">Baca</button>
      <button :class="'b g s' + (docs.view === 'edit' && ed.tool !== 'signature' ? ' on' : '')" :aria-pressed="docs.view === 'edit'" :disabled="!docs.active" @click="docs.view = 'edit'"><PenLine :size="14" :stroke-width="1.8" />Edit/Anotasi</button>
      <button :class="'b g s' + (docs.view === 'edit' && ed.tool === 'signature' ? ' on' : '')" :disabled="!docs.active" @click="sign"><Signature :size="14" :stroke-width="1.8" />Tanda tangan</button>
      <button :class="'b g s' + (docs.view === 'organize' ? ' on' : '')" :aria-pressed="docs.view === 'organize'" @click="organize"><Columns2 :size="14" :stroke-width="1.8" />Split/Merge</button>
      <span :style="sep" />
      <button class="b g s" :disabled="!docs.active" @click="toDocx"><FileDown :size="14" :stroke-width="1.8" />Ke DOCX</button>
      <button :class="'b g s' + (docs.view === 'convert' ? ' on' : '')" :aria-pressed="docs.view === 'convert'" @click="docs.view = 'convert'">Konversi<span v-if="running()" class="dot" style="width:6px;height:6px;background:#38BDF8" /></button>
      <span class="m ml-auto" style="color:#6B7280;font-size:12px;padding-right:10px">{{ docs.loading ? 'Memproses…' : docs.active ? `${docs.active.info.page_count} hal.` : '' }}</span>
      <button v-if="docs.view === 'edit' && docs.active" class="b p s" :disabled="!ed.dirty" @click="ed.save()">Simpan</button>
    </div>

    <div class="flex min-h-0 flex-1">
      <aside class="flex-none overflow-y-auto" style="width:200px;border-right:1px solid rgba(255,255,255,.07);background:#0E1116;padding:14px 8px">
        <p class="m-0" style="padding:0 8px 8px;font-size:11.5px;color:#6B7280">Dokumen</p>
        <p v-if="!docs.tabs.length" style="padding:0 8px;color:#6B7280;font-size:12px">Belum ada file terbuka.</p>
        <div v-for="t in docs.tabs" :key="t.id" class="group flex items-center" style="border-radius:8px" :style="{ background: t.id === docs.activeId ? 'rgba(56,189,248,.1)' : 'transparent' }">
          <button class="min-w-0 flex-1 truncate text-left" style="padding:7px 8px" :style="{ color: t.id === docs.activeId ? '#F3F4F6' : '#9CA3AF' }" :title="t.name" @click="docs.activeId = t.id; docs.view === 'edit' || (docs.view = 'read')">{{ t.name }}</button>
          <button class="b g s i opacity-0 group-hover:opacity-100" :aria-label="`Tutup ${t.name}`" @click="docs.close(t.id)"><X :size="12" :stroke-width="2" /></button>
        </div>
      </aside>

      <main ref="dropTarget" class="relative min-w-0 flex-1" style="background:#0B0D10">
        <PageOrganizer v-if="docs.view === 'organize'" />
        <ConvertPanel v-else-if="docs.view === 'convert'" />
        <PageEditor v-else-if="docs.view === 'edit' && docs.active" :doc="docs.active" />
        <PdfViewer v-else-if="docs.active" :key="docs.active.id" :doc="docs.active" />
        <div v-else class="flex h-full flex-col items-center justify-center gap-2" style="color:#9CA3AF">
          <p class="m-0" style="font-size:15px;font-weight:500;color:#F3F4F6">Seret PDF ke sini</p>
          <p class="m-0">atau tekan <span class="kb">⌘O</span> untuk memilih file (PDF, PNG, JPG, Office)</p>
          <button class="b p mt-2" @click="docs.open()">Buka PDF</button>
        </div>
        <div v-if="isOverDropZone || isOverNative" class="pointer-events-none absolute inset-3" style="border-radius:12px;border:2px dashed #38BDF8;background:rgba(56,189,248,.08)" />
      </main>

      <aside class="flex-none overflow-y-auto" style="width:256px;border-left:1px solid rgba(255,255,255,.07);background:#0E1116;padding:16px">
        <template v-if="docs.view === 'convert'">
          <p class="m-0 mb-3" style="font-size:11.5px;color:#6B7280">Konversi</p>
          <p class="m-0" style="font-size:12px;line-height:1.6;color:#9CA3AF">Konversi Office memakai LibreOffice di Mac ini; OCR memakai Apple Vision. Hasil disimpan di samping file aslinya.</p>
        </template>
        <EditInspector v-else-if="docs.view === 'edit' && docs.active" />
        <template v-else-if="docs.view === 'organize'">
          <p class="m-0 mb-3" style="font-size:11.5px;color:#6B7280">Atur halaman</p>
          <dl class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5">
            <dt style="color:#9CA3AF">Halaman</dt><dd class="m">{{ org.pages.length }}</dd>
            <dt style="color:#9CA3AF">Dipilih</dt><dd class="m">{{ org.selected.size }}</dd>
          </dl>
          <p class="mt-4" style="font-size:12px;line-height:1.6;color:#9CA3AF">Seret thumbnail untuk mengurutkan. Seret PDF lain ke sini untuk menggabungkan. ⌘/Shift-klik untuk memilih banyak, Delete untuk menghapus.</p>
        </template>
        <template v-else-if="docs.active">
          <p class="m-0 mb-3" style="font-size:11.5px;color:#6B7280">Info dokumen</p>
          <dl class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5">
            <dt style="color:#9CA3AF">Nama</dt><dd class="truncate" :title="docs.active.name">{{ docs.active.name }}</dd>
            <dt style="color:#9CA3AF">Judul</dt><dd class="truncate">{{ docs.active.info.title ?? '—' }}</dd>
            <dt style="color:#9CA3AF">Halaman</dt><dd class="m">{{ docs.active.info.page_count }}</dd>
            <template v-if="docs.active.info.pages[0]">
              <dt style="color:#9CA3AF">Ukuran</dt>
              <dd class="m">{{ fmtSize(docs.active.info.pages[0].width) }} × {{ fmtSize(docs.active.info.pages[0].height) }}</dd>
            </template>
          </dl>
          <hr class="my-4" style="border-color:rgba(255,255,255,.07)" />
          <SplitPanel :key="docs.active.id" :doc="docs.active" />
        </template>
        <p v-else style="font-size:12px;color:#6B7280">Inspector menampilkan detail dokumen aktif.</p>
      </aside>
    </div>

    <div v-if="docs.locked" class="fixed inset-0 z-50 grid place-items-center" style="background:rgba(5,6,8,.6)" role="dialog" aria-modal="true" aria-labelledby="pw-title">
      <form class="flex flex-col gap-3" style="width:340px;background:#151920;border:1px solid rgba(255,255,255,.12);border-radius:14px;padding:20px" @submit.prevent="submitPassword">
        <h2 id="pw-title" class="m-0" style="font-size:15px;font-weight:600">PDF terkunci</h2>
        <p class="m-0 truncate" style="font-size:12px;color:#9CA3AF" :title="docs.locked.docName">{{ docs.locked.docName }} butuh kata sandi.</p>
        <input ref="passwordInput" v-model="password" type="password" autocomplete="current-password" aria-label="Kata sandi" class="field" />
        <div class="flex justify-end gap-2">
          <button type="button" class="b" @click="docs.locked = null">Batal</button>
          <button class="b p">Buka</button>
        </div>
      </form>
    </div>
  </div>
</template>
