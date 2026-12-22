//! Small wrappers over the Windows API (processes, registry). Non-Windows builds get stubs.
#[cfg(windows)]
use windows_sys::Win32::{Foundation::*, System::Threading::*};

/// Image path of every process visible to this user.
#[cfg(windows)]
pub fn process_images() -> Vec<String> {
    use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
    let mut pids = vec![0u32; 4096];
    let mut needed = 0u32;
    unsafe {
        if EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut needed) == 0 { return vec![]; }
    }
    let mut out = vec![];
    for pid in &pids[..(needed / 4) as usize] {
        if let Some(img) = process_image(*pid) { out.push(img); }
    }
    out
}

#[cfg(windows)]
pub fn process_image(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { return None; }
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(h);
        if ok == 0 { return None; }
        Some(String::from_utf16_lossy(&buf[..size as usize]))
    }
}

/// (pid, image path) of every process.
#[cfg(windows)]
pub fn processes() -> Vec<(u32, String)> {
    use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
    let mut pids = vec![0u32; 4096];
    let mut needed = 0u32;
    unsafe { if EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut needed) == 0 { return vec![]; } }
    pids[..(needed / 4) as usize].iter().filter_map(|p| process_image(*p).map(|i| (*p, i))).collect()
}

#[cfg(not(windows))]
pub fn processes() -> Vec<(u32, String)> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            if let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() {
                if let Ok(exe) = std::fs::read_link(e.path().join("exe")) { out.push((pid, exe.to_string_lossy().to_string())); }
                else if let Ok(comm) = std::fs::read_to_string(e.path().join("comm")) { out.push((pid, comm.trim().to_string())); }
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn process_images() -> Vec<String> { processes().into_iter().map(|p| p.1).collect() }

#[cfg(windows)]
pub fn reg_dword_hklm(path: &str, name: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::*;
    let wpath: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let wname: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut value = 0u32;
    let mut size = 4u32;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, wpath.as_ptr(), wname.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut value as *mut u32 as *mut _, &mut size) };
    if r == 0 { Some(value) } else { None }
}

/// Open a folder or file with the system's default handler.
pub fn open_path(path: &std::path::Path) {
    #[cfg(windows)]
    { let _ = std::process::Command::new("explorer").arg(path).spawn(); }
    #[cfg(not(windows))]
    { let _ = std::process::Command::new("xdg-open").arg(path).spawn(); }
}

pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).creation_flags(0x08000000).spawn();
    }
    #[cfg(not(windows))]
    { let _ = std::process::Command::new("xdg-open").arg(url).spawn(); }
}
