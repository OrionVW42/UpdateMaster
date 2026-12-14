//! Runs a helper program (winget, pip, npm, rustup) with no window, streaming its output line by line.
//! Progress bars and spinners that redraw with \r are dropped; only real text lines are passed on.
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct Out {
    pub code: i32,
    pub text: String,
}

/// Removes ANSI colour/cursor codes.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            if it.peek() == Some(&'[') {
                it.next();
                while let Some(&n) = it.peek() {
                    it.next();
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else if it.peek() == Some(&']') {
                // OSC ... BEL or ESC \
                while let Some(n) = it.next() {
                    if n == '\x07' {
                        break;
                    }
                    if n == '\x1b' {
                        it.next();
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// True for lines that are only a spinner or a progress bar.
pub fn is_noise(l: &str) -> bool {
    let t = l.trim();
    t.is_empty() || t.chars().all(|c| matches!(c, '-' | '\\' | '|' | '/' | ' ')) || t.contains('█') || t.contains('▒') || t.contains('░')
}

/// Run `exe args…` hidden. `on_line` gets every real output line. Stops (and kills the program) on timeout or cancel.
pub fn run(exe: &str, args: &[&str], timeout: Duration, on_line: &mut dyn FnMut(&str), cancel: Option<&AtomicBool>) -> Result<Out, String> {
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", crate::win::leaf(exe)))?;
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let mut readers = Vec::new();
    if let Some(mut so) = child.stdout.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            let mut b = [0u8; 8192];
            while let Ok(n) = so.read(&mut b) {
                if n == 0 || tx.send(b[..n].to_vec()).is_err() {
                    break;
                }
            }
        }));
    }
    if let Some(mut se) = child.stderr.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            let mut b = [0u8; 8192];
            while let Ok(n) = se.read(&mut b) {
                if n == 0 || tx.send(b[..n].to_vec()).is_err() {
                    break;
                }
            }
        }));
    }
    drop(tx);
    let start = Instant::now();
    let mut raw: Vec<u8> = Vec::new();
    let mut pending: Vec<u8> = Vec::new();
    let mut flush_line = |bytes: &[u8], on_line: &mut dyn FnMut(&str)| {
        let s = strip_ansi(&String::from_utf8_lossy(bytes));
        // a line redrawn with \r: only the last version counts
        let last = s.trim_end_matches('\r').rsplit('\r').next().unwrap_or("").trim_end().to_string();
        if !is_noise(&last) {
            on_line(&last);
        }
    };
    let mut killed: Option<&str> = None;
    let code;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(chunk) => {
                raw.extend_from_slice(&chunk);
                for &b in &chunk {
                    if b == b'\n' {
                        flush_line(&pending, on_line);
                        pending.clear();
                    } else {
                        pending.push(b);
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
                break;
            }
        }
        if killed.is_none() {
            if start.elapsed() > timeout {
                killed = Some("took too long and was stopped");
            } else if cancel.map_or(false, |c| c.load(Ordering::Relaxed)) {
                killed = Some("was stopped");
            }
            if killed.is_some() {
                let _ = child.kill();
            }
        }
    }
    if !pending.is_empty() {
        flush_line(&pending, on_line);
    }
    for r in readers {
        let _ = r.join();
    }
    if let Some(why) = killed {
        return Err(format!("{} {why}", crate::win::leaf(exe)));
    }
    Ok(Out { code, text: strip_ansi(&String::from_utf8_lossy(&raw)) })
}

/// Run and just collect the output.
pub fn output(exe: &str, args: &[&str], timeout: Duration) -> Result<Out, String> {
    run(exe, args, timeout, &mut |_| {}, None)
}
