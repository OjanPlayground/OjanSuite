//! A short sample of Mach counters. Never read process arguments or persist paths.
use super::{home, now};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    ffi::CStr,
    io,
    mem::{size_of, zeroed},
    time::Duration,
};

fn sys<T: Default>(name: &CStr) -> io::Result<T> {
    let mut v = T::default();
    let mut n = size_of::<T>();
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut v as *mut T).cast(),
            &mut n,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || n != size_of::<T>() {
        return Err(io::Error::last_os_error());
    }
    Ok(v)
}

#[derive(Default)]
#[repr(C)]
struct Swap {
    total: u64,
    available: u64,
    used: u64,
    page: u32,
    encrypted: i32,
}

// Use the system Mach ABI directly. Both task CPU times and the elapsed
// counter use the same tick units on Apple Silicon.
extern "C" {
    fn mach_host_self() -> u32;
    fn mach_absolute_time() -> u64;
}
fn ticks(host: u32) -> io::Result<[u32; 4]> {
    let mut data = [0u32; 4];
    let mut count = 4;
    if unsafe {
        libc::host_statistics(
            host,
            libc::HOST_CPU_LOAD_INFO,
            data.as_mut_ptr().cast(),
            &mut count,
        )
    } != 0
    {
        return Err(io::Error::other("CPU tidak tersedia"));
    }
    Ok(data)
}

fn process_stats() -> HashMap<i32, libc::rusage_info_v2> {
    let mut pids = vec![0i32; 8192];
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) };
    pids.into_iter()
        .take(n.max(0) as usize)
        .filter(|&pid| pid > 0)
        .filter_map(|pid| unsafe {
            let mut info: libc::rusage_info_v2 = zeroed();
            (libc::proc_pid_rusage(
                pid,
                libc::RUSAGE_INFO_V2,
                (&mut info as *mut libc::rusage_info_v2).cast(),
            ) == 0)
                .then_some((pid, info))
        })
        .collect()
}

fn label(path: &str, pid: i32) -> String {
    if path.contains("Virtualization.VirtualMachine") {
        return "Virtual Machine".into();
    }
    if path.contains("/sonarsource.sonarlint-") {
        return "SonarLint".into();
    }
    if path.ends_with("/claude") {
        return "Claude Code".into();
    }
    if path.contains("/CoreSimulator/")
        || path.contains("/SimMetalHost")
        || path.contains("/SimRenderServer")
    {
        return "iOS Simulator".into();
    }
    let exe = path.rsplit('/').next().unwrap_or("");
    if exe == "java"
        && std::fs::read_dir(home().join(".gradle/daemon"))
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().join(format!("daemon-{pid}.out.log")).is_file())
    {
        return "Gradle".into();
    }
    path.split('/')
        .find_map(|s| s.strip_suffix(".app"))
        .unwrap_or(exe)
        .to_string()
}

pub fn sample() -> io::Result<Value> {
    let total = sys::<u64>(c"hw.memsize")?;
    let pressure = sys::<i32>(c"kern.memorystatus_vm_pressure_level").unwrap_or(0);
    let swap = sys::<Swap>(c"vm.swapusage")?;
    static HOST: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let host = *HOST.get_or_init(|| unsafe { mach_host_self() });
    let a = ticks(host)?;
    let t = unsafe { mach_absolute_time() };
    let first = process_stats();
    std::thread::sleep(Duration::from_millis(750));
    let b = ticks(host)?;
    let second = process_stats();
    let elapsed = unsafe { mach_absolute_time() }.saturating_sub(t).max(1) as f64;
    let delta: Vec<_> = b.iter().zip(a).map(|(x, y)| x.wrapping_sub(y)).collect();
    let cpu = 100.0 * (1.0 - delta[2] as f64 / delta.iter().sum::<u32>().max(1) as f64);
    let mut vm: libc::vm_statistics64 = unsafe { zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    if unsafe {
        libc::host_statistics64(
            host,
            libc::HOST_VM_INFO64,
            (&mut vm as *mut libc::vm_statistics64).cast(),
            &mut count,
        )
    } != 0
    {
        return Err(io::Error::other("RAM tidak tersedia"));
    }
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
    let compressed = vm.compressor_page_count as u64 * page;
    let used = compressed
        + (vm.internal_page_count.saturating_sub(vm.purgeable_count) as u64 + vm.wire_count as u64)
            * page;
    let mut apps = BTreeMap::<String, (u64, f64, u32)>::new();
    for (pid, info) in second {
        let mut buf = [0u8; 4096];
        let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        if n <= 0 {
            continue;
        }
        let path = String::from_utf8_lossy(&buf[..n as usize]);
        let name = label(&path, pid);
        if name.is_empty() {
            continue;
        }
        let group = apps.entry(name).or_default();
        group.0 += info.ri_phys_footprint;
        group.2 += 1;
        if let Some(prev) = first
            .get(&pid)
            .filter(|x| x.ri_proc_start_abstime == info.ri_proc_start_abstime)
        {
            group.1 += 100.0
                * ((info.ri_user_time + info.ri_system_time)
                    .saturating_sub(prev.ri_user_time + prev.ri_system_time))
                    as f64
                / elapsed;
        }
    }
    let mut apps: Vec<_> = apps.into_iter().collect();
    apps.sort_by_key(|(_, s)| std::cmp::Reverse(s.0));
    let rows: Vec<_> = apps
        .iter()
        .enumerate()
        .filter(|(i, (name, (_, c, _)))| {
            *i < 20
                || *c >= 1.0
                || [
                    "Gradle",
                    "iOS Simulator",
                    "OjanMonitor",
                    "Claude Code",
                    "Google Chrome",
                    "Claude",
                ]
                .contains(&name.as_str())
        })
        .map(|(_, (name, (mem, c, n)))| json!({"name":name,"ram":mem,"cpu":c,"count":n}))
        .collect();
    Ok(
        json!({"at":now(),"cpu":cpu,"total":total,"used":used.min(total),"compressed":compressed,"swap":swap.used,"pressure":pressure,"apps":rows}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouping() {
        assert_eq!(label("/Applications/Google Chrome.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper",1),"Google Chrome");
        assert_eq!(label("/Users/test/foo/claude", 1), "Claude Code");
    }
}
