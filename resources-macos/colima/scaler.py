"""Resize only the Homebrew-managed default Colima VM, with graceful restarts."""
import datetime, fcntl, json, os, re, stat, subprocess, sys, tempfile, time
from pathlib import Path

HOME = Path.home()
BASE = Path(__file__).resolve().parent
CFG = HOME / '.colima/default/colima.yaml'
PLIST = HOME / 'Library/LaunchAgents/sh.brew.colima.plist'
DOMAIN = 'gui/' + str(os.getuid())
SERVICE = DOMAIN + '/sh.brew.colima'
DOCKER = ['/opt/homebrew/bin/docker', '--host', 'unix://' + str(CFG.parent/'docker.sock')]
COLIMA = '/opt/homebrew/bin/colima'
STATE = BASE/'state.json'
PENDING = BASE/'pending.json'
TIERS = [2, 4, 6]
os.environ['PATH'] = '/opt/homebrew/bin:/opt/homebrew/sbin:/usr/bin:/bin:/usr/sbin:/sbin'
for k in ['DOCKER_HOST','DOCKER_CONTEXT','COLIMA_PROFILE','COLIMA_HOME','LIMA_HOME']:
    os.environ.pop(k, None)

def log(message):
    file = BASE/'events.log'
    if file.exists() and file.stat().st_size > 256000:
        file.replace(BASE/'previous.log')
    with file.open('a') as out:
        print(datetime.datetime.now().isoformat(timespec='seconds'), message, file=out)
    print(message,flush=True)

def write(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent,mode='w',delete=False) as tmp:
        tmp.write(data)
        if path.exists():
            os.fchmod(tmp.fileno(),stat.S_IMODE(path.stat().st_mode))
    os.replace(tmp.name,path)

def run(*args,timeout=15):
    p=subprocess.run(args,capture_output=True,text=True,timeout=timeout)
    if p.returncode:
        raise RuntimeError(Path(args[0]).name+' '+args[1]+' failed: '+p.stderr.strip()[-250:])
    return p.stdout.strip()

def loaded():
    return subprocess.run(['/bin/launchctl','print',SERVICE],capture_output=True).returncode==0

def memory():
    data=run(COLIMA,'ssh','--','cat','/proc/meminfo')
    m={k:int(v)/1024 for k,v in re.findall(r'^(\w+):\s+(\d+)',data,re.M)}
    total=m['MemTotal']
    used=total-m['MemAvailable']+m['SwapTotal']-m['SwapFree']
    return total,used

def containers():
    lines=run(*DOCKER,'ps','-a','--no-trunc','--format','{{.ID}} {{.State}}').splitlines()
    return dict(line.split() for line in lines)

def size():
    return int(re.search(r'^memory: (\d+)\s*$',CFG.read_text(),re.M)[1])

def plan(tier,total,used,state,now):
    if tier not in TIERS or abs(tier*1024-total)>512:
        return None
    if now-state.get('sample',0)>150:
        state.update(high=0,low=None)
    state['sample']=now
    high=used>=total*.80
    state['high']=state.get('high',0)+1 if high else 0
    # Leave room for the guest kernel and a burst after restart.
    smaller=[x for x in TIERS if x<tier and used <= (x*1024-180)*.60]
    if not smaller:
        state['low']=None
    elif state.get('low') is None:
        state['low']=now
    elapsed=now-state.get('last',0)
    if tier<6 and elapsed>=180 and (state['high']>=2 or used>=total*.92):
        return tier+2
    if smaller and elapsed>=900 and now-state['low']>=900:
        return min(smaller)
    return None

def wait_ready(tier,ids):
    deadline=time.monotonic()+110
    started=set()
    while time.monotonic()<deadline:
        try:
            current=containers()
            if all(current.get(i)=='running' for i in ids):
                total,used=memory()
                if abs(total-tier*1024)<512:
                    log(f'{tier} GiB ready, {used:.0f}/{total:.0f} MiB used, restored {len(ids)} containers')
                    return
            if time.monotonic()>deadline-80:
                for i in ids:
                    if current.get(i)=='exited' and i not in started:
                        run(*DOCKER,'start',i,timeout=30)
                        started.add(i)
        except (RuntimeError,subprocess.TimeoutExpired):
            pass
        time.sleep(3)
    raise RuntimeError('VM or containers not ready within startup window')

def restart(target,ids):
    if loaded():
        run('/bin/launchctl','bootout',SERVICE,timeout=100)
    try:
        # Wait for the foreground service to release the VM before changing RAM.
        deadline=time.monotonic()+100
        while time.monotonic()<deadline:
            if not loaded():
                try:
                    result=subprocess.run([COLIMA,'status'],capture_output=True,timeout=30,text=True)
                    if result.returncode and 'not running' in result.stderr:
                        break
                except subprocess.TimeoutExpired:
                    pass
            time.sleep(2)
        else:
            raise RuntimeError('Shutdown incomplete; refusing forced stop')
        raw=CFG.read_text()
        new,n=re.subn(r'^memory: \d+ *$',f'memory: {target}',raw,flags=re.M)
        if n!=1:
            raise RuntimeError('Unexpected memory setting')
        write(CFG,new)
    finally:
        if not loaded():
            run('/bin/launchctl','bootstrap',DOMAIN,str(PLIST),timeout=45)
    wait_ready(target,ids)

def restore(p):
    write(PENDING,json.dumps(dict(p,restoring=True)))
    log('Restoring previous allocation')
    if size()==p['old'] and loaded():
        wait_ready(p['old'],p['ids'])
    else:
        restart(p['old'],p['ids'])
    PENDING.unlink()
    write(STATE,json.dumps({'last':time.time(),'paused':True}))

def main():
    if PENDING.exists():
        pending=json.loads(PENDING.read_text())
        if pending.get('restoring'):
            return
        restore(pending)
        return
    state=json.loads(STATE.read_text()) if STATE.exists() else {}
    if (state.get('paused') and '--initial' not in sys.argv) or not PLIST.exists() or not loaded():
        return
    tier=size()
    total,used=memory()
    target=plan(tier,total,used,state,time.time())
    if '--initial' in sys.argv:
        if tier!=6 or used>1120 or abs(total-6144)>512:
            raise RuntimeError('Initial sizing no longer appropriate')
        target=2
    if '--status' in sys.argv:
        print(tier,'GiB',round(used),'of',round(total),'MiB used. Next target:',target)
        return
    state.update(tier=tier,used_mib=round(used),total_mib=round(total))
    write(STATE,json.dumps(state))
    if not target or (BASE/'monitor-only').exists():
        return
    current=containers()
    if any(v not in ('running','exited','created') for v in current.values()):
        return
    if run('/opt/homebrew/bin/docker','context','show')!='colima':
        return
    ids=[i for i,v in current.items() if v=='running']
    if not ids:
        return
    # Avoid starting any previously stopped always-restart service.
    inactive=[i for i,v in current.items() if v!='running']
    if inactive and 'always' in run(*DOCKER,'inspect','--format','{{.HostConfig.RestartPolicy.Name}}',*inactive).splitlines():
        return
    if (BASE/'monitor-only').exists():
        return
    p=dict(old=tier,ids=ids)
    write(PENDING,json.dumps(p))
    log(f'Resizing {tier} -> {target} GiB, {used:.0f}/{total:.0f} MiB used')
    try:
        restart(target,ids)
    except Exception:
        restore(p)
        raise
    write(STATE,json.dumps(dict(last=time.time(),tier=target)))
    PENDING.unlink()

if __name__=='__main__':
    os.umask(0o077)
    with (BASE/'lock').open('a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        try:
            main()
        except Exception as e:
            log(str(e))
            sys.exit(1)
