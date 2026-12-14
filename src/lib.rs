//! UpdateMaster as a library, so MasterSuite can show it in a tab. The UpdateMaster program is src/main.rs.
pub mod catalog;
pub mod check;
pub mod com;
pub mod dev;
pub mod devices;
pub mod health;
pub mod history;
pub mod nvidia;
pub mod proc;
pub mod sys;
pub mod theme;
pub mod ui;
pub mod update;
pub mod win;
pub mod winget;
pub mod wu;

pub use ui::{App, SuiteAsk};
/// The app's logo (PNG).
pub const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

/// The administrator half of installing Windows updates: reads the update ids from `job`, installs them one
/// at a time and writes progress lines to `job.out` for the normal copy of UpdateMaster to show.
pub fn wu_install(job: &str) -> i32 {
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
        match crate::sys::restore_point("Before UpdateMaster driver / firmware updates") {
            Ok(()) => write("RESTORE ok"),
            Err(e) => write(&format!("RESTORE fail {e}")),
        }
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::wu::install(&ids, &mut write))) {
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
