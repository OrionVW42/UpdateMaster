//! Programmer tools: global Python (pip) and Node (npm) packages, and the Rust toolchain (rustup).
//! Only shown when the tool is installed. Never part of "Update all": a newer package can break a project
//! that needs the older one, so these are chosen one by one.
use crate::proc;
use crate::win;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct DevPkg {
    pub tool: &'static str,
    pub name: String,
    pub version: String,
    pub available: String,
}
impl DevPkg {
    pub fn key(&self) -> String {
        format!("{}:{}", self.tool, self.name)
    }
    pub fn tool_name(&self) -> &'static str {
        match self.tool {
            "pip" => "Python package",
            "npm" => "Node.js package",
            _ => "Rust",
        }
    }
}

fn path_dirs() -> Vec<String> {
    std::env::var("PATH").unwrap_or_default().split(';').map(|s| s.trim().trim_end_matches('\\').to_string()).filter(|s| !s.is_empty()).collect()
}

/// The real python.exe (not the Microsoft Store stand-in that opens the Store).
pub fn python() -> Option<String> {
    path_dirs().into_iter().filter(|d| !d.to_lowercase().contains("windowsapps")).map(|d| format!("{d}\\python.exe")).find(|p| win::file_exists(p))
}
/// node.exe and npm's own script, so npm runs without a command window.
pub fn npm() -> Option<(String, String)> {
    for d in path_dirs() {
        let cli = format!("{d}\\node_modules\\npm\\bin\\npm-cli.js");
        let node = format!("{d}\\node.exe");
        if win::file_exists(&cli) && win::file_exists(&node) {
            return Some((node, cli));
        }
    }
    None
}
pub fn rustup() -> Option<String> {
    let p = format!("{}\\.cargo\\bin\\rustup.exe", std::env::var("USERPROFILE").unwrap_or_default());
    if win::file_exists(&p) {
        Some(p)
    } else {
        None
    }
}

fn json_str(obj: &str, key: &str) -> String {
    regex_lite::Regex::new(&format!(r#""{key}"\s*:\s*"([^"]*)""#)).ok().and_then(|r| r.captures(obj).map(|c| c[1].to_string())).unwrap_or_default()
}

/// Outdated packages of every installed tool. Read-only. (Errors of one tool don't stop the others.)
pub fn scan() -> (Vec<DevPkg>, Vec<String>) {
    let mut out = Vec::new();
    let mut errs = Vec::new();
    let mut found = Vec::new();
    if let Some(py) = python() {
        found.push("Python");
        match proc::output(&py, &["-m", "pip", "list", "--outdated", "--format=json", "--disable-pip-version-check"], Duration::from_secs(240)) {
            Ok(o) if o.code == 0 => {
                let re = regex_lite::Regex::new(r"\{[^{}]*\}").expect("regex");
                for m in re.find_iter(&o.text) {
                    let s = m.as_str();
                    let name = json_str(s, "name");
                    if !name.is_empty() {
                        out.push(DevPkg { tool: "pip", name, version: json_str(s, "version"), available: json_str(s, "latest_version") });
                    }
                }
            }
            Ok(_) => errs.push("pip couldn't list packages".into()),
            Err(e) => errs.push(e),
        }
    }
    if let Some((node, cli)) = npm() {
        found.push("Node.js");
        match proc::output(&node, &[&cli, "outdated", "-g", "--json"], Duration::from_secs(180)) {
            Ok(o) => {
                // { "name": { "current": "1.0", "wanted": "...", "latest": "2.0", ... }, ... }
                let re = regex_lite::Regex::new(r#""([^"]+)"\s*:\s*\{([^{}]*)\}"#).expect("regex");
                for c in re.captures_iter(&o.text) {
                    let (name, body) = (c[1].to_string(), &c[2]);
                    let cur = json_str(body, "current");
                    let latest = json_str(body, "latest");
                    if !latest.is_empty() && latest != cur && name != "error" {
                        out.push(DevPkg { tool: "npm", name, version: if cur.is_empty() { "?".into() } else { cur }, available: latest });
                    }
                }
            }
            Err(e) => errs.push(e),
        }
    }
    if let Some(r) = rustup() {
        found.push("Rust");
        if let Ok(o) = proc::output(&r, &["check"], Duration::from_secs(120)) {
            // "stable-x86_64-pc-windows-gnu - Update available : 1.100.0 (abc 2026-..) -> 1.101.0 (def 2026-..)"
            for l in o.text.lines() {
                if let Some((who, rest)) = l.split_once(" - Update available : ") {
                    let (from, to) = rest.split_once(" -> ").unwrap_or((rest, ""));
                    let first = |s: &str| s.split_whitespace().next().unwrap_or("").to_string();
                    out.push(DevPkg { tool: "rustup", name: who.trim().to_string(), version: first(from), available: first(to) });
                }
            }
        }
    }
    let _ = found;
    (out, errs)
}

/// Which programmer tools are installed (for the page's intro).
pub fn tools_present() -> Vec<&'static str> {
    let mut v = Vec::new();
    if python().is_some() {
        v.push("Python");
    }
    if npm().is_some() {
        v.push("Node.js");
    }
    if rustup().is_some() {
        v.push("Rust");
    }
    v
}

/// Updates one package (or, for Rust, the toolchains).
pub fn update(p: &DevPkg, on_line: &mut dyn FnMut(&str), cancel: &AtomicBool) -> Result<Option<String>, String> {
    let ok_name = |n: &str| n.chars().all(|c| c.is_ascii_alphanumeric() || "._-@/".contains(c)) && !n.starts_with('-');
    if !ok_name(&p.name) {
        return Err("unexpected package name".into());
    }
    let t = Duration::from_secs(30 * 60);
    let o = match p.tool {
        "pip" => {
            let py = python().ok_or("Python isn't installed")?;
            proc::run(&py, &["-m", "pip", "install", "--upgrade", "--disable-pip-version-check", &p.name], t, on_line, Some(cancel))?
        }
        "npm" => {
            let (node, cli) = npm().ok_or("Node.js isn't installed")?;
            let spec = format!("{}@latest", p.name);
            proc::run(&node, &[&cli, "install", "-g", &spec], t, on_line, Some(cancel))?
        }
        _ => {
            let r = rustup().ok_or("Rust isn't installed")?;
            proc::run(&r, &["update"], t, on_line, Some(cancel))?
        }
    };
    if o.code == 0 {
        Ok(None)
    } else {
        let last: Vec<&str> = o.text.lines().filter(|l| !l.trim().is_empty()).collect();
        Err(format!("didn't work: {}", last.iter().rev().take(2).rev().cloned().collect::<Vec<_>>().join(" ").chars().take(300).collect::<String>()))
    }
}
