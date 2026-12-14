//! Reading the PC: graphics drivers, BIOS, power, running programs, installed apps, Store apps. Plus the few
//! system calls UpdateMaster needs: blocking restarts that installers schedule, restore points, and starting
//! a second copy of itself with Windows' permission prompt.
use crate::win::{self, w};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use winreg::enums::*;
use winreg::RegKey;

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemPowerStatus(s: *mut u8) -> i32;
    fn GetTickCount64() -> u64;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(h: isize, e: *mut ProcEntry) -> i32;
    fn Process32NextW(h: isize, e: *mut ProcEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn QueryFullProcessImageNameW(h: isize, flags: u32, buf: *mut u16, len: *mut u32) -> i32;
    fn CloseHandle(h: isize) -> i32;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
    fn GetExitCodeProcess(h: isize, code: *mut u32) -> i32;
    fn GetCurrentProcess() -> isize;
}
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn AbortSystemShutdownW(machine: *const u16) -> i32;
    fn OpenProcessToken(p: isize, access: u32, tok: *mut isize) -> i32;
    fn LookupPrivilegeValueW(sys: *const u16, name: *const u16, luid: *mut u64) -> i32;
    fn AdjustTokenPrivileges(tok: isize, disable: i32, new: *const u8, len: u32, prev: *mut c_void, ret: *mut u32) -> i32;
}
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteExW(info: *mut ShellExecInfo) -> i32;
}
#[link(name = "srclient", kind = "raw-dylib")]
extern "system" {
    fn SRSetRestorePointW(info: *const u8, status: *mut u8) -> i32;
}

#[repr(C)]
struct ProcEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    prio: i32,
    flags: u32,
    exe: [u16; 260],
}
#[repr(C)]
struct ShellExecInfo {
    size: u32,
    mask: u32,
    hwnd: isize,
    verb: *const u16,
    file: *const u16,
    params: *const u16,
    dir: *const u16,
    show: i32,
    inst: isize,
    idlist: *mut c_void,
    class: *const u16,
    hkey: isize,
    hotkey: u32,
    icon: isize,
    process: isize,
}

// ---------- registry ----------
fn hive(h: &str) -> RegKey {
    RegKey::predef(if h == "HKCU" { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE })
}
pub fn reg_str(h: &str, path: &str, name: &str) -> Option<String> {
    hive(h).open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY).ok()?.get_value::<String, _>(name).ok()
}
pub fn reg_dword(h: &str, path: &str, name: &str) -> Option<u32> {
    hive(h).open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY).ok()?.get_value::<u32, _>(name).ok()
}

// ---------- graphics ----------
#[derive(Clone, Debug)]
pub struct Gpu {
    pub name: String,
    pub vendor: &'static str,
    /// Windows' driver version, e.g. 32.0.16.2140.
    pub driver: String,
    /// The driver's date as Windows shows it (month-day-year).
    pub driver_date: String,
}
impl Gpu {
    /// NVIDIA's own version number (621.40) from Windows' driver version (32.0.16.2140).
    pub fn nvidia_version(&self) -> Option<String> {
        nvidia_version(&self.driver)
    }
    /// Days since the driver's date (None if unknown).
    pub fn driver_age_days(&self) -> Option<i64> {
        let p: Vec<i64> = self.driver_date.split(['-', '/']).filter_map(|x| x.parse().ok()).collect();
        if p.len() != 3 {
            return None;
        }
        let (m, d, y) = (p[0], p[1], p[2]);
        Some(days_from_civil(today()) - days_from_civil((y, m, d)))
    }
}
pub fn nvidia_version(driver: &str) -> Option<String> {
    let parts: Vec<&str> = driver.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let digits = format!("{}{:0>4}", parts[2], parts[3]);
    if digits.len() < 5 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let last5 = &digits[digits.len() - 5..];
    Some(format!("{}.{}", &last5[..3], &last5[3..]))
}

pub fn gpus() -> Vec<Gpu> {
    let mut out: Vec<Gpu> = Vec::new();
    let class = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    if let Ok(k) = hive("HKLM").open_subkey_with_flags(class, KEY_READ | KEY_WOW64_64KEY) {
        for sub in k.enum_keys().flatten().filter(|s| s.len() == 4 && s.chars().all(|c| c.is_ascii_digit())) {
            let Ok(s) = k.open_subkey(&sub) else { continue };
            let name: String = s.get_value("DriverDesc").unwrap_or_default();
            let dev: String = s.get_value("MatchingDeviceId").unwrap_or_default();
            let low = dev.to_lowercase();
            let ln = name.to_lowercase();
            if name.is_empty() || low.contains("ven_1414") || ln.contains("basic display") || ln.contains("remote") || ln.contains("virtual") || ln.contains("parsec") || ln.contains("indirect") {
                continue;
            }
            let vendor = if low.contains("ven_10de") {
                "NVIDIA"
            } else if low.contains("ven_1002") {
                "AMD"
            } else if low.contains("ven_8086") {
                "Intel"
            } else {
                "Other"
            };
            if !out.iter().any(|g| g.name == name) {
                out.push(Gpu { name, vendor, driver: s.get_value("DriverVersion").unwrap_or_default(), driver_date: s.get_value("DriverDate").unwrap_or_default() });
            }
        }
    }
    out
}

// ---------- the PC itself ----------
#[derive(Clone, Debug, Default)]
pub struct Pc {
    pub maker: String,
    pub model: String,
    pub bios_vendor: String,
    pub bios_version: String,
    pub bios_date: String,
    pub board: String,
    pub cpu: String,
    pub windows: String,
    pub build: u32,
    pub edition: String,
    pub laptop: bool,
}
pub fn pc() -> Pc {
    let b = "HARDWARE\\DESCRIPTION\\System\\BIOS";
    let s = |n: &str| reg_str("HKLM", b, n).unwrap_or_default().trim().to_string();
    let nt = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let build: u32 = reg_str("HKLM", nt, "CurrentBuild").unwrap_or_default().parse().unwrap_or(0);
    let disp = reg_str("HKLM", nt, "DisplayVersion").unwrap_or_default();
    let edition = reg_str("HKLM", nt, "EditionID").unwrap_or_default();
    let (ac, _, _) = power();
    let mut ps = [0u8; 12];
    let laptop = unsafe { GetSystemPowerStatus(ps.as_mut_ptr()) } != 0 && ps[1] != 128 && ps[1] != 255;
    let _ = ac;
    Pc {
        maker: s("SystemManufacturer"),
        model: s("SystemProductName"),
        bios_vendor: s("BIOSVendor"),
        bios_version: s("BIOSVersion"),
        bios_date: s("BIOSReleaseDate"),
        board: format!("{} {}", s("BaseBoardManufacturer"), s("BaseBoardProduct")).trim().to_string(),
        cpu: reg_str("HKLM", "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString").unwrap_or_default().trim().to_string(),
        windows: format!("Windows {} {}", if build >= 22000 { "11" } else { "10" }, disp).trim().to_string(),
        build,
        edition,
        laptop,
    }
}
/// The PC maker in a short, matchable form ("MSI", "Dell", "HP", ...).
pub fn maker_key(maker: &str) -> &'static str {
    let m = maker.to_lowercase();
    if m.contains("micro-star") || m.contains("msi") {
        "MSI"
    } else if m.contains("dell") || m.contains("alienware") {
        "Dell"
    } else if m.contains("hewlett") || m == "hp" || m.starts_with("hp ") {
        "HP"
    } else if m.contains("lenovo") {
        "Lenovo"
    } else if m.contains("asus") {
        "ASUS"
    } else if m.contains("acer") {
        "Acer"
    } else if m.contains("razer") {
        "Razer"
    } else if m.contains("gigabyte") || m.contains("aorus") {
        "Gigabyte"
    } else if m.contains("microsoft") {
        "Microsoft"
    } else {
        ""
    }
}

/// (plugged in, battery %, has a battery)
pub fn power() -> (bool, u8, bool) {
    let mut ps = [0u8; 12];
    if unsafe { GetSystemPowerStatus(ps.as_mut_ptr()) } == 0 {
        return (true, 100, false);
    }
    let has_battery = ps[1] != 128 && ps[1] != 255;
    (ps[0] != 0, if ps[2] == 255 { 100 } else { ps[2] }, has_battery)
}

pub fn uptime_days() -> f64 {
    (unsafe { GetTickCount64() }) as f64 / 86_400_000.0
}

// ---------- dates ----------
fn days_from_civil((y, m, d): (i64, i64, i64)) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
pub fn today() -> (i64, i64, i64) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let z = secs / 86_400 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}
/// Days between a date written month/day/year (Windows' BIOS / driver date) and today.
pub fn age_of_mdy(s: &str) -> Option<i64> {
    let p: Vec<i64> = s.split(['-', '/']).filter_map(|x| x.parse().ok()).collect();
    if p.len() != 3 {
        return None;
    }
    Some(days_from_civil(today()) - days_from_civil((p[2], p[0], p[1])))
}
pub fn epoch_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

// ---------- running programs ----------
/// Full paths of running programs (lower case).
pub fn process_paths() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(0x2, 0);
        if snap == -1 {
            return out;
        }
        let mut e: ProcEntry = std::mem::zeroed();
        e.size = std::mem::size_of::<ProcEntry>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let h = OpenProcess(0x1000, 0, e.pid);
            if h != 0 {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0 {
                    out.push(String::from_utf16_lossy(&buf[..len as usize]).to_lowercase());
                }
                CloseHandle(h);
            }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

/// Where an installed app lives, from Windows' "Installed apps" list (matched by its display name).
pub fn install_dir_of(display_name: &str) -> Option<String> {
    let want = display_name.trim_end_matches('…').trim().to_lowercase();
    if want.len() < 3 {
        return None;
    }
    let roots: [(RegKey, u32); 3] = [(hive("HKLM"), KEY_WOW64_64KEY), (hive("HKLM"), KEY_WOW64_32KEY), (hive("HKCU"), 0)];
    for (h, f) in roots.iter() {
        let Ok(k) = h.open_subkey_with_flags("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", KEY_READ | f) else { continue };
        for sub in k.enum_keys().flatten() {
            let Ok(s) = k.open_subkey(&sub) else { continue };
            let name: String = s.get_value("DisplayName").unwrap_or_default();
            if name.to_lowercase() != want && !(display_name.ends_with('…') && name.to_lowercase().starts_with(&want)) {
                continue;
            }
            let mut dir: String = s.get_value("InstallLocation").unwrap_or_default();
            if dir.trim().is_empty() {
                let icon: String = s.get_value("DisplayIcon").unwrap_or_default();
                let icon = icon.split(',').next().unwrap_or("").trim_matches('"').to_string();
                if !icon.is_empty() {
                    dir = win::parent(&icon).to_string();
                }
            }
            let dir = dir.trim().trim_matches('"').trim_end_matches('\\').to_string();
            // too broad to mean "this app" (a whole Program Files, a drive, Windows)
            let low = dir.to_lowercase();
            let broad = dir.len() < 12 || low.ends_with("\\program files") || low.ends_with("\\program files (x86)") || low.contains("\\windows\\system32") || low.ends_with("\\windows") || low.ends_with("\\appdata\\local") || low.ends_with("\\appdata\\roaming") || low.ends_with("\\programs");
            if !broad && win::dir_exists(&dir) {
                return Some(dir);
            }
        }
    }
    None
}

/// Running programs that belong to an installed app (so its installer would have to close them).
pub fn running_from(dir: &str, procs: &[String]) -> Vec<String> {
    let d = format!("{}\\", dir.to_lowercase().trim_end_matches('\\'));
    let mut v: Vec<String> = procs.iter().filter(|p| p.starts_with(&d)).map(|p| win::leaf(p).to_string()).collect();
    v.sort();
    v.dedup();
    v
}

// ---------- Microsoft Store apps ----------
const PACKAGES: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";
/// An installed Store app whose package name starts with `prefix`: returns the id Windows uses to open it.
pub fn store_app(prefix: &str) -> Option<String> {
    let k = hive("HKCU").open_subkey_with_flags(PACKAGES, KEY_READ).ok()?;
    let p = prefix.to_lowercase();
    for full in k.enum_keys().flatten() {
        if !full.to_lowercase().starts_with(&p) {
            continue;
        }
        let name = full.split('_').next().unwrap_or("");
        let publisher = full.rsplit('_').next().unwrap_or("");
        let family = format!("{name}_{publisher}");
        let root: String = k.open_subkey(&full).ok()?.get_value("PackageRootFolder").unwrap_or_default();
        let manifest = std::fs::read_to_string(format!("{root}\\AppxManifest.xml")).unwrap_or_default();
        let app_id = regex_lite::Regex::new(r#"<Application\s[^>]*Id="([^"]+)""#).ok()?.captures(&manifest).map(|c| c[1].to_string()).unwrap_or_else(|| "App".into());
        return Some(format!("{family}!{app_id}"));
    }
    None
}

// ---------- restarts installers try to schedule ----------
/// Lets this program cancel pending shutdowns (normal users have the right, it just has to be switched on).
pub fn enable_shutdown_privilege() {
    unsafe {
        let mut tok = 0isize;
        if OpenProcessToken(GetCurrentProcess(), 0x20 | 0x8, &mut tok) == 0 {
            return;
        }
        let mut luid = 0u64;
        if LookupPrivilegeValueW(null(), w("SeShutdownPrivilege").as_ptr(), &mut luid) != 0 {
            let mut tp = [0u8; 16];
            tp[0..4].copy_from_slice(&1u32.to_le_bytes());
            tp[4..12].copy_from_slice(&luid.to_le_bytes());
            tp[12..16].copy_from_slice(&2u32.to_le_bytes()); // SE_PRIVILEGE_ENABLED
            AdjustTokenPrivileges(tok, 0, tp.as_ptr(), 16, null_mut(), null_mut());
        }
        CloseHandle(tok);
    }
}
/// Cancels a restart an installer has scheduled. True if there was one.
pub fn abort_restart() -> bool {
    unsafe { AbortSystemShutdownW(null()) != 0 }
}

// ---------- restore point ----------
pub fn restore_point(description: &str) -> Result<(), String> {
    let mut info = vec![0u8; 528];
    info[0..4].copy_from_slice(&100u32.to_le_bytes()); // BEGIN_SYSTEM_CHANGE
    info[4..8].copy_from_slice(&10u32.to_le_bytes()); // DEVICE_DRIVER_INSTALL
    for (k, c) in description.encode_utf16().take(255).enumerate() {
        info[16 + k * 2..18 + k * 2].copy_from_slice(&c.to_le_bytes());
    }
    let mut status = vec![0u8; 16];
    let ok = unsafe { SRSetRestorePointW(info.as_ptr(), status.as_mut_ptr()) } != 0;
    let code = u32::from_le_bytes([status[0], status[1], status[2], status[3]]);
    if !ok {
        return Err(match code {
            1058 => "System Protection is switched off on this PC, so no restore point was made".into(),
            5 => "needs administrator rights".into(),
            c => format!("Windows did not make a restore point (code {c})"),
        });
    }
    let seq = status[4..12].to_vec();
    info[0..4].copy_from_slice(&101u32.to_le_bytes()); // END_SYSTEM_CHANGE
    info[8..16].copy_from_slice(&seq);
    unsafe { SRSetRestorePointW(info.as_ptr(), status.as_mut_ptr()) };
    Ok(())
}

// ---------- a second copy of UpdateMaster with administrator rights ----------
/// Starts this exe with `params` through Windows' permission prompt and waits for it.
/// Err if the prompt was declined. `tick` is called about every 200 ms while waiting.
pub fn run_elevated(params: &str, tick: &mut dyn FnMut()) -> Result<u32, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().to_string();
    let (verb, file, p) = (w("runas"), w(&exe), w(params));
    let mut info: ShellExecInfo = unsafe { std::mem::zeroed() };
    info.size = std::mem::size_of::<ShellExecInfo>() as u32;
    info.mask = 0x40; // SEE_MASK_NOCLOSEPROCESS
    info.verb = verb.as_ptr();
    info.file = file.as_ptr();
    info.params = p.as_ptr();
    info.show = 0;
    if unsafe { ShellExecuteExW(&mut info) } == 0 || info.process == 0 {
        return Err("the Windows permission prompt was declined, so nothing was installed".into());
    }
    loop {
        let r = unsafe { WaitForSingleObject(info.process, 200) };
        tick();
        if r == 0 {
            break;
        }
    }
    let mut code = 0u32;
    unsafe {
        GetExitCodeProcess(info.process, &mut code);
        CloseHandle(info.process);
    }
    Ok(code)
}

/// Opens a program, Store app ("shell:AppsFolder\..."), web page or settings page.
pub fn open(target: &str) -> bool {
    win::shell_open("open", target, "")
}
