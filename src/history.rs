//! What UpdateMaster has installed, kept in %LocalAppData%\UpdateMaster\history.txt (newest last).
#[derive(Clone, Debug)]
pub struct Entry {
    pub when: i64,
    pub ok: bool,
    pub title: String,
    pub from: String,
    pub to: String,
    pub note: String,
}

fn file() -> String {
    if let Ok(d) = std::env::var("UPDATEMASTER_TEST_DATA") {
        return format!("{d}\\history.txt");
    }
    format!("{}\\UpdateMaster\\history.txt", std::env::var("LOCALAPPDATA").unwrap_or_default())
}
fn clean(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ")
}

pub fn add(ok: bool, title: &str, from: &str, to: &str, note: &str) {
    let _ = std::fs::create_dir_all(crate::win::parent(&file()));
    let line = format!("{}\t{}\t{}\t{}\t{}\t{}\n", crate::sys::epoch_now(), if ok { "OK" } else { "FAIL" }, clean(title), clean(from), clean(to), clean(note));
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file()) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn load() -> Vec<Entry> {
    let txt = std::fs::read_to_string(file()).unwrap_or_default();
    let mut v: Vec<Entry> = txt
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 6 {
                return None;
            }
            Some(Entry { when: f[0].parse().ok()?, ok: f[1] == "OK", title: f[2].into(), from: f[3].into(), to: f[4].into(), note: f[5].into() })
        })
        .collect();
    if v.len() > 500 {
        v.drain(..v.len() - 500);
    }
    v
}

pub fn date(epoch: i64) -> String {
    crate::win::date_str(epoch * 10_000_000 + 116_444_736_000_000_000)
}
