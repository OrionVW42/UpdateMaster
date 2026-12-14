//! PC health checks. All read-only: they explain what's wrong and point to the fix, they never change anything.
use crate::com::{self, Disp};
use crate::devices::{self, Device};
use crate::sys::{self, Gpu, Pc};
use crate::win::{self, Guid};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lvl {
    Bad,
    Warn,
    Info,
    Good,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub title: String,
    pub detail: String,
    pub lvl: Lvl,
    /// (button label, target): a settings page, web page or "page:<name>" inside UpdateMaster.
    pub action: Option<(String, String)>,
}
fn c(lvl: Lvl, title: impl Into<String>, detail: impl Into<String>, action: Option<(&str, &str)>) -> Check {
    Check { title: title.into(), detail: detail.into(), lvl, action: action.map(|(a, b)| (a.to_string(), b.to_string())) }
}

const CLSID_AUTO_UPDATE: Guid = Guid(0xBFE1_8E9C, 0x6D87, 0x4450, [0xB3, 0x7C, 0xE0, 0x2F, 0x0B, 0x37, 0x38, 0x03]);

/// Days since Windows Update last installed something successfully.
fn days_since_last_update() -> Option<f64> {
    com::init();
    let au = Disp::create(&CLSID_AUTO_UPDATE).ok()?;
    let v = au.obj("Results").ok()?.get("LastInstallationSuccessDate").ok()?;
    let ole = v.as_f64(); // days since 30 Dec 1899
    if ole < 1.0 {
        return None;
    }
    let now_ole = sys::epoch_now() as f64 / 86_400.0 + 25_569.0;
    Some(now_ole - ole)
}

/// Days since Microsoft Defender's virus definitions were last updated (None if Defender isn't in use).
fn defender_age() -> Option<f64> {
    use winreg::enums::*;
    let k = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags("SOFTWARE\\Microsoft\\Windows Defender\\Signature Updates", KEY_READ | KEY_WOW64_64KEY).ok()?;
    let raw = k.get_raw_value("AVSignatureApplied").ok()?;
    if raw.bytes.len() < 8 {
        return None;
    }
    let ft = i64::from_le_bytes(raw.bytes[..8].try_into().ok()?);
    Some((win::now_ft() - ft) as f64 / 864_000_000_000.0)
}

pub fn windows_support(p: &Pc) -> Check {
    let pro_or_home = !p.edition.to_lowercase().contains("enterprise") && !p.edition.to_lowercase().contains("education");
    match p.build {
        0 => c(Lvl::Info, "Windows version", "Couldn't read the Windows version.", None),
        b if b < 22000 => c(
            Lvl::Bad,
            "Windows 10 no longer gets security updates",
            "Microsoft stopped Windows 10 updates in October 2025 (except for PCs enrolled in Extended Security Updates). Windows Update shows whether this PC can move to Windows 11 for free.",
            Some(("Open Windows Update", "ms-settings:windowsupdate")),
        ),
        b if b < 26100 => c(
            Lvl::Bad,
            format!("{} is out of support", p.windows),
            "This version of Windows 11 no longer gets security updates. The newer version is free through Windows Update.",
            Some(("Open Windows Update", "ms-settings:windowsupdate")),
        ),
        b if b < 26200 && pro_or_home => c(
            Lvl::Warn,
            format!("{} reached end of support in October 2026", p.windows),
            "Move to Windows 11 version 25H2 through Windows Update: it's a quick update (one restart) and keeps security updates coming.",
            Some(("Open Windows Update", "ms-settings:windowsupdate")),
        ),
        _ => c(Lvl::Good, format!("{} is supported", p.windows), format!("Build {}. Microsoft still sends security updates for it.", p.build), None),
    }
}

pub fn run(pc: &Pc, gpus: &[Gpu], devs: &[Device], winget_ok: bool) -> Vec<Check> {
    let mut v = Vec::new();
    // restart pending
    if crate::wu::restart_pending() {
        v.push(c(Lvl::Warn, "Restart Windows to finish updates", "Windows has installed updates that only finish after a restart. Until then some fixes aren't active and new updates may wait.", Some(("Open Windows Update", "ms-settings:windowsupdate"))));
    } else {
        v.push(c(Lvl::Good, "No restart waiting", "Windows isn't waiting for a restart to finish any updates.", None));
    }
    v.push(windows_support(pc));
    // Windows Update service
    match sys::reg_dword("HKLM", "SYSTEM\\CurrentControlSet\\Services\\wuauserv", "Start") {
        Some(4) => v.push(c(Lvl::Bad, "Windows Update is switched off", "The Windows Update service is disabled (often by a \"tweak\" tool), so this PC gets no security fixes. Turn the service back on: Services > Windows Update > Startup type: Manual.", Some(("Open Services", "services.msc")))),
        _ => match days_since_last_update() {
            Some(d) if d > 45.0 => v.push(c(Lvl::Warn, format!("Windows hasn't installed an update for {:.0} days", d), "Windows normally installs updates every month. Check Windows Update for anything stuck or paused.", Some(("Open Windows Update", "ms-settings:windowsupdate")))),
            Some(d) => v.push(c(Lvl::Good, "Windows Update is working", format!("The last update was installed {}.", if d < 1.5 { "today or yesterday".to_string() } else { format!("{:.0} days ago", d) }), None)),
            None => v.push(c(Lvl::Good, "Windows Update is switched on", "The Windows Update service is available.", None)),
        },
    }
    // Defender
    if let Some(d) = defender_age() {
        if d > 3.0 {
            v.push(c(Lvl::Warn, format!("Virus definitions are {:.0} days old", d), "Microsoft Defender normally updates them several times a day. Install the Defender update on the Windows page, or open Windows Security.", Some(("Open Windows Security", "windowsdefender:"))));
        } else {
            v.push(c(Lvl::Good, "Virus definitions are fresh", "Microsoft Defender updated its virus definitions recently.", None));
        }
    }
    // winget
    if !winget_ok {
        v.push(c(Lvl::Bad, "App updates need \"App Installer\"", "Windows Package Manager (winget) isn't installed, so apps can't be updated. Install \"App Installer\" from the Microsoft Store (it's free, from Microsoft).", Some(("Open the Store", "ms-windows-store://pdp/?productid=9NBLGGH4NNS1"))));
    }
    // disk space
    for root in win::fixed_drives() {
        if let Some((total, free)) = win::disk_space(&root) {
            if total < 8 << 30 {
                continue;
            }
            let pct = free as f64 / total as f64 * 100.0;
            let is_sys = root.to_uppercase().starts_with(&win::windows_dir().chars().next().unwrap_or('C').to_uppercase().to_string());
            if pct < 8.0 || (is_sys && free < 15 << 30) {
                v.push(c(
                    Lvl::Warn,
                    format!("Drive {} is almost full ({} free)", root.trim_end_matches('\\'), win::size_str(free as i64)),
                    if is_sys { "Big updates need free space on the Windows drive (Windows feature updates want about 20 GB). SpaceMaster can safely free some." } else { "Games and apps on this drive may fail to update when it's full." },
                    Some(("Open Storage settings", "ms-settings:storagesense")),
                ));
            }
        }
    }
    // devices with problems
    let broken: Vec<String> = devs.iter().filter_map(|d| devices::real_problem(d.problem).map(|why| format!("{} {}", if d.name.is_empty() { "A device" } else { &d.name }, why))).collect();
    if broken.is_empty() {
        v.push(c(Lvl::Good, "All devices are working", "Windows reports no problems with any plugged-in device.", None));
    } else {
        v.push(c(Lvl::Warn, format!("{} with a problem", if broken.len() == 1 { "1 device".to_string() } else { format!("{} devices", broken.len()) }), format!("{}. Windows Update (Drivers page) or the maker's app often has the fix.", broken.iter().take(4).cloned().collect::<Vec<_>>().join("; ")), Some(("Open Device Manager", "devmgmt.msc"))));
    }
    // graphics drivers
    for g in gpus {
        if let Some(days) = g.driver_age_days() {
            if days > 365 {
                v.push(c(Lvl::Warn, format!("{} driver is {} years old", g.name, (days as f64 / 365.0 * 10.0).round() / 10.0), "New graphics drivers fix bugs and speed up recent games. See the Drivers page.", Some(("See drivers", "page:drivers"))));
            }
        }
    }
    // BIOS age (only a hint: an old BIOS isn't wrong by itself)
    if let Some(days) = sys::age_of_mdy(&pc.bios_date) {
        if days > 3 * 365 {
            v.push(c(Lvl::Info, format!("BIOS is from {}", pc.bios_date), "Not a problem by itself. If the PC maker has a newer one with fixes for your issues, see the BIOS & firmware page.", Some(("BIOS & firmware", "page:serious"))));
        }
    }
    // uptime
    let up = sys::uptime_days();
    if up > 14.0 {
        v.push(c(Lvl::Info, format!("Windows has been running for {:.0} days", up), "A restart now and then finishes pending updates and clears out slowdowns.", None));
    }
    v.sort_by_key(|x| x.lvl);
    v
}
