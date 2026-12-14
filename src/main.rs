#![windows_subsystem = "windows"]
//! UpdateMaster: keeps a whole Windows PC up to date and healthy, safely. Apps through winget, Windows and
//! drivers through Windows Update, graphics drivers / BIOS / device firmware through the makers' own apps.
mod catalog;
mod check;
mod com;
mod dev;
mod devices;
mod health;
mod history;
mod nvidia;
mod proc;
mod sys;
mod theme;
mod ui;
mod update;
mod win;
mod winget;
mod wu;

use eframe::egui;
use std::sync::Arc;

const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

fn logo_icon() -> Option<egui::IconData> {
    let mut dec = png::Decoder::new(LOGO_PNG);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        _ => return None,
    };
    Some(egui::IconData { rgba, width: info.width, height: info.height })
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn page_from(name: &str) -> ui::Page {
    match name.to_lowercase().as_str() {
        "apps" => ui::Page::Apps,
        "windows" => ui::Page::Windows,
        "drivers" => ui::Page::Drivers,
        "devices" => ui::Page::Devices,
        "serious" | "bios" => ui::Page::Serious,
        "dev" => ui::Page::Dev,
        "health" => ui::Page::Health,
        "history" => ui::Page::History,
        "settings" => ui::Page::Settings,
        _ => ui::Page::Overview,
    }
}

/// The administrator half of installing Windows updates: reads the update ids from `job`, installs them one
/// at a time and writes progress lines to `job.out` for the normal copy of UpdateMaster to show.
fn wu_install(job: &str) -> i32 {
    let out_path = format!("{job}.out");
    let txt = std::fs::read_to_string(job).unwrap_or_default();
    let mut restore = false;
    let mut ids = Vec::new();
    for l in txt.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        if l == "RESTORE" {
            restore = true;
        } else if l.len() <= 64 && l.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            ids.push(l.to_string());
        }
    }
    let file = std::fs::OpenOptions::new().create(true).append(true).open(&out_path);
    let Ok(mut file) = file else { return 2 };
    let mut write = |s: &str| {
        use std::io::Write;
        let _ = file.write_all(format!("{s}\n").as_bytes());
        let _ = file.flush();
    };
    if restore {
        match sys::restore_point("Before UpdateMaster driver / firmware updates") {
            Ok(()) => write("RESTORE ok"),
            Err(e) => write(&format!("RESTORE fail {e}")),
        }
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wu::install(&ids, &mut write))) {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => {
            for id in &ids {
                write(&format!("FAIL {id} {e}"));
            }
            1
        }
        Err(_) => 1,
    }
}

/// Removes the installed copy (its history and settings in %LocalAppData%\UpdateMaster go too).
fn uninstall(quiet: bool) {
    use winreg::enums::HKEY_CURRENT_USER;
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let expected = format!("{local}\\Programs\\UpdateMaster");
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_string_lossy().to_string())).unwrap_or_default();
    if !quiet && win::message_box("Remove UpdateMaster from this PC?\n\nEverything it installed stays installed.", "UpdateMaster", 0x4 | 0x20) != 6 {
        return;
    }
    for lnk in [format!("{}\\UpdateMaster.lnk", win::shell_folder(0x02)), format!("{}\\UpdateMaster.lnk", win::shell_folder(0x10))] {
        let _ = std::fs::remove_file(lnk);
    }
    let _ = winreg::RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\UpdateMaster");
    let _ = std::fs::remove_dir_all(format!("{local}\\UpdateMaster"));
    if !local.is_empty() && win::eq_ic(dir.trim_end_matches('\\'), &expected) {
        if let Ok(me) = std::env::current_exe() {
            let parked = std::env::temp_dir().join(format!("UpdateMaster-removed-{}.tmp", std::process::id()));
            let _ = std::fs::rename(&me, &parked);
        }
        let _ = std::env::set_current_dir(std::env::temp_dir());
        let _ = std::fs::remove_dir_all(&expected);
    }
    if !quiet {
        win::message_box("UpdateMaster has been removed.", "UpdateMaster", 0x40);
    }
}

fn main() {
    // a crash leaves a note behind instead of vanishing silently
    std::panic::set_hook(Box::new(|info| {
        let dir = format!("{}\\UpdateMaster", std::env::var("LOCALAPPDATA").unwrap_or_default());
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(format!("{dir}\\crash.txt"), format!("UpdateMaster {} stopped: {info}", update::VERSION));
    }));
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--wu-install" {
        std::process::exit(wu_install(&args[2]));
    }
    if args.len() >= 3 && args[1] == "--selftest" {
        let ok = check::self_test(&args[2]);
        std::process::exit(if ok { 0 } else { 1 });
    }
    if args.len() >= 3 && args[1] == "--pipeline-test" {
        let ok = check::pipeline_test(&args[2]);
        std::process::exit(if ok { 0 } else { 1 });
    }
    if args.len() >= 3 && args[1] == "--report" {
        check::report(&args[2]);
        return;
    }
    if args.len() >= 2 && args[1] == "--uninstall" {
        uninstall(args.iter().any(|a| a == "--quiet"));
        return;
    }
    if args.len() >= 3 && args[1] == "--update-check" {
        let log = args[2].clone();
        let lines = std::sync::Mutex::new(String::new());
        update::check_and_download(&|s| lines.lock().map(|mut l| l.push_str(&format!("{s:?}\n"))).unwrap_or(()));
        let _ = std::fs::write(log, lines.into_inner().unwrap_or_default());
        return;
    }
    let shot = arg(&args, "--shot").map(|file| ui::ShotCfg { file, page: page_from(&arg(&args, "--page").unwrap_or_default()), review: args.iter().any(|a| a == "--review"), demo: args.iter().any(|a| a == "--demo"), frames: 0, sent: false });
    if shot.is_none() {
        std::thread::spawn(update::cleanup_old);
        if update::auto_update() && update::apply_and_restart(&args) {
            return;
        }
    }
    let mut vp = egui::ViewportBuilder::default().with_title("UpdateMaster").with_inner_size([1320.0, 900.0]).with_min_inner_size([1100.0, 760.0]);
    if let Some(icon) = logo_icon() {
        vp = vp.with_icon(Arc::new(icon));
    }
    let opts = eframe::NativeOptions { viewport: vp, centered: true, ..Default::default() };
    let updated = args.iter().any(|a| a == "--updated");
    let result = eframe::run_native("UpdateMaster", opts, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, shot, updated)))));
    if let Err(e) = result {
        win::message_box(&format!("UpdateMaster could not open its window on this PC, so it closed. Nothing was changed.\n\nDetails: {e}"), "UpdateMaster", 0x30);
    }
}
