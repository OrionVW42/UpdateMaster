//! Apps through the Windows Package Manager (winget): Microsoft's own installer service. It downloads each
//! app's official installer, checks it against the fingerprint (SHA-256) in Microsoft's catalogue, and runs it
//! silently the way that installer needs. Rules:
//!  - never "upgrade --all": one package, one command, so one bad update can't take others with it;
//!  - packages you held (winget pins) are never updated;
//!  - packages whose installed version winget can't read are never part of "update all" (it can't prove the
//!    new one is newer).
use crate::proc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub fn exe() -> String {
    format!("{}\\Microsoft\\WindowsApps\\winget.exe", std::env::var("LOCALAPPDATA").unwrap_or_default())
}
pub fn available() -> bool {
    crate::win::exists(&exe())
}

#[derive(Clone, Debug, Default)]
pub struct Pkg {
    pub id: String,
    pub name: String,
    pub version: String,
    pub available: String,
    pub source: String,
    pub held: bool,
}
impl Pkg {
    /// winget can't read the installed version ("Unknown", "< 2.0"): it can't prove the new one is newer.
    pub fn unsure(&self) -> bool {
        let v = self.version.to_lowercase();
        v.is_empty() || v == "unknown" || v.starts_with('<') || v.starts_with('>')
    }
    pub fn key(&self) -> String {
        format!("winget:{}", self.id)
    }
}

/// Version jumps that look wrong (winget's catalogue sometimes renumbers an app): 1.24 -> 19.99.
pub fn odd_jump(from: &str, to: &str) -> bool {
    let major = |s: &str| s.split(|c: char| !c.is_ascii_digit()).find(|x| !x.is_empty()).and_then(|x| x.parse::<u64>().ok());
    match (major(from), major(to)) {
        (Some(a), Some(b)) => (a > 0 && b > a * 5 && b - a >= 10) || b < a,
        _ => false,
    }
}

/// Apps that keep themselves up to date, or that winget must not update while it is itself running.
pub fn self_updating(id: &str) -> Option<&'static str> {
    match id {
        "Microsoft.Edge" | "Microsoft.EdgeWebView2Runtime" | "Microsoft.Edge.Beta" | "Microsoft.Edge.Dev" => Some("Edge updates itself in the background (open edge://settings/help to check now)"),
        "Microsoft.AppInstaller" => Some("This is winget itself: it updates through the Microsoft Store"),
        "Microsoft.Teams" | "Microsoft.Teams.Free" => Some("Teams updates itself when it is open"),
        _ => None,
    }
}

/// Packages that need a word of warning before they are updated.
pub fn caution(id: &str) -> Option<&'static str> {
    let l = id.to_lowercase();
    if l == "microsoft.windowsterminal" {
        return Some("The installer closes every open Windows Terminal window, which stops anything running in them.");
    }
    if l.starts_with("microsoft.visualstudio.20") || l.starts_with("microsoft.visualstudio.buildtools") {
        return Some("A big update that closes Visual Studio and can take a long time.");
    }
    if l.contains("nvidia") || l.contains("amd.") && l.contains("driver") {
        return Some("A graphics driver: the screen may go black for a moment while it installs.");
    }
    None
}

// ---------- the table parser (winget prints aligned tables; there is no JSON output) ----------
fn char_width(c: char) -> usize {
    let cp = c as u32;
    if (0x1100..=0x115f).contains(&cp)
        || (0x2e80..=0xa4cf).contains(&cp)
        || (0xac00..=0xd7a3).contains(&cp)
        || (0xf900..=0xfaff).contains(&cp)
        || (0xfe30..=0xfe4f).contains(&cp)
        || (0xff00..=0xff60).contains(&cp)
        || (0xffe0..=0xffe6).contains(&cp)
        || (0x1f300..=0x1faff).contains(&cp)
    {
        2
    } else {
        1
    }
}

/// Slices a row into columns by terminal cell position. None when text runs across a column boundary
/// (a real row always has a space just before each column; a prose footer almost never does).
fn cells(line: &str, starts: &[usize]) -> Option<Vec<String>> {
    let mut out = vec![String::new(); starts.len()];
    let mut col = 0usize;
    let mut idx = 0usize;
    for ch in line.chars() {
        while idx + 1 < starts.len() && col >= starts[idx + 1] {
            idx += 1;
        }
        if ch != ' ' && starts.contains(&(col + 1)) {
            return None;
        }
        out[idx].push(ch);
        col += char_width(ch);
    }
    Some(out.into_iter().map(|s| s.trim().to_string()).collect())
}

fn is_rule(l: &str) -> bool {
    let t = l.trim_end();
    t.len() >= 10 && t.chars().all(|c| c == '-')
}

/// Finds every "header / ----- / rows" table in winget output; each row maps column name -> value.
pub fn parse_tables(text: &str, columns: &[&str]) -> Vec<Vec<(String, String)>> {
    let lines: Vec<String> = text.split('\n').map(|l| l.trim_end_matches('\r').rsplit('\r').next().unwrap_or("").trim_end().to_string()).collect();
    let mut rows = Vec::new();
    let mut header: Option<Vec<(String, usize)>> = None;
    for i in 0..lines.len() {
        let line = &lines[i];
        if is_rule(line) && i > 0 {
            let h = &lines[i - 1];
            let mut found: Vec<(String, usize)> = Vec::new();
            for name in columns {
                // a column name stands alone: start of line or a space before it, space or end after it
                let mut from = 0;
                while let Some(pos) = h[from..].find(name) {
                    let at = from + pos;
                    let before_ok = at == 0 || h[..at].ends_with(' ');
                    let after = at + name.len();
                    let after_ok = after >= h.len() || h[after..].starts_with(' ');
                    if before_ok && after_ok {
                        // cell position, not byte position
                        let cell = h[..at].chars().map(char_width).sum();
                        found.push((name.to_string(), cell));
                        break;
                    }
                    from = at + name.len();
                }
            }
            found.sort_by_key(|f| f.1);
            // every heading must be one we asked for (the hold list and the update list share most names)
            let mut rest = h.to_string();
            for (name, _) in &found {
                rest = rest.replacen(name.as_str(), "", 1);
            }
            let only_ours = rest.trim().is_empty();
            header = if only_ours && found.len() >= 2 && found[0].1 == 0 { Some(found) } else { None };
            continue;
        }
        let Some(hd) = &header else { continue };
        if line.trim().is_empty() || lines.get(i + 1).map_or(false, |n| is_rule(n)) {
            continue;
        }
        let starts: Vec<usize> = hd.iter().map(|c| c.1).collect();
        let Some(vals) = cells(line, &starts) else { continue };
        let row: Vec<(String, String)> = hd.iter().map(|c| c.0.clone()).zip(vals).collect();
        let get = |k: &str| row.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str()).unwrap_or("");
        if get("Id").is_empty() || get("Name").is_empty() {
            continue; // footers like "7 upgrades available."
        }
        rows.push(row);
    }
    rows
}

fn field(row: &[(String, String)], k: &str) -> String {
    row.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default()
}

const COMMON: [&str; 4] = ["--accept-source-agreements", "--disable-interactivity", "--output-locale", "en-US"];

pub struct Scan {
    /// Everything winget can see installed (also used to tell whether helper apps are installed).
    pub installed: Vec<Pkg>,
    /// Installed packages with a newer version.
    pub updates: Vec<Pkg>,
}

/// Lists installed apps, available updates and holds. Read-only.
pub fn scan() -> Result<Scan, String> {
    if !available() {
        return Err("Windows Package Manager (winget) isn't installed. Install \"App Installer\" from the Microsoft Store.".into());
    }
    let x = exe();
    let run = |args: Vec<&'static str>| {
        let x = x.clone();
        std::thread::spawn(move || {
            let mut a: Vec<&str> = args;
            a.extend_from_slice(&COMMON);
            proc::output(&x, &a, Duration::from_secs(300))
        })
    };
    let list = run(vec!["list"]);
    let upg = run(vec!["upgrade", "--include-unknown", "--include-pinned"]);
    let pins = std::thread::spawn({
        let x = x.clone();
        move || proc::output(&x, &["pin", "list", "--disable-interactivity", "--output-locale", "en-US"], Duration::from_secs(120))
    });
    let list = list.join().map_err(|_| "winget stopped unexpectedly".to_string())??;
    let upg = upg.join().map_err(|_| "winget stopped unexpectedly".to_string())??;
    let pins = pins.join().map_err(|_| "winget stopped unexpectedly".to_string())?.map(|o| o.text).unwrap_or_default();
    let cols = ["Name", "Id", "Version", "Available", "Source"];
    let list_rows = parse_tables(&list.text, &cols);
    if list_rows.is_empty() {
        let tail: Vec<&str> = list.text.lines().filter(|l| !proc::is_noise(l)).collect();
        let msg: String = tail.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" ").trim().chars().take(300).collect();
        return Err(if msg.is_empty() { "winget returned nothing".into() } else { msg });
    }
    let held: Vec<String> = parse_tables(&pins, &["Name", "Id", "Version", "Source", "Pin type"]).iter().map(|r| field(r, "Id").to_lowercase()).collect();
    let to_pkg = |r: &[(String, String)]| Pkg {
        id: field(r, "Id"),
        name: field(r, "Name"),
        version: field(r, "Version"),
        available: field(r, "Available"),
        source: field(r, "Source"),
        held: held.contains(&field(r, "Id").to_lowercase()),
    };
    let mut installed: Vec<Pkg> = Vec::new();
    for r in &list_rows {
        let p = to_pkg(r);
        if !installed.iter().any(|q| q.id.eq_ignore_ascii_case(&p.id)) {
            installed.push(p); // winget lists some packages twice (x86 + x64)
        }
    }
    let mut updates: Vec<Pkg> = Vec::new();
    for r in parse_tables(&upg.text, &cols) {
        let p = to_pkg(&r);
        if !p.available.is_empty() && !updates.iter().any(|q| q.id.eq_ignore_ascii_case(&p.id)) {
            updates.push(p);
        }
    }
    updates.sort_by_key(|p| p.name.to_lowercase());
    Ok(Scan { installed, updates })
}

/// Plain-language meaning of winget's result codes. Ok(Some(note)) = worked, with a note.
pub fn explain(code: i32, tail: &str) -> Result<Option<String>, String> {
    let c = code as u32;
    match c {
        0 => Ok(None),
        0x8A15_002B => Ok(Some("already up to date".into())),
        0x8A15_0109 => Ok(Some("installed; restart Windows to finish".into())),
        0x8A15_010B => Ok(Some("installed; the installer restarted Windows".into())),
        0x8A15_0101 => Err("the app is open. Close it and try again.".into()),
        0x8A15_0102 => Err("another installer is already running. Try again when it has finished.".into()),
        0x8A15_0103 => Err("some of the app's files are in use. Close the app (or restart Windows) and try again.".into()),
        0x8A15_0104 => Err("the installer needs something else installed first.".into()),
        0x8A15_0105 => Err("the drive is full. Free some space (SpaceMaster can help) and try again.".into()),
        0x8A15_0106 => Err("not enough free memory. Close some apps and try again.".into()),
        0x8A15_0107 => Err("no internet connection.".into()),
        0x8A15_010A => Err("Windows needs a restart before this can be installed. Restart, then try again.".into()),
        0x8A15_010C => Err("cancelled (the Windows permission prompt was declined).".into()),
        0x8A15_010D => Err("another version is already installed; the publisher's installer refused to replace it.".into()),
        0x8A15_010E => Err("the installer refused because it would be a downgrade.".into()),
        0x8A15_010F => Err("blocked by a policy on this PC.".into()),
        0x8A15_0011 => Err("the download didn't match its fingerprint in Microsoft's catalogue, so it was NOT installed.".into()),
        0x8A15_0014 => Err("couldn't reach the package catalogue. Check the internet connection.".into()),
        _ => {
            let t: Vec<&str> = tail.lines().filter(|l| !proc::is_noise(l)).collect();
            let last = t.iter().rev().take(2).rev().cloned().collect::<Vec<_>>().join(" ");
            Err(if last.trim().is_empty() { format!("didn't work (code 0x{c:08X})") } else { format!("didn't work (code 0x{c:08X}): {}", last.trim()) })
        }
    }
}

/// Updates one package. Installers that need administrator rights show Windows' own permission prompt.
pub fn upgrade(p: &Pkg, on_line: &mut dyn FnMut(&str), cancel: &AtomicBool) -> Result<Option<String>, String> {
    if p.held {
        return Err(format!("{} is held, so it is not updated", p.name));
    }
    let mut args: Vec<&str> = vec!["upgrade", "--id", &p.id, "--exact", "--silent", "--accept-package-agreements"];
    args.extend_from_slice(&COMMON);
    if !p.source.is_empty() {
        args.push("--source");
        args.push(&p.source);
    }
    if p.unsure() {
        args.push("--include-unknown");
    }
    let o = proc::run(&exe(), &args, Duration::from_secs(60 * 60), on_line, Some(cancel))?;
    explain(o.code, &o.text)
}

/// Installs a package that isn't there yet (a helper app such as the NVIDIA App or Logitech G HUB).
pub fn install(id: &str, source: &str, on_line: &mut dyn FnMut(&str), cancel: &AtomicBool) -> Result<Option<String>, String> {
    let mut args: Vec<&str> = vec!["install", "--id", id, "--exact", "--source", source, "--accept-package-agreements"];
    if source == "winget" {
        args.push("--silent");
    }
    args.extend_from_slice(&COMMON);
    let o = proc::run(&exe(), &args, Duration::from_secs(60 * 60), on_line, Some(cancel))?;
    explain(o.code, &o.text)
}

/// Hold (pin) or release a package, so it is or isn't updated.
pub fn set_hold(id: &str, hold: bool) -> Result<(), String> {
    let args: Vec<&str> = if hold {
        vec!["pin", "add", "--id", id, "--exact", "--accept-source-agreements", "--disable-interactivity"]
    } else {
        vec!["pin", "remove", "--id", id, "--exact", "--disable-interactivity"]
    };
    let o = proc::output(&exe(), &args, Duration::from_secs(120))?;
    if o.code == 0 {
        Ok(())
    } else {
        explain(o.code, &o.text).map(|_| ())
    }
}
