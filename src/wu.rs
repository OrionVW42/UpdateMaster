//! Windows Update: Windows' own updates and drivers through the Windows Update service (the same one the
//! Settings app uses). Searching works as a normal user; installing needs administrator, so it runs in a
//! second copy of UpdateMaster started with Windows' permission prompt (`--wu-install`).
use crate::com::{self, Disp, Variant};
use crate::win::Guid;

const CLSID_UPDATE_SESSION: Guid = Guid(0x4CB4_3D7F, 0x7EEE, 0x4906, [0x86, 0x98, 0x60, 0xDA, 0x1C, 0x38, 0xF2, 0xFE]);
const CLSID_UPDATE_COLLECTION: Guid = Guid(0x1363_9463, 0x00DB, 0x4646, [0x80, 0x3D, 0x52, 0x80, 0x26, 0x14, 0x0D, 0x88]);
const IID_WINDOWS_DRIVER_UPDATE: Guid = Guid(0xB383_CD1A, 0x5CE9, 0x4504, [0x9F, 0x63, 0x76, 0x4B, 0x12, 0x36, 0xF1, 0x91]);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Security, quality and other Windows updates.
    Windows,
    /// Device drivers.
    Driver,
    /// BIOS / UEFI / firmware, and Windows version upgrades: installed one at a time, with warnings.
    Serious,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kb: String,
    pub kind: Kind,
    /// Windows itself would install it (Microsoft marks it important). Optional ones are only worth it for a problem.
    pub recommended: bool,
    pub size: i64,
    pub severity: String,
    pub categories: Vec<String>,
    pub driver_class: String,
    pub driver_maker: String,
    pub description: String,
    /// 0 never needs a restart, 1 always, 2 might.
    pub reboot: i64,
    pub why_serious: String,
}
impl Item {
    pub fn key(&self) -> String {
        format!("wu:{}", self.id)
    }
    pub fn is_display_driver(&self) -> bool {
        self.kind == Kind::Driver && (self.driver_class.eq_ignore_ascii_case("display") || self.title.to_lowercase().contains("display"))
    }
}

fn session() -> Result<Disp, String> {
    com::init();
    let s = Disp::create(&CLSID_UPDATE_SESSION).map_err(|e| format!("Windows Update isn't available: {e}"))?;
    let _ = s.put("ClientApplicationID", Variant::str("UpdateMaster"));
    Ok(s)
}

fn search(s: &Disp, criteria: &str) -> Result<Disp, String> {
    let searcher = s.call_obj("CreateUpdateSearcher", vec![])?;
    let _ = searcher.put("Online", Variant::bool(true));
    let res = searcher.call_obj("Search", vec![Variant::str(criteria)])?;
    let code = res.n("ResultCode");
    if code == 4 {
        return Err("Windows Update's search failed. Try again later, or open Windows Update in Settings.".into());
    }
    res.obj("Updates")
}

pub fn classify(title: &str, cats: &[String], driver_class: &str, typ: i64) -> (Kind, String) {
    let t = title.to_lowercase();
    let dc = driver_class.to_lowercase();
    if dc == "firmware" || t.contains("bios") || t.contains("firmware") || t.contains("uefi") || t.contains(" ec ") || t.contains("embedded controller") {
        return (Kind::Serious, "a BIOS / firmware update: it rewrites the chip that starts your PC".into());
    }
    if cats.iter().any(|c| c.eq_ignore_ascii_case("upgrades")) || t.contains("feature update") || t.contains("windows 11, version") && t.contains("upgrade") {
        return (Kind::Serious, "a new version of Windows: a big upgrade that takes a long time and several restarts".into());
    }
    if typ == 2 || cats.iter().any(|c| c.eq_ignore_ascii_case("drivers")) {
        return (Kind::Driver, String::new());
    }
    (Kind::Windows, String::new())
}

fn read_item(u: &Disp) -> Item {
    let title = u.s("Title");
    let id = u.obj("Identity").map(|i| i.s("UpdateID")).unwrap_or_default();
    let kb = u.obj("KBArticleIDs").map(|c| c.items().iter().map(|v| format!("KB{}", v.as_string())).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let categories: Vec<String> = u.obj("Categories").map(|c| c.items().into_iter().filter_map(|mut v| v.take_disp()).map(|d| d.s("Name")).collect()).unwrap_or_default();
    let typ = u.n("Type");
    let (driver_class, driver_maker) = if typ == 2 {
        let d = u.query(&IID_WINDOWS_DRIVER_UPDATE);
        let src = d.as_ref().unwrap_or(u);
        (src.s("DriverClass"), src.s("DriverManufacturer"))
    } else {
        (String::new(), String::new())
    };
    let (kind, why_serious) = classify(&title, &categories, &driver_class, typ);
    let reboot = u.obj("InstallationBehavior").map(|b| b.n("RebootBehavior")).unwrap_or(2);
    Item {
        id,
        title,
        kb,
        kind,
        recommended: u.b("AutoSelectOnWebSites") && !u.b("BrowseOnly"),
        size: u.n("MaxDownloadSize"),
        severity: u.s("MsrcSeverity"),
        categories,
        driver_class,
        driver_maker,
        description: u.s("Description"),
        reboot,
        why_serious,
    }
}

/// Lists Windows updates and drivers that aren't installed yet. Read-only.
pub fn scan() -> Result<Vec<Item>, String> {
    let s = session()?;
    let ups = search(&s, "IsInstalled=0 and IsHidden=0")?;
    let mut out: Vec<Item> = ups.items().into_iter().filter_map(|mut v| v.take_disp()).map(|u| read_item(&u)).filter(|i| !i.id.is_empty()).collect();
    out.sort_by_key(|i| (i.kind as u8, !i.recommended, i.title.to_lowercase()));
    Ok(out)
}

/// True when Windows is waiting for a restart to finish installing something.
pub fn restart_pending() -> bool {
    use winreg::enums::*;
    let lm = winreg::RegKey::predef(HKEY_LOCAL_MACHINE);
    lm.open_subkey("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\WindowsUpdate\\Auto Update\\RebootRequired").is_ok()
        || lm.open_subkey("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Component Based Servicing\\RebootPending").is_ok()
}

/// Installs the given updates one at a time (must run as administrator). Each line written to `report`:
/// `STEP <n> <total> <title>`, `OK <id> <note>`, `FAIL <id> <reason>`, `RESTART`.
pub fn install(ids: &[String], report: &mut dyn FnMut(&str)) -> Result<(), String> {
    let s = session()?;
    let ups = search(&s, "IsInstalled=0")?;
    let all: Vec<Disp> = ups.items().into_iter().filter_map(|mut v| v.take_disp()).collect();
    let mut restart = false;
    for (n, id) in ids.iter().enumerate() {
        let Some(u) = all.iter().find(|u| u.obj("Identity").map(|i| i.s("UpdateID")).unwrap_or_default() == *id) else {
            report(&format!("FAIL {id} it is no longer offered (perhaps already installed)"));
            continue;
        };
        let title = u.s("Title");
        report(&format!("STEP {} {} {}", n + 1, ids.len(), title));
        let r = (|| -> Result<String, String> {
            if !u.b("EulaAccepted") {
                u.call("AcceptEula", vec![])?;
            }
            let coll = Disp::create(&CLSID_UPDATE_COLLECTION)?;
            coll.call("Add", vec![Variant::disp(u)])?;
            if !u.b("IsDownloaded") {
                report(&format!("NOTE downloading {title}"));
                let d = s.call_obj("CreateUpdateDownloader", vec![])?;
                d.put_ref("Updates", &coll)?;
                let res = d.call_obj("Download", vec![])?;
                if res.n("ResultCode") >= 4 {
                    return Err(format!("the download failed ({})", com::hresult_text(res.n("HResult") as i32)));
                }
            }
            report(&format!("NOTE installing {title}"));
            let inst = s.call_obj("CreateUpdateInstaller", vec![])?;
            let _ = inst.put("AllowSourcePrompts", Variant::bool(false));
            inst.put_ref("Updates", &coll)?;
            let res = inst.call_obj("Install", vec![])?;
            let one = res.call_obj("GetUpdateResult", vec![Variant::i4(0)])?;
            let code = one.n("ResultCode");
            let needs = res.b("RebootRequired") || one.b("RebootRequired");
            if code == 2 || code == 3 {
                Ok(if needs { "installed; restart Windows to finish".into() } else { "installed".into() })
            } else {
                Err(format!("didn't install ({})", com::hresult_text(one.n("HResult") as i32)))
            }
        })();
        match r {
            Ok(note) => {
                if note.contains("restart") {
                    restart = true;
                }
                report(&format!("OK {id} {note}"));
            }
            Err(e) => report(&format!("FAIL {id} {e}")),
        }
    }
    if restart {
        report("RESTART");
    }
    Ok(())
}
