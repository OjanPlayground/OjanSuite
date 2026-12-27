<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref } from 'vue'
import { RefreshCw, Cpu, MemoryStick, HardDrive, Activity, ArrowDown, Clock3 } from 'lucide-vue-next'
import { call, errMsg } from '../lib/ipc'
import { DOT, useApp } from '../stores/app'

type Rule = 'gradle' | 'simulator' | 'colima'
type Point = { at: number; used: number; cpu: number; swap: number }
type Snapshot = Point & {
  total: number; compressed: number; pressure: number; history: Point[]; heartbeat: number
  apps: { name: string; count: number; cpu: number; ram: number }[]
  colima: { installed: boolean; pending: boolean; events: string[]; state?: { tier: number; used_mib: number; total_mib: number; sample: number; paused?: boolean } }
  rules: Record<Rule, boolean>
  events?: { note: string; at: number }[]
}
const app = useApp()
const snap = ref<Snapshot>()
const busy = ref(false)
const error = ref('')
const clock = ref(Date.now()/1000)
const sort = ref<'ram'|'cpu'>('ram')
const more = ref(false)
const gb = (n: number) => (n / 2**30).toFixed(1) + ' GiB'
const mem = (n: number) => n < 2**30 ? Math.round(n/2**20)+' MiB' : gb(n)
const time = (at: number) => new Date(at*1000).toLocaleTimeString('id-ID',{hour12:false})
const stale = (at?: number) => !at || clock.value-at > 160
const pressure = computed(() => ({1:'Normal',2:'Waspada',4:'Kritis'} as Record<number,string>)[snap.value?.pressure ?? 0] ?? 'Tidak diketahui')
const color = computed(() => ({1:DOT.ok,2:DOT.warn,4:DOT.bad} as Record<number,string>)[snap.value?.pressure ?? 0] ?? DOT.idle)
const proc = computed(() => [...(snap.value?.apps ?? [])].sort((a,b)=>b[sort.value]-a[sort.value]))
const vm = computed(()=>snap.value?.colima.state)
const vmText = computed(()=>{
  const c=snap.value?.colima
  if(!c?.installed) return 'Belum terpasang'
  if(c.pending) return 'Restart atau pemulihan tertunda'
  if(vm.value?.paused) return 'Dijeda setelah kegagalan'
  if(!snap.value?.rules.colima) return 'Penskalaan dijeda'
  if(stale(vm.value?.sample)) return 'Belum ada sampel terkini'
  return vm.value?.used_mib + ' MiB terpakai dari ' + vm.value?.tier + ' GiB'
})
const controls: {key:Rule;label:string;detail:string}[]=[
  {key:'colima',label:'Auto-scaling Colima',detail:'2, 4, atau 6 GiB. Perubahan RAM me-restart VM dan memutus koneksi container.'},
  {key:'gradle',label:'Timeout Gradle',detail:'Daemon baru berhenti setelah 15 menit menganggur. Berlaku untuk semua proyek.'},
  {key:'simulator',label:'Hentikan Simulator iOS',detail:'Setelah Mac idle 30 menit, jika IDE dan debugger tidak terdeteksi. Sesi simulator akan ditutup.'},
]
const metrics = computed(()=>{
  const d=snap.value!
  return [
    {label:'CPU',icon:Cpu,value:d.cpu.toFixed(1)+'%',sub:'Seluruh core',color:DOT.info,key:'cpu' as const,max:100},
    {label:'RAM',icon:MemoryStick,value:gb(d.used),sub:'dari '+gb(d.total),color:'#A78BFA',key:'used' as const,max:d.total},
    {label:'Swap',icon:HardDrive,value:gb(d.swap),sub:'Di penyimpanan SSD',color:'#2DD4BF',key:'swap' as const,max:Math.max(2**30,...d.history.map(h=>h.swap))*1.2},
  ]
})
function line(key:keyof Point,max:number){
  const h=snap.value!.history
  return h.map((v,i)=> (i && v.at-h[i-1].at<150?'L':'M')+(196-(h[h.length-1].at-v.at)/3600*192)+','+(39-v[key]/max*35)).join(' ')
}
async function load(refresh=false){
  if(busy.value)return
  busy.value=true
  try {
    let data=await call<Snapshot>('resources_status',{refresh})
    if(!data.at && !refresh)data=await call<Snapshot>('resources_status',{refresh:true})
    snap.value=data
    clock.value=Date.now()/1000
    error.value=''
  }catch(e){error.value=errMsg(e)}
  finally{busy.value=false}
}
async function toggle(key:Rule){
  if(!snap.value||busy.value)return
  busy.value=true
  try{snap.value=await call<Snapshot>('resources_configure',{key,enabled:!snap.value.rules[key]})}
  catch(e){app.fail(e)}
  finally{busy.value=false}
}
let timer: number
onMounted(()=>{load();timer=window.setInterval(()=>{if(!document.hidden)load()},10000)})
onBeforeUnmount(()=>clearInterval(timer))
</script>

<template>
  <div class="resources">
    <header class="flex items-center justify-between">
      <div><h1 class="h1">Resources</h1><p class="sub">{{ snap ? 'Sampel terakhir ' + time(snap.at) + ' · Riwayat 60 menit' : 'Mengambil sampel macOS…' }}</p></div>
      <button class="b" :disabled="busy" @click="load(true)"><RefreshCw :size="14" :class="{'animate-spin':busy}"/> Perbarui</button>
    </header>
    <p v-if="error" role="alert" class="text-bad">{{error}}</p>
    <template v-if="snap">
      <p v-if="stale(snap.heartbeat)" class="text-warn">Monitor menu bar belum mengirim sampel terbaru. Buka OjanMonitor atau tekan Perbarui.</p>
      <div class="grid grid-cols-4 gap-3">
        <section v-for="m in metrics" :key="m.key" class="metric card">
          <div class="caption"><component :is="m.icon" :size="15" :style="{color:m.color}"/>{{m.label}}</div>
          <strong>{{m.value}}</strong><small>{{m.sub}}</small>
          <svg viewBox="0 0 200 42" preserveAspectRatio="none" aria-hidden="true">
            <path d="M0 39H200M0 21H200" stroke="#ffffff0e" stroke-dasharray="3 3"/>
            <path :d="line(m.key,m.max)" fill="none" :stroke="m.color" stroke-width="1.8" stroke-linejoin="round"/>
            <circle cx="196" :cy="39-snap[m.key]/m.max*35" r="3" :fill="m.color"/>
          </svg>
        </section>
        <section class="metric card">
          <div class="caption"><Activity :size="15" :style="{color}"/>Tekanan memori</div>
          <strong :style="{color}">{{pressure}}</strong><small>{{gb(snap.compressed)}} terkompresi</small>
          <div class="scale"><i v-for="(level,i) in [1,2,4]" :key="level" :style="{background:[DOT.ok,DOT.warn,DOT.bad][i],opacity:snap.pressure===level?1:0.2}"/></div>
        </section>
      </div>
      <div class="columns">
        <section class="card overflow-hidden">
          <div class="head"><h2 class="h2">Penggunaan aplikasi</h2><small>CPU 100% = 1 core</small></div>
          <div class="entry labels">
            <span>Aplikasi</span><span>Proses</span>
            <button v-for="key in (['cpu','ram'] as const)" :key="key" @click="sort=key" :class="{'text-accent':sort===key}"><ArrowDown v-if="sort===key" :size="12"/>{{key.toUpperCase()}}</button>
          </div>
          <div v-for="p in proc.slice(0,more?proc.length:9)" :key="p.name" class="entry">
            <span class="truncate" :title="p.name">{{p.name}}</span><span>{{p.count}}</span>
            <span>{{p.cpu.toFixed(1)}}%</span>
            <span class="relative"><i :style="{width:100*p.ram/Math.max(...proc.map(x=>x.ram),1)+'%'}"/>{{mem(p.ram)}}</span>
          </div>
          <div class="head"><button class="text-accent" @click="more=!more">{{more?'Ringkas':'Lihat '+proc.length+' grup proses'}}</button><small>Estimasi per grup</small></div>
        </section>
        <div class="flex flex-col gap-4">
          <section class="card">
            <div class="head"><h2 class="h2">Otomatisasi</h2><small>{{Object.values(snap.rules).some(Boolean)?'Optimasi otomatis':'Pantau saja'}}</small></div>
            <div v-for="r in controls" :key="r.key" class="rule">
              <div class="flex items-center justify-between"><b>{{r.label}}</b>
                <button class="sw" role="switch" :class="{on:snap.rules[r.key]}" :aria-checked="snap.rules[r.key]" :aria-label="r.label" :disabled="busy||(r.key==='colima'&&(!snap.colima.installed||snap.colima.pending||vm?.paused))" @click="toggle(r.key)"/>
              </div>
              <p v-if="r.key==='colima'" class="text-accent mt-1">{{vmText}}</p>
              <small>{{r.detail}}</small>
            </div>
          </section>
          <section class="card">
            <div class="head"><h2 class="h2">Riwayat otomatisasi</h2><Clock3 :size="14" class="text-dim"/></div>
            <div v-for="e in snap.events?.slice(0,3)" :key="e.at+e.note" class="log"><span>{{time(e.at)}}</span>{{e.note}}</div>
            <div v-for="e in snap.colima.events.slice(0,4)" :key="e" class="log"><span :title="e.slice(0,10)">{{e.slice(11,19)}}</span>{{e.slice(20).replace('Resizing','Colima').replace('ready','siap').replace('Restoring previous allocation','Memulihkan RAM Colima')}}</div>
            <p class="rule text-dim" v-if="!snap.events?.length&&!snap.colima.events.length">Belum ada perubahan.</p>
          </section>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.resources{padding:28px 32px 36px;display:flex;flex-direction:column;gap:18px;max-width:1510px;margin:auto}
.metric{padding:15px 16px 0;overflow:hidden}
.caption,.head,.labels button{display:flex;align-items:center;gap:7px}
.caption,small,.labels,.log span{font-size:12px;color:#9ca3af}
.metric strong{display:block;font-size:24px;font-weight:550;letter-spacing:-.6px;margin-top:8px;font-variant-numeric:tabular-nums}
.metric svg[viewBox="0 0 200 42"]{width:100%;height:42px;margin:7px 0}
.scale{display:flex;gap:4px;margin-top:30px}
.scale i{height:6px;flex:1;border-radius:4px}
.columns{display:grid;grid-template-columns:minmax(0,1.38fr) minmax(310px,1fr);gap:16px;align-items:start}
.head{justify-content:space-between;padding:14px 16px}
.entry,.rule,.log{border-top:1px solid #ffffff0e}
.entry{display:grid;grid-template-columns:minmax(0,1fr) 48px 75px 88px;align-items:center;padding:11px 16px;gap:6px;font-variant-numeric:tabular-nums}
.entry>:not(:first-child){text-align:right;justify-content:flex-end}
.entry span:nth-child(2){color:#9ca3af}
.entry i{position:absolute;right:0;bottom:-5px;height:2px;background:#38bdf8;opacity:.72;border-radius:2px}
.labels{background:#12151b;padding-block:8px;font-size:11px}
.rule{padding:12px 16px}
.rule b{font-weight:500}
.rule small{display:block;margin-top:4px;line-height:1.45}
.log{padding:10px 16px;font-size:12px;display:flex;gap:10px}
.log span{font-family:var(--font-mono)}
</style>
