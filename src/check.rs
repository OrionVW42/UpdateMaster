//! `--selftest <log>`: checks the parsing and decision rules on fixed examples, then reads (never changes)
//! this PC through every source. `--report <file>`: a read-only text report of everything UpdateMaster sees.
use crate::*;
use std::cell::RefCell;

pub fn self_test(log: &str) -> bool {
    let out = RefCell::new(String::new());
    let fails = std::cell::Cell::new(0);
    let t = |name: &str, ok: bool, detail: String| {
        out.borrow_mut().push_str(&format!("{}  {name}{}\n", if ok { "PASS" } else { "FAIL" }, if detail.is_empty() { String::new() } else { format!(": {detail}") }));
        if !ok {
            fails.set(fails.get() + 1);
        }
    };

    // --- winget's table parser
    let sample = "   - \r   \\ \r\
Name                       Id                         Version   Available Source\r\n\
--------------------------------------------------------------------------------\r\n\
Git                        Git.Git                    2.56.0.4  2.56.1.2  winget\r\n\
Microsoft Visual Studio C… Microsoft.VisualStudioCode 1.146.0   1.149.1   winget\r\n\
日本語アプリ               Some.JapaneseApp           1.0       2.0       winget\r\n\
OpenAL                     CreativeTechnology.OpenAL  Unknown   1.1       winget\r\n\
4 upgrades available.\r\n\
\r\n\
Name        Id                       Version  Source Pin type\r\n\
-------------------------------------------------------------\r\n\
Node.js     OpenJS.NodeJS            26.4.0   winget Pinning\r\n";
    let rows = winget::parse_tables(sample, &["Name", "Id", "Version", "Available", "Source"]);
    let get = |r: &Vec<(String, String)>, k: &str| r.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
    t("parser: reads the upgrade rows (not the footer or the hold list)", rows.len() == 4, format!("{} rows", rows.len()));
    t("parser: columns", rows.first().map_or(false, |r| get(r, "Id") == "Git.Git" && get(r, "Available") == "2.56.1.2"), String::new());
    t("parser: truncated names", rows.get(1).map_or(false, |r| get(r, "Id") == "Microsoft.VisualStudioCode"), String::new());
    t("parser: double-width characters", rows.get(2).map_or(false, |r| get(r, "Id") == "Some.JapaneseApp" && get(r, "Version") == "1.0"), rows.get(2).map(|r| format!("{r:?}")).unwrap_or_default());
    let pins = winget::parse_tables(sample, &["Name", "Id", "Version", "Source", "Pin type"]);
    t("parser: pin table", pins.iter().any(|r| get(r, "Id") == "OpenJS.NodeJS" && get(r, "Pin type") == "Pinning"), format!("{pins:?}"));
    t("parser: first table not mistaken for pins", !pins.iter().any(|r| get(r, "Id") == "Git.Git"), String::new());

    // --- winget decisions
    let pk = |v: &str| winget::Pkg { id: "X".into(), name: "X".into(), version: v.into(), available: "2".into(), source: "winget".into(), held: false };
    t("unknown version is unsure", pk("Unknown").unsure() && pk("< 2.0").unsure() && !pk("1.0").unsure(), String::new());
    t("odd version jump flagged", winget::odd_jump("1.24012.9.0", "19.9903.1") && winget::odd_jump("5.0", "4.9"), String::new());
    t("normal version jumps not flagged", !winget::odd_jump("2.10.1", "2.12.0") && !winget::odd_jump("9.0.2", "9.1") && !winget::odd_jump("32.2.2", "33.0.3"), String::new());
    t("result codes: already current is fine", matches!(winget::explain(0x8A15_002Bu32 as i32, ""), Ok(Some(_))), String::new());
    t("result codes: restart to finish is a success", matches!(winget::explain(0x8A15_0109u32 as i32, ""), Ok(Some(n)) if n.contains("restart")), String::new());
    t("result codes: app open is explained", matches!(winget::explain(0x8A15_0101u32 as i32, ""), Err(e) if e.contains("open")), String::new());
    t("result codes: bad fingerprint refused", matches!(winget::explain(0x8A15_0011u32 as i32, ""), Err(e) if e.contains("NOT installed")), String::new());
    t("result codes: unknown code shows the code", matches!(winget::explain(0x8A15_9999u32 as i32, "boom"), Err(e) if e.contains("0x8A159999") && e.contains("boom")), String::new());
    t("self-updating apps are left alone", winget::self_updating("Microsoft.Edge").is_some() && winget::self_updating("Microsoft.AppInstaller").is_some() && winget::self_updating("Git.Git").is_none(), String::new());
    t("Windows Terminal needs a warning", winget::caution("Microsoft.WindowsTerminal").is_some(), String::new());

    // --- Windows Update rules
    let (k, _) = wu::classify("Micro-Star - Firmware - 1.0.0.5", &[], "Firmware", 2);
    t("firmware is serious", k == wu::Kind::Serious, String::new());
    let (k, _) = wu::classify("Feature update to Windows 11, version 25H2", &["Upgrades".into()], "", 1);
    t("Windows version upgrade is serious", k == wu::Kind::Serious, String::new());
    let (k, _) = wu::classify("Realtek - Net - 10.1.2", &["Drivers".into()], "Net", 2);
    t("normal driver is a driver", k == wu::Kind::Driver, String::new());
    let (k, _) = wu::classify("2026-12 Cumulative Update for Windows 11", &["Security Updates".into()], "", 1);
    t("cumulative update is a Windows update", k == wu::Kind::Windows, String::new());

    // --- NVIDIA
    t("NVIDIA version from Windows' number", sys::nvidia_version("32.0.16.2140").as_deref() == Some("621.40") && sys::nvidia_version("31.0.15.5222").as_deref() == Some("552.22"), String::new());
    t("NVIDIA newer", nvidia::newer("621.47", "621.40") && !nvidia::newer("621.40", "621.40") && !nvidia::newer("566.36", "621.40"), String::new());
    let xml = "<LookupValue ParentID=\"129\">\n<Name>GeForce RTX 4050 Laptop GPU</Name>\n<Value>1008</Value>\n</LookupValue><LookupValue ParentID=\"127\">\n<Name>GeForce RTX 4070</Name>\n<Value>1015</Value>\n</LookupValue>";
    t("NVIDIA product ids", nvidia::product_ids(xml, "NVIDIA GeForce RTX 4050 Laptop GPU") == Some(("129".into(), "1008".into())) && nvidia::product_ids(xml, "NVIDIA GeForce RTX 4060").is_none(), String::new());

    // --- devices
    t("USB ids", devices::parse_ids("USB\\VID_046D&PID_C539&REV_3901") == (0x046D, 0xC539), String::new());
    t("Bluetooth ids", devices::parse_ids("BTHENUM\\{00001124-0000-1000-8000-00805f9b34fb}_VID&0002046d_PID&b023") == (0x046D, 0xB023), String::new());
    t("brands", devices::brand_of(0x1B1C, 1).map(|b| b.tool) == Some("corsair") && devices::brand_of(0x045E, 0x0B12).map(|b| b.tool) == Some("xboxacc") && devices::brand_of(0x045E, 0x07A5).is_none(), String::new());
    t("problem codes", devices::real_problem(0).is_none() && devices::real_problem(22).is_none() && devices::real_problem(28).is_some(), String::new());

    // --- helper app catalogue
    let ids: Vec<&str> = catalog::TOOLS.iter().map(|t| t.id).collect();
    let mut dedup = ids.clone();
    dedup.sort();
    dedup.dedup();
    t("helper apps: unique ids", dedup.len() == ids.len(), String::new());
    t("helper apps: every one has a source", catalog::TOOLS.iter().all(|t| !t.url.is_empty() && t.winget.map_or(true, |(i, s)| !i.is_empty() && (s == "winget" || s == "msstore" && (i.len() == 12 || i.len() == 14)))), String::new());
    t("helper apps: every device brand has its app", [0x046Du16, 0x1532, 0x1B1C, 0x1038, 0x0B05, 0x31E3, 0x3434, 0x10F5, 0x0FD9].iter().all(|&v| devices::brand_of(v, 0).map_or(false, |b| catalog::tool(b.tool).is_some())), String::new());

    // --- misc
    t("ANSI codes removed", proc::strip_ansi("\x1b[32mok\x1b[0m") == "ok", String::new());
    t("progress bars ignored", proc::is_noise("  ██████▒▒▒  1 MB / 2 MB") && proc::is_noise(" - ") && !proc::is_noise("Successfully installed"), String::new());
    let pc = |b: u32, e: &str| sys::Pc { build: b, edition: e.into(), windows: "Windows".into(), ..Default::default() };
    t("Windows 10 flagged", health::windows_support(&pc(19045, "Professional")).lvl == health::Lvl::Bad, String::new());
    t("Windows 11 24H2 Home flagged", health::windows_support(&pc(26100, "Core")).lvl == health::Lvl::Warn, String::new());
    t("Windows 11 25H2 fine", health::windows_support(&pc(26200, "Core")).lvl == health::Lvl::Good, String::new());
    t("dates", sys::today().0 >= 2025 && sys::age_of_mdy("1-1-2020").map_or(false, |d| d > 1800), String::new());

    // --- this PC, read-only
    let info = sys::pc();
    t("reads the PC", !info.cpu.is_empty() && info.build > 0, format!("{} / {} {} / BIOS {}", info.windows, info.maker, info.model, info.bios_version));
    let gpus = sys::gpus();
    t("reads graphics drivers", !gpus.is_empty(), gpus.iter().map(|g| format!("{} {}", g.name, g.driver)).collect::<Vec<_>>().join(", "));
    let devs = devices::present();
    t("reads devices", devs.len() > 10, format!("{} devices", devs.len()));
    let checks = health::run(&info, &gpus, &devs, winget::available());
    t("health checks run", checks.len() >= 4, format!("{} checks", checks.len()));
    if winget::available() {
        match winget::scan() {
            Ok(s) => t("winget scan (read-only)", !s.installed.is_empty(), format!("{} installed, {} updates", s.installed.len(), s.updates.len())),
            Err(e) => t("winget scan (read-only)", false, e),
        }
    }
    match wu::scan() {
        Ok(v) => t("Windows Update search (read-only)", true, format!("{} waiting", v.len())),
        Err(e) => t("Windows Update search (read-only)", false, e),
    }

    let f = fails.get();
    out.borrow_mut().push_str(&format!("\n{}\n", if f == 0 { "ALL PASSED".to_string() } else { format!("{f} FAILED") }));
    let _ = std::fs::write(log, out.into_inner());
    f == 0
}

pub fn report(file: &str) {
    let mut s = String::new();
    let pc = sys::pc();
    s += &format!("UpdateMaster {} report\n\n{}  (build {}, {})\n{} {}  board {}\nBIOS {} {} dated {}\nCPU {}\nlaptop: {}\n\n", update::VERSION, pc.windows, pc.build, pc.edition, pc.maker, pc.model, pc.board, pc.bios_vendor, pc.bios_version, pc.bios_date, pc.cpu, pc.laptop);
    let gpus = sys::gpus();
    for g in &gpus {
        s += &format!("GPU {} [{}] driver {} ({}) dated {}\n", g.name, g.vendor, g.driver, g.nvidia_version().unwrap_or_default(), g.driver_date);
        if g.vendor == "NVIDIA" {
            match nvidia::latest(&g.name, pc.build >= 22000) {
                Ok(l) => s += &format!("    NVIDIA newest: {} ({}) {}  newer: {}\n", l.version, l.date, l.name, g.nvidia_version().map_or(false, |v| nvidia::newer(&l.version, &v))),
                Err(e) => s += &format!("    NVIDIA lookup: {e}\n"),
            }
        }
    }
    let devs = devices::present();
    s += &format!("\n{} devices present\n", devs.len());
    for (b, names) in devices::brands(&devs) {
        s += &format!("  brand {} -> {}  ({})\n", b.name, b.tool, names.join(", "));
    }
    for d in devs.iter().filter(|d| devices::real_problem(d.problem).is_some()) {
        s += &format!("  PROBLEM {} code {} [{}]\n", d.name, d.problem, d.class);
    }
    let scan = winget::scan();
    let installed: Vec<(String, String)> = scan.as_ref().map(|s| s.installed.iter().map(|p| (p.name.clone(), p.id.clone())).collect()).unwrap_or_default();
    s += "\nHelper apps\n";
    for t in catalog::TOOLS {
        if let Some(f) = catalog::find(t, &installed) {
            s += &format!("  {} installed: {:?}\n", t.name, f);
        }
    }
    s += "\nHealth\n";
    for c in health::run(&pc, &gpus, &devs, winget::available()) {
        s += &format!("  [{:?}] {} - {}\n", c.lvl, c.title, c.detail);
    }
    s += "\nApps (winget)\n";
    match &scan {
        Ok(sc) => {
            for p in &sc.updates {
                s += &format!("  {} | {} | {} -> {} | {}{}{}{}\n", p.name, p.id, p.version, p.available, p.source, if p.held { " HELD" } else { "" }, if p.unsure() { " UNSURE" } else { "" }, if winget::odd_jump(&p.version, &p.available) { " ODD" } else { "" });
            }
        }
        Err(e) => s += &format!("  error: {e}\n"),
    }
    s += "\nWindows Update\n";
    match wu::scan() {
        Ok(v) => {
            for i in v {
                s += &format!("  [{:?}{}] {} | {} | class {} | {}\n", i.kind, if i.recommended { "" } else { ", optional" }, i.title, i.kb, i.driver_class, win::size_str(i.size));
            }
        }
        Err(e) => s += &format!("  error: {e}\n"),
    }
    s += "\nProgrammer tools\n";
    let (d, errs) = dev::scan();
    for p in d {
        s += &format!("  {} {} {} -> {}\n", p.tool, p.name, p.version, p.available);
    }
    for e in errs {
        s += &format!("  note: {e}\n");
    }
    s += &format!("\nrestart pending: {}\nuptime {:.1} days\n", wu::restart_pending(), sys::uptime_days());
    let _ = std::fs::write(file, s);
}

/// `--pipeline-test <log>`: runs the real install path (winget, hidden, streamed, result explained) on an app
/// that is already up to date, so winget finds nothing to do and nothing on the PC changes.
pub fn pipeline_test(log: &str) -> bool {
    let mut out = String::new();
    let data = std::env::temp_dir().join(format!("updatemaster-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&data);
    std::env::set_var("UPDATEMASTER_TEST_DATA", &data);
    let ok = (|| -> Result<String, String> {
        let s = winget::scan()?;
        let current = s
            .installed
            .iter()
            .find(|p| p.source == "winget" && !p.unsure() && winget::self_updating(&p.id).is_none() && !s.updates.iter().any(|u| u.id.eq_ignore_ascii_case(&p.id)))
            .ok_or("no up-to-date winget app found to test with")?
            .clone();
        out.push_str(&format!("testing with {} ({}) {}, which has no update\n", current.name, current.id, current.version));
        let mut lines = Vec::new();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let r = winget::upgrade(&current, &mut |l| lines.push(l.to_string()), &cancel);
        out.push_str(&format!("streamed {} lines:\n", lines.len()));
        for l in lines.iter().take(12) {
            out.push_str(&format!("  | {l}\n"));
        }
        let direct = match r {
            Ok(Some(n)) if n.contains("up to date") => format!("direct result: {n}"),
            Ok(n) => return Err(format!("unexpected success: {n:?}")),
            Err(e) => return Err(e),
        };
        // the same through the window's job queue (one job, then the queue must finish by itself)
        let jobs = std::sync::Arc::new(std::sync::Mutex::new(ui::Jobs::default()));
        {
            let mut j = jobs.lock().map_err(|_| "lock")?;
            j.list.push(ui::Job { key: current.key(), title: current.name.clone(), from: current.version.clone(), to: current.version.clone(), kind: ui::JobKind::App(current.clone()), st: ui::JobSt::Queued, line: String::new() });
            j.running = true;
        }
        ui::worker(jobs.clone(), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)), true);
        let j = jobs.lock().map_err(|_| "lock")?;
        let hist = history::load();
        match (&j.list[0].st, j.running) {
            (ui::JobSt::Done(Some(n)), false) if n.contains("up to date") && hist.last().map_or(false, |h| h.ok && h.title == current.name) => Ok(format!("{direct}\nqueue result: {n}; queue finished; history entry written; restarts blocked: {}", j.blocked)),
            (st, running) => Err(format!("queue ended with {st:?}, running={running}, history={}", hist.len())),
        }
    })();
    let _ = std::fs::remove_dir_all(&data);
    let pass = ok.is_ok();
    out.push_str(&match ok {
        Ok(m) => format!("{m}\nPASS\n"),
        Err(e) => format!("FAIL: {e}\n"),
    });
    let _ = std::fs::write(log, out);
    pass
}
