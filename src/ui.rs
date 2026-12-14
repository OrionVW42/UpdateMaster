//! The UpdateMaster window. Same look as SpaceMaster and FrameMaster, in violet and sky blue.
//! Pages: overview, apps, Windows, drivers, devices & helper apps, BIOS & firmware, programmer tools, health,
//! history, settings. Nothing installs without a review step; serious updates (BIOS, firmware, new Windows
//! versions) install one at a time behind extra checks.
use crate::catalog::{self, Found, Tool};
use crate::dev::{self, DevPkg};
use crate::devices::{self, Device};
use crate::health::{self, Check, Lvl};
use crate::history;
use crate::nvidia;
use crate::sys::{self, Gpu, Pc};
use crate::theme::*;
use crate::update;
use crate::win;
use crate::winget::{self, Pkg};
use crate::wu;
use eframe::egui::{self, Align2, Color32, CursorIcon, Pos2, Rect, Rounding, Sense, Stroke, Ui, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Overview,
    Apps,
    Windows,
    Drivers,
    Devices,
    Serious,
    Dev,
    Health,
    History,
    Settings,
    Progress,
}

pub struct ShotCfg {
    pub file: String,
    pub page: Page,
    pub review: bool,
    /// Screenshots for the public README: made-up devices instead of this PC's (device names can be personal).
    pub demo: bool,
    pub frames: u32,
    pub sent: bool,
}

// ---------- jobs ----------
#[derive(Clone, Debug)]
pub enum JobKind {
    App(Pkg),
    Tool { id: String, source: String },
    Wu { id: String, risky: bool },
    Dev(DevPkg),
}
#[derive(Clone, Debug, PartialEq)]
pub enum JobSt {
    Queued,
    Running,
    Done(Option<String>),
    Failed(String),
    Skipped,
}
#[derive(Clone, Debug)]
pub struct Job {
    pub key: String,
    pub title: String,
    pub from: String,
    pub to: String,
    pub kind: JobKind,
    pub st: JobSt,
    pub line: String,
}
#[derive(Default)]
pub struct Jobs {
    pub list: Vec<Job>,
    pub running: bool,
    pub stop: bool,
    pub blocked: u32,
    pub restart: bool,
    pub restore: Option<Result<(), String>>,
}

// ---------- one update, whatever its source ----------
#[derive(Clone, Debug)]
struct Upd {
    key: String,
    page: Page,
    title: String,
    sub: String,
    from: String,
    to: String,
    /// Why it isn't part of "update all" (shown, and it starts unticked).
    warn: Option<String>,
    /// BIOS / firmware / Windows upgrade: installed alone, with extra checks.
    serious: Option<String>,
    kind: JobKind,
    admin: bool,
    restart: bool,
}
impl Upd {
    fn safe(&self) -> bool {
        self.warn.is_none() && self.serious.is_none()
    }
}

struct Review {
    keys: Vec<String>,
    on: HashSet<String>,
    serious: bool,
    ack: bool,
}

enum Msg {
    Basics(Pc, Vec<Gpu>, Vec<Device>),
    Apps(Result<winget::Scan, String>, HashMap<String, Vec<String>>),
    Wu(Result<Vec<wu::Item>, String>),
    Dev(Vec<DevPkg>, Vec<String>, Vec<&'static str>),
    Nv(String, Result<nvidia::Latest, String>),
    Health(Vec<Check>),
    Flash(String),
}

pub struct App {
    page: Page,
    pc: Option<Pc>,
    gpus: Vec<Gpu>,
    devs: Vec<Device>,
    apps: Option<Result<winget::Scan, String>>,
    open_now: HashMap<String, Vec<String>>,
    wu: Option<Result<Vec<wu::Item>, String>>,
    devpk: Option<(Vec<DevPkg>, Vec<String>)>,
    dev_tools: Vec<&'static str>,
    nv: HashMap<String, Result<nvidia::Latest, String>>,
    checks: Vec<Check>,
    tools_found: HashMap<&'static str, Option<Found>>,
    scanning: HashSet<&'static str>,
    checked_at: i64,
    jobs: Arc<Mutex<Jobs>>,
    cancel: Arc<AtomicBool>,
    was_running: bool,
    batch_kinds: HashSet<&'static str>,
    review: Option<Review>,
    history: Vec<history::Entry>,
    rx: mpsc::Receiver<Msg>,
    tx: mpsc::Sender<Msg>,
    admin: bool,
    flash: Option<(String, f64)>,
    shot: Option<ShotCfg>,
    frames: u32,
    up: Arc<Mutex<update::Status>>,
    auto_update: bool,
    guard_on: bool,
    skipped: HashSet<String>,
    /// Running inside MasterSuite: the suite updates itself (and so this).
    embedded: bool,
    ask: Option<SuiteAsk>,
}

enum A {
    Nav(Page),
    Refresh,
    ReviewSafe(Option<Page>),
    ReviewOne(String),
    ReviewToggle(String),
    ReviewAll(bool),
    ReviewAck,
    ReviewGo,
    CloseReview,
    Hold(String, bool),
    Skip(String),
    InstallTool(&'static str),
    OpenTool(&'static str),
    Open(String),
    Stop,
    CloseProgress,
    CheckUpdate,
    RestartUpdate,
    SetAuto(bool),
    SetGuard(bool),
}

fn bgr(c: Color32) -> u32 {
    (c.b() as u32) << 16 | (c.g() as u32) << 8 | c.r() as u32
}


const SETTINGS_GUARD: &str = "block_restarts";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shot: Option<ShotCfg>, updated: bool) -> App {
        Self::build(&cc.egui_ctx, shot, updated, false)
    }
    /// UpdateMaster inside MasterSuite's tab: no self-update (the suite updates itself and all its tools).
    pub fn new_embedded(ctx: &egui::Context) -> App {
        Self::build(ctx, None, false, true)
    }
    fn build(ctx: &egui::Context, shot: Option<ShotCfg>, updated: bool, embedded: bool) -> App {
        install_fonts(ctx);
        apply_style(ctx);
        let (tx, rx) = mpsc::channel();
        let mut a = App {
            page: Page::Overview,
            pc: None,
            gpus: Vec::new(),
            devs: Vec::new(),
            apps: None,
            open_now: HashMap::new(),
            wu: None,
            devpk: None,
            dev_tools: Vec::new(),
            nv: HashMap::new(),
            checks: Vec::new(),
            tools_found: HashMap::new(),
            scanning: HashSet::new(),
            checked_at: 0,
            jobs: Arc::new(Mutex::new(Jobs::default())),
            cancel: Arc::new(AtomicBool::new(false)),
            was_running: false,
            batch_kinds: HashSet::new(),
            review: None,
            history: history::load(),
            rx,
            tx,
            admin: win::is_admin(),
            flash: None,
            shot,
            frames: 0,
            up: Arc::new(Mutex::new(update::Status::Idle)),
            auto_update: update::auto_update(),
            guard_on: update::setting(SETTINGS_GUARD).map_or(true, |v| v != "0"),
            embedded,
            ask: None,
            skipped: update::setting("skipped").unwrap_or_default().split('|').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect(),
        };
        a.refresh(&["basics", "apps", "wu", "dev"]);
        if a.shot.is_none() && a.auto_update && !a.embedded {
            a.check_update();
        }
        if updated {
            a.flash = Some((format!("Updated to UpdateMaster {}", update::VERSION), 0.0));
        }
        a
    }

    fn busy(&self) -> bool {
        self.jobs.lock().map(|j| j.running).unwrap_or(false)
    }

    fn refresh(&mut self, parts: &[&'static str]) {
        for &p in parts {
            if self.scanning.contains(p) {
                continue;
            }
            self.scanning.insert(p);
            let tx = self.tx.clone();
            match p {
                "basics" => {
                    let winget_ok = winget::available();
                    std::thread::spawn(move || {
                        let pc = sys::pc();
                        let gpus = sys::gpus();
                        let devs = devices::present();
                        let _ = tx.send(Msg::Basics(pc.clone(), gpus.clone(), devs.clone()));
                        let checks = health::run(&pc, &gpus, &devs, winget_ok);
                        let _ = tx.send(Msg::Health(checks));
                        for g in gpus.iter().filter(|g| g.vendor == "NVIDIA") {
                            let r = nvidia::latest(&g.name, pc.build >= 22000);
                            let _ = tx.send(Msg::Nv(g.name.clone(), r));
                        }
                    });
                }
                "apps" => {
                    std::thread::spawn(move || {
                        let r = winget::scan();
                        let mut open = HashMap::new();
                        if let Ok(s) = &r {
                            let procs = sys::process_paths();
                            for p in &s.updates {
                                if let Some(dir) = sys::install_dir_of(&p.name) {
                                    let running = sys::running_from(&dir, &procs);
                                    if !running.is_empty() {
                                        open.insert(p.key(), running);
                                    }
                                }
                            }
                        }
                        let _ = tx.send(Msg::Apps(r, open));
                    });
                }
                "wu" => {
                    std::thread::spawn(move || {
                        let r = std::panic::catch_unwind(wu::scan).unwrap_or_else(|_| Err("Windows Update stopped unexpectedly".into()));
                        let _ = tx.send(Msg::Wu(r));
                    });
                }
                "dev" => {
                    std::thread::spawn(move || {
                        let tools = dev::tools_present();
                        let (v, e) = dev::scan();
                        let _ = tx.send(Msg::Dev(v, e, tools));
                    });
                }
                _ => {
                    self.scanning.remove(p);
                }
            }
        }
    }

    fn recompute_tools(&mut self) {
        let installed: Vec<(String, String)> = match &self.apps {
            Some(Ok(s)) => s.installed.iter().map(|p| (p.name.clone(), p.id.clone())).collect(),
            _ => Vec::new(),
        };
        self.tools_found = catalog::TOOLS.iter().map(|t| (t.id, catalog::find(t, &installed))).collect();
    }

    fn check_update(&self) {
        let up = self.up.clone();
        std::thread::spawn(move || update::check_and_download(&|s| *up.lock().unwrap_or_else(|e| e.into_inner()) = s));
    }
    fn up_status(&self) -> update::Status {
        self.up.lock().map(|s| s.clone()).unwrap_or(update::Status::Idle)
    }

    fn vendor_app_present(&self, vendor: &str) -> bool {
        let id = match vendor {
            "NVIDIA" => "nvidia_app",
            "AMD" => "amd",
            "Intel" => "intel_dsa",
            _ => return false,
        };
        matches!(self.tools_found.get(id), Some(Some(_)))
    }

    /// Every update UpdateMaster can install right now.
    fn updates(&self) -> Vec<Upd> {
        let mut v = Vec::new();
        if let Some(Ok(s)) = &self.apps {
            for p in s.updates.iter().filter(|p| !p.held && winget::self_updating(&p.id).is_none()) {
                let open = self.open_now.get(&p.key());
                let warn = if let Some(c) = winget::caution(&p.id) {
                    Some(c.to_string())
                } else if p.unsure() {
                    Some("winget can't read the installed version, so it can't confirm this is newer. Update it only if you know it's out of date.".into())
                } else if winget::odd_jump(&p.version, &p.available) {
                    Some(format!("The version numbers look unusual ({} to {}). Check with the app's own updater first.", p.version, p.available))
                } else if let Some(o) = open {
                    Some(format!("Open right now ({}). Its installer may close it: save your work first, or update it later.", o.join(", ")))
                } else {
                    None
                };
                v.push(Upd {
                    key: p.key(),
                    page: Page::Apps,
                    title: p.name.clone(),
                    sub: format!("{}  ·  {}", p.id, if p.source == "msstore" { "Microsoft Store" } else { "winget" }),
                    from: p.version.clone(),
                    to: p.available.clone(),
                    warn,
                    serious: None,
                    kind: JobKind::App(p.clone()),
                    admin: false,
                    restart: false,
                });
            }
        }
        if let Some(Ok(items)) = &self.wu {
            for i in items {
                let (page, serious, warn) = match i.kind {
                    wu::Kind::Serious => (Page::Serious, Some(i.why_serious.clone()), None),
                    wu::Kind::Driver => {
                        let gpu_vendor = ["NVIDIA", "AMD", "Intel"].into_iter().find(|v| i.driver_maker.to_uppercase().contains(&v.to_uppercase()) || i.title.to_uppercase().contains(&v.to_uppercase()));
                        let warn = if i.is_display_driver() && gpu_vendor.map_or(false, |v| self.vendor_app_present(v)) {
                            Some(format!("A graphics driver from Windows Update. Your {} app usually has a newer one, and this could replace it with an older version.", gpu_vendor.unwrap_or("graphics")))
                        } else if !i.recommended {
                            Some("Optional: Microsoft only suggests it if you have a problem with this device.".into())
                        } else {
                            None
                        };
                        (Page::Drivers, None, warn)
                    }
                    wu::Kind::Windows => (Page::Windows, None, if i.recommended { None } else { Some("Optional: preview or extra update. Microsoft installs it on its own later if it's needed.".into()) }),
                };
                let mut sub = Vec::new();
                if !i.kb.is_empty() {
                    sub.push(i.kb.clone());
                }
                if !i.driver_class.is_empty() {
                    sub.push(format!("{} driver", i.driver_class));
                }
                // (definition updates report a huge "maximum" size but download a few MB)
                if i.size > 0 && !i.categories.iter().any(|c| c.contains("Definition")) {
                    sub.push(format!("up to {}", win::size_str(i.size)));
                }
                sub.push(if i.recommended { "recommended by Microsoft".into() } else { "optional".into() });
                v.push(Upd {
                    key: i.key(),
                    page,
                    title: i.title.clone(),
                    sub: sub.join("  ·  "),
                    from: String::new(),
                    to: String::new(),
                    warn,
                    serious,
                    kind: JobKind::Wu { id: i.id.clone(), risky: i.kind != wu::Kind::Windows },
                    admin: true,
                    restart: i.reboot != 0,
                });
            }
        }
        if let Some((pk, _)) = &self.devpk {
            for p in pk {
                v.push(Upd {
                    key: p.key(),
                    page: Page::Dev,
                    title: if p.tool == "rustup" { format!("Rust toolchain {}", p.name) } else { p.name.clone() },
                    sub: p.tool_name().into(),
                    from: p.version.clone(),
                    to: p.available.clone(),
                    warn: if p.tool == "rustup" { None } else { Some("A newer package can break a project that needs the older one. Update it if your projects are fine with it.".into()) },
                    serious: None,
                    kind: JobKind::Dev(p.clone()),
                    admin: false,
                    restart: false,
                });
            }
        }
        v.retain(|u| !self.skipped.contains(&format!("{}@{}", u.key, u.to)));
        v
    }

    fn upd(&self, key: &str) -> Option<Upd> {
        self.updates().into_iter().find(|u| u.key == key)
    }

    /// Start installing (a background thread works through the queue one by one).
    fn start(&mut self, ups: Vec<Upd>) {
        if ups.is_empty() || self.busy() {
            return;
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.batch_kinds.clear();
        {
            let mut j = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            j.list.clear();
            j.stop = false;
            j.blocked = 0;
            j.restart = false;
            j.restore = None;
            for u in ups {
                self.batch_kinds.insert(match u.kind {
                    JobKind::App(_) | JobKind::Tool { .. } => "apps",
                    JobKind::Wu { .. } => "wu",
                    JobKind::Dev(_) => "dev",
                });
                j.list.push(Job { key: u.key, title: u.title, from: u.from, to: u.to, kind: u.kind, st: JobSt::Queued, line: String::new() });
            }
            j.running = true;
        }
        self.page = Page::Progress;
        self.review = None;
        let jobs = self.jobs.clone();
        let cancel = self.cancel.clone();
        let guard = self.guard_on;
        std::thread::spawn(move || worker(jobs, cancel, guard));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Basics(pc, gpus, devs) => {
                    self.pc = Some(pc);
                    self.gpus = gpus;
                    self.devs = devs;
                    self.scanning.remove("basics");
                }
                Msg::Health(c) => self.checks = c,
                Msg::Apps(r, open) => {
                    self.apps = Some(r);
                    self.open_now = open;
                    self.scanning.remove("apps");
                    self.recompute_tools();
                    self.checked_at = sys::epoch_now();
                }
                Msg::Wu(r) => {
                    self.wu = Some(r);
                    self.scanning.remove("wu");
                }
                Msg::Dev(v, e, t) => {
                    self.devpk = Some((v, e));
                    self.dev_tools = t;
                    self.scanning.remove("dev");
                }
                Msg::Nv(name, r) => {
                    self.nv.insert(name, r);
                }
                Msg::Flash(s) => self.flash = Some((s, 0.0)),
            }
        }
        if self.tools_found.is_empty() && self.pc.is_some() && self.apps.is_some() {
            self.recompute_tools();
        }
        let running = self.busy();
        if self.was_running && !running {
            // batch finished: look again at what it touched
            self.history = history::load();
            let kinds: Vec<&'static str> = self.batch_kinds.iter().copied().collect();
            let mut parts = kinds;
            parts.push("basics");
            self.refresh(&parts);
        }
        self.was_running = running;
        if !self.scanning.is_empty() || running {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    fn open_review(&mut self, keys: Vec<String>, serious: bool) {
        let ups = self.updates();
        let keys: Vec<String> = keys.into_iter().filter(|k| ups.iter().any(|u| &u.key == k)).collect();
        if keys.is_empty() {
            return;
        }
        let on: HashSet<String> = keys.iter().filter(|k| ups.iter().any(|u| &u.key == *k && (u.safe() || keys.len() == 1 && u.serious.is_none()))).cloned().collect();
        self.review = Some(Review { keys, on, serious, ack: false });
    }

    fn act(&mut self, acts: Vec<A>) {
        for a in acts {
            match a {
                A::Nav(p) => {
                    self.page = p;
                    self.review = None;
                    if p == Page::History {
                        self.history = history::load();
                    }
                }
                A::Refresh => self.refresh(&["basics", "apps", "wu", "dev"]),
                A::ReviewSafe(page) => {
                    let keys: Vec<String> = self.updates().into_iter().filter(|u| u.serious.is_none() && page.map_or(u.page != Page::Dev, |p| u.page == p)).map(|u| u.key).collect();
                    self.open_review(keys, false);
                }
                A::ReviewOne(k) => {
                    let serious = self.upd(&k).map_or(false, |u| u.serious.is_some());
                    self.open_review(vec![k], serious);
                }
                A::ReviewToggle(k) => {
                    if let Some(r) = &mut self.review {
                        if !r.on.remove(&k) {
                            r.on.insert(k);
                        }
                    }
                }
                A::ReviewAll(on) => {
                    if let Some(r) = &mut self.review {
                        r.on = if on { r.keys.iter().cloned().collect() } else { HashSet::new() };
                    }
                }
                A::ReviewAck => {
                    if let Some(r) = &mut self.review {
                        r.ack = !r.ack;
                    }
                }
                A::ReviewGo => {
                    if let Some(r) = self.review.take() {
                        let ups: Vec<Upd> = self.updates().into_iter().filter(|u| r.on.contains(&u.key)).collect();
                        if r.serious && (ups.len() != 1 || !r.ack) {
                            self.review = Some(r);
                            continue;
                        }
                        self.start(ups);
                    }
                }
                A::CloseReview => self.review = None,
                A::Hold(id, hold) => {
                    let tx = self.tx.clone();
                    let name = id.clone();
                    self.flash = Some((format!("{} {}…", if hold { "Holding" } else { "Releasing" }, name), 0.0));
                    std::thread::spawn(move || {
                        let r = winget::set_hold(&id, hold);
                        let _ = tx.send(Msg::Flash(match r {
                            Ok(()) => format!("{name} {}", if hold { "is held: it won't be updated" } else { "can be updated again" }),
                            Err(e) => format!("{name}: {e}"),
                        }));
                    });
                    self.apps = None;
                    self.refresh(&["apps"]);
                }
                A::Skip(k) => {
                    if let Some(u) = self.upd(&k) {
                        self.skipped.insert(format!("{}@{}", u.key, u.to));
                        update::set_setting("skipped", &self.skipped.iter().cloned().collect::<Vec<_>>().join("|"));
                        self.flash = Some((format!("Skipping this version of {}", u.title), 0.0));
                    }
                }
                A::InstallTool(id) => {
                    if let Some(t) = catalog::tool(id) {
                        if let Some((wid, src)) = t.winget {
                            let u = Upd {
                                key: format!("tool:{id}"),
                                page: Page::Devices,
                                title: format!("Install {}", t.name),
                                sub: String::new(),
                                from: String::new(),
                                to: String::new(),
                                warn: None,
                                serious: None,
                                kind: JobKind::Tool { id: wid.into(), source: src.into() },
                                admin: false,
                                restart: false,
                            };
                            self.start(vec![u]);
                        } else {
                            sys::open(t.url);
                        }
                    }
                }
                A::OpenTool(id) => {
                    if let Some(t) = catalog::tool(id) {
                        let f = self.tools_found.get(id).cloned().flatten();
                        if !catalog::open(t, f.as_ref()) {
                            self.flash = Some((format!("Windows couldn't open {}", t.name), 0.0));
                        }
                    }
                }
                A::Open(target) => {
                    if let Some(p) = target.strip_prefix("page:") {
                        self.page = match p {
                            "drivers" => Page::Drivers,
                            "serious" => Page::Serious,
                            _ => Page::Overview,
                        };
                    } else {
                        sys::open(&target);
                    }
                }
                A::Stop => {
                    if let Ok(mut j) = self.jobs.lock() {
                        j.stop = true;
                    }
                }
                A::CloseProgress => self.page = Page::Overview,
                A::CheckUpdate => self.check_update(),
                A::RestartUpdate => {
                    let args: Vec<String> = std::env::args().collect();
                    if !self.busy() && update::apply_and_restart(&args) {
                        std::process::exit(0);
                    }
                }
                A::SetAuto(on) => {
                    self.auto_update = on;
                    update::set_auto_update(on);
                }
                A::SetGuard(on) => {
                    self.guard_on = on;
                    update::set_setting(SETTINGS_GUARD, if on { "1" } else { "0" });
                }
            }
        }
    }
}

// ---------- the worker ----------
fn set_job(jobs: &Arc<Mutex<Jobs>>, i: usize, f: impl FnOnce(&mut Job)) {
    if let Ok(mut j) = jobs.lock() {
        if let Some(job) = j.list.get_mut(i) {
            f(job);
        }
    }
}

pub fn worker(jobs: Arc<Mutex<Jobs>>, cancel: Arc<AtomicBool>, guard: bool) {
    // block restarts installers try to schedule, for as long as we're installing
    let gj = jobs.clone();
    let guard_thread = std::thread::spawn(move || {
        sys::enable_shutdown_privilege();
        loop {
            let running = gj.lock().map(|j| j.running).unwrap_or(false);
            if guard && sys::abort_restart() {
                if let Ok(mut j) = gj.lock() {
                    j.blocked += 1;
                    j.restart = true;
                }
            }
            if !running {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
    });
    loop {
        let next = {
            let mut j = jobs.lock().unwrap_or_else(|e| e.into_inner());
            if j.stop {
                for job in j.list.iter_mut().filter(|x| x.st == JobSt::Queued) {
                    job.st = JobSt::Skipped;
                }
            }
            j.list.iter().position(|x| x.st == JobSt::Queued)
        };
        let Some(i) = next else { break };
        let kind = jobs.lock().map(|j| j.list[i].kind.clone()).unwrap_or(JobKind::Tool { id: String::new(), source: String::new() });
        if let JobKind::Wu { .. } = kind {
            run_wu_batch(&jobs);
            continue;
        }
        set_job(&jobs, i, |j| j.st = JobSt::Running);
        let ji = jobs.clone();
        let mut on_line = |l: &str| set_job(&ji, i, |j| j.line = l.chars().take(200).collect());
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &kind {
            JobKind::App(p) => winget::upgrade(p, &mut on_line, &cancel),
            JobKind::Tool { id, source } => winget::install(id, source, &mut on_line, &cancel),
            JobKind::Dev(p) => dev::update(p, &mut on_line, &cancel),
            JobKind::Wu { .. } => Ok(None),
        }))
        .unwrap_or_else(|_| Err("stopped by an unexpected problem".into()));
        let (title, from, to) = jobs.lock().map(|j| (j.list[i].title.clone(), j.list[i].from.clone(), j.list[i].to.clone())).unwrap_or_default();
        match &r {
            Ok(note) => history::add(true, &title, &from, &to, note.as_deref().unwrap_or("")),
            Err(e) => history::add(false, &title, &from, &to, e),
        }
        let restart = matches!(&r, Ok(Some(n)) if n.contains("restart"));
        set_job(&jobs, i, |j| {
            j.st = match r {
                Ok(n) => JobSt::Done(n),
                Err(e) => JobSt::Failed(e),
            };
            j.line.clear();
        });
        if restart {
            if let Ok(mut j) = jobs.lock() {
                j.restart = true;
            }
        }
    }
    if let Ok(mut j) = jobs.lock() {
        j.running = false;
    }
    let _ = guard_thread.join();
}

/// Windows updates go together, so Windows asks for permission once: a second copy of UpdateMaster runs as
/// administrator and installs them one at a time, writing its progress to a file this copy reads.
fn run_wu_batch(jobs: &Arc<Mutex<Jobs>>) {
    let picks: Vec<(usize, String, bool)> = jobs
        .lock()
        .map(|j| j.list.iter().enumerate().filter_map(|(i, x)| match &x.kind { JobKind::Wu { id, risky } if x.st == JobSt::Queued => Some((i, id.clone(), *risky)), _ => None }).collect())
        .unwrap_or_default();
    if picks.is_empty() {
        return;
    }
    let restore = picks.iter().any(|p| p.2);
    for p in &picks {
        set_job(jobs, p.0, |j| {
            j.st = JobSt::Running;
            j.line = "waiting for Windows' permission prompt…".into();
        });
    }
    let index_of = |id: &str| picks.iter().find(|p| p.1 == id).map(|p| p.0);
    let mut current: Option<usize> = None;
    let mut handle = |line: &str, current: &mut Option<usize>| {
        let mut it = line.splitn(2, ' ');
        let tag = it.next().unwrap_or("");
        let rest = it.next().unwrap_or("").to_string();
        match tag {
            "STEP" => {
                let n: usize = rest.split(' ').next().and_then(|x| x.parse().ok()).unwrap_or(0);
                *current = picks.get(n.saturating_sub(1)).map(|p| p.0);
                if let Some(i) = *current {
                    set_job(jobs, i, |j| j.line = "starting…".into());
                }
                for p in picks.iter().skip(n) {
                    set_job(jobs, p.0, |j| j.line = "queued".into());
                }
            }
            "NOTE" => {
                if let Some(i) = *current {
                    set_job(jobs, i, |j| j.line = rest.clone());
                }
            }
            "OK" | "FAIL" => {
                let (id, msg) = rest.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((rest.clone(), String::new()));
                if let Some(i) = index_of(&id) {
                    let (title,) = jobs.lock().map(|j| (j.list[i].title.clone(),)).unwrap_or_default();
                    history::add(tag == "OK", &title, "", "", &msg);
                    set_job(jobs, i, |j| {
                        j.st = if tag == "OK" { JobSt::Done(if msg.is_empty() { None } else { Some(msg.clone()) }) } else { JobSt::Failed(msg.clone()) };
                        j.line.clear();
                    });
                }
            }
            "RESTART" => {
                if let Ok(mut j) = jobs.lock() {
                    j.restart = true;
                }
            }
            "RESTORE" => {
                if let Ok(mut j) = jobs.lock() {
                    j.restore = Some(if rest.starts_with("ok") { Ok(()) } else { Err(rest.trim_start_matches("fail").trim().to_string()) });
                }
            }
            _ => {}
        }
    };
    let ids: Vec<String> = picks.iter().map(|p| p.1.clone()).collect();
    if win::is_admin() {
        if restore {
            let r = sys::restore_point("Before UpdateMaster driver / firmware updates");
            handle(&format!("RESTORE {}", match &r { Ok(()) => "ok".to_string(), Err(e) => format!("fail {e}") }), &mut current);
        }
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wu::install(&ids, &mut |l| handle(l, &mut current)))).unwrap_or_else(|_| Err("stopped unexpectedly".into()));
        if let Err(e) = r {
            for p in &picks {
                set_job(jobs, p.0, |j| {
                    if j.st == JobSt::Running {
                        j.st = JobSt::Failed(e.clone());
                    }
                });
            }
        }
    } else {
        let dir = format!("{}\\UpdateMaster", std::env::var("LOCALAPPDATA").unwrap_or_default());
        let _ = std::fs::create_dir_all(&dir);
        let job_file = format!("{dir}\\wu-job.txt");
        let out_file = format!("{job_file}.out");
        let _ = std::fs::remove_file(&out_file);
        let mut body = String::new();
        if restore {
            body.push_str("RESTORE\n");
        }
        for id in &ids {
            body.push_str(id);
            body.push('\n');
        }
        let _ = std::fs::write(&job_file, body);
        let mut seen = 0usize;
        let mut read_new = |current: &mut Option<usize>, handle: &mut dyn FnMut(&str, &mut Option<usize>)| {
            let txt = std::fs::read_to_string(&out_file).unwrap_or_default();
            let lines: Vec<&str> = txt.lines().collect();
            // only whole lines (the last one may still be being written)
            let complete = if txt.ends_with('\n') { lines.len() } else { lines.len().saturating_sub(1) };
            for l in lines.iter().take(complete).skip(seen) {
                handle(l, current);
            }
            seen = seen.max(complete);
        };
        let r = sys::run_elevated(&format!("--wu-install \"{job_file}\""), &mut || read_new(&mut current, &mut handle));
        read_new(&mut current, &mut handle);
        if let Err(e) = r {
            for p in &picks {
                set_job(jobs, p.0, |j| {
                    if j.st == JobSt::Running {
                        j.st = JobSt::Failed(e.clone());
                        j.line.clear();
                    }
                });
            }
        }
        let _ = std::fs::remove_file(&job_file);
    }
    for p in &picks {
        set_job(jobs, p.0, |j| {
            if j.st == JobSt::Running {
                j.st = JobSt::Failed("didn't finish".into());
                j.line.clear();
            }
        });
    }
}

// ---------- widgets ----------
#[derive(Clone, Copy, PartialEq)]
enum B {
    Primary,
    Ghost,
    Chip(bool),
    Danger,
}

fn button(ui: &mut Ui, label: &str, icon: Option<&str>, kind: B, enabled: bool) -> egui::Response {
    let font = if matches!(kind, B::Chip(_)) { fsb(12.5) } else { fsb(14.0) };
    let h = if matches!(kind, B::Chip(_)) { 30.0 } else { 40.0 };
    let iw = if icon.is_some() { 22.0 } else { 0.0 };
    let pad = if matches!(kind, B::Chip(_)) { 26.0 } else { 36.0 };
    let w = text_w(ui, label, font.clone()) + iw + pad;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), if enabled { Sense::click() } else { Sense::hover() });
    paint_button(ui, r, label, icon, kind, enabled, enabled && resp.hovered(), font, pad);
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_button(ui: &Ui, r: Rect, label: &str, icon: Option<&str>, kind: B, enabled: bool, hov: bool, font: egui::FontId, pad: f32) {
    let p = ui.painter();
    let h = r.height();
    let rr = Rounding::same(h / 2.0);
    let (bg, fg, stroke) = match kind {
        B::Primary => {
            if enabled {
                p.rect_filled(r.expand(if hov { 5.0 } else { 3.0 }), Rounding::same(h / 2.0 + 4.0), alpha(ACCENT, if hov { 0.22 } else { 0.12 }));
            }
            (if enabled { if hov { mix(ACCENT, Color32::WHITE, 0.15) } else { ACCENT } } else { alpha(ACCENT, 0.25) }, if enabled { ON_ACCENT } else { alpha(ON_ACCENT, 0.7) }, Stroke::NONE)
        }
        B::Danger => (if !enabled { alpha(DANGER, 0.25) } else if hov { mix(DANGER, Color32::WHITE, 0.12) } else { DANGER }, Color32::from_rgb(40, 6, 6), Stroke::NONE),
        B::Ghost => (if hov { CARD_HI } else { CARD }, if enabled { TEXT } else { DIM }, Stroke::new(1.0, if hov { alpha(ACCENT, 0.6) } else { LINE })),
        B::Chip(on) => {
            if on {
                (alpha(ACCENT, 0.16), ACCENT, Stroke::new(1.0, alpha(ACCENT, 0.55)))
            } else {
                (if hov { CARD_HI } else { Color32::TRANSPARENT }, if hov { TEXT } else { SUB }, Stroke::new(1.0, if hov { LINE } else { alpha(LINE, 0.7) }))
            }
        }
    };
    p.rect_filled(r, rr, bg);
    if stroke.width > 0.0 {
        p.rect_stroke(r, rr, stroke);
    }
    let mut x = r.left() + pad / 2.0;
    if let Some(ic) = icon {
        p.text(Pos2::new(x + 8.0, r.center().y + 1.0), Align2::CENTER_CENTER, ic, ficon(if matches!(kind, B::Chip(_)) { 12.0 } else { 14.0 }), fg);
        x += 22.0;
    }
    p.text(Pos2::new(x, r.center().y), Align2::LEFT_CENTER, label, font, fg);
}

/// A button drawn at a fixed spot, right edge at `right` (placing a normal widget would move the layout cursor).
fn button_at(ui: &mut Ui, right: Pos2, id: egui::Id, label: &str, icon: Option<&str>, kind: B, enabled: bool) -> (bool, Rect) {
    let font = fsb(13.5);
    let h = 36.0;
    let iw = if icon.is_some() { 22.0 } else { 0.0 };
    let w = text_w(ui, label, font.clone()) + iw + 32.0;
    let r = Rect::from_min_size(Pos2::new(right.x - w, right.y - h / 2.0), Vec2::new(w, h));
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    let hov = enabled && resp.hovered();
    paint_button(ui, r, label, icon, kind, enabled, hov, font, 32.0);
    let clicked = enabled && resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
    (clicked, r)
}

fn card(ui: &mut Ui, fill: Color32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::none().fill(fill).rounding(Rounding::same(16.0)).stroke(Stroke::new(1.0, LINE)).inner_margin(egui::Margin::same(20.0)).show(ui, add);
}

fn icon_label(ui: &mut Ui, icon: &str, col: Color32, text: egui::RichText) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(egui::RichText::new(icon).font(ficon(13.0)).color(col));
        ui.label(text);
    });
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", n, if n == 1 { one } else { many })
}

fn page_header(ui: &mut Ui, title: &str, icon: &str, sub: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(icon).font(ficon(22.0)).color(ACCENT));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title).font(fb(26.0)).color(TEXT));
    });
    ui.add_space(2.0);
    ui.label(egui::RichText::new(sub).font(f(13.5)).color(SUB));
    ui.add_space(10.0);
}

fn page_frame(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::none().inner_margin(egui::Margin { left: 32.0, right: 26.0, top: 26.0, bottom: 10.0 }).show(ui, add);
}

fn empty_note(ui: &mut Ui, icon: &str, text: &str) {
    ui.add_space(30.0);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(icon).font(ficon(34.0)).color(alpha(ACCENT, 0.6)));
        ui.add_space(6.0);
        ui.label(egui::RichText::new(text).font(fsb(15.0)).color(SUB));
    });
    ui.add_space(20.0);
}

fn section(ui: &mut Ui, t: &str) {
    ui.add_space(10.0);
    ui.label(egui::RichText::new(t).font(fsb(11.0)).color(MUTED));
    ui.add_space(4.0);
}

fn lvl_style(l: Lvl) -> (&'static str, Color32) {
    match l {
        Lvl::Bad => ("\u{EA39}", DANGER),
        Lvl::Warn => ("\u{E7BA}", OPT),
        Lvl::Info => ("\u{E946}", REVIEW),
        Lvl::Good => ("\u{E73E}", SAFE),
    }
}

// ---------- frame ----------
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames += 1;
        if self.frames == 2 || self.frames == 30 {
            win::style_own_window(bgr(PANEL), bgr(TEXT));
        }
        self.poll(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && self.busy() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose); // never walk away from a running installer
            self.flash = Some(("Please wait: an update is installing. Use \"Stop after this one\" to finish sooner.".into(), 0.0));
        }
        let mut acts: Vec<A> = Vec::new();
        egui::SidePanel::left("nav").exact_width(258.0).resizable(false).frame(egui::Frame::none().fill(PANEL)).show(ctx, |ui| nav(ui, self, &mut acts));
        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG)).show(ctx, |ui| {
            let full = ui.max_rect();
            dot_grid(ui.painter(), full);
            grad_rect(ui.painter(), Rect::from_min_size(full.min, Vec2::new(full.width(), 2.0)), alpha(ACCENT, 0.7), alpha(ACCENT2, 0.7), true);
            if self.review.is_some() {
                review_page(ui, self, &mut acts);
            } else {
                match self.page {
                    Page::Overview => overview(ui, self, &mut acts),
                    Page::Apps => apps_page(ui, self, &mut acts),
                    Page::Windows => wu_page(ui, self, Page::Windows, &mut acts),
                    Page::Drivers => drivers_page(ui, self, &mut acts),
                    Page::Devices => devices_page(ui, self, &mut acts),
                    Page::Serious => serious_page(ui, self, &mut acts),
                    Page::Dev => dev_page(ui, self, &mut acts),
                    Page::Health => health_page(ui, self, &mut acts),
                    Page::History => history_page(ui, self),
                    Page::Settings => settings_page(ui, self, &mut acts),
                    Page::Progress => progress_page(ui, self, &mut acts),
                }
            }
            if let Some((msg, t)) = &mut self.flash {
                let now = ui.input(|i| i.time);
                if *t == 0.0 {
                    *t = now.max(0.001);
                }
                if now - *t < 3.5 {
                    let r = Rect::from_center_size(Pos2::new(full.center().x, full.bottom() - 40.0), Vec2::new(text_w(ui, msg, fsb(14.0)) + 40.0, 40.0));
                    ui.painter().rect_filled(r, Rounding::same(20.0), CARD_HI);
                    ui.painter().rect_stroke(r, Rounding::same(20.0), Stroke::new(1.0, alpha(ACCENT, 0.6)));
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, msg.as_str(), fsb(14.0), TEXT);
                    ui.ctx().request_repaint();
                }
            }
        });
        self.act(acts);
        self.shot_step(ctx);
    }
}

impl App {
    fn shot_step(&mut self, ctx: &egui::Context) {
        let Some(s) = &mut self.shot else { return };
        let ready = !self.scanning.contains("apps") && !self.scanning.contains("wu") && !self.scanning.contains("basics") && !self.scanning.contains("dev");
        if !ready && s.frames == 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            return;
        }
        if s.frames == 0 {
            if s.demo {
                self.devs = demo_devices();
                if let Some(pc) = &mut self.pc {
                    pc.model = "Gaming Laptop 17".into();
                }
            }
            self.page = s.page;
            if s.review {
                self.act(vec![A::ReviewSafe(None)]);
            }
        }
        let s = self.shot.as_mut().expect("shot");
        s.frames += 1;
        if s.frames == 14 && !s.sent {
            s.sent = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        let file = s.file.clone();
        let mut done = false;
        ctx.input(|i| {
            for e in &i.raw.events {
                if let egui::Event::Screenshot { image, .. } = e {
                    let _ = save_png(&file, image.size[0] as u32, image.size[1] as u32, image.as_raw());
                    done = true;
                }
            }
        });
        if done {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

fn demo_devices() -> Vec<Device> {
    let d = |name: &str, class: &str, vid: u16, pid: u16| Device { name: name.into(), class: class.into(), vid, pid, hwid: String::new(), problem: 0 };
    vec![
        d("G502 HERO Gaming Mouse", "Mouse", 0x046D, 0xC08B),
        d("K70 RGB PRO Keyboard", "Keyboard", 0x1B1C, 0x1BC4),
        d("Arctis Nova 7 Headset", "AudioEndpoint", 0x1038, 0x2202),
        d("Xbox Wireless Controller", "XnaComposite", 0x045E, 0x0B12),
    ]
}

fn save_png(path: &str, w: u32, h: u32, rgba: &[u8]) -> Option<()> {
    let f = std::fs::File::create(path).ok()?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().ok()?;
    wr.write_image_data(rgba).ok()?;
    Some(())
}

// ---------- navigation ----------
fn count_on(app: &App, page: Page) -> (usize, usize) {
    let ups = app.updates();
    let on: Vec<&Upd> = ups.iter().filter(|u| u.page == page).collect();
    (on.len(), on.iter().filter(|u| u.safe()).count())
}

fn nav(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    let full = ui.max_rect();
    let p = ui.painter().clone();
    p.line_segment([full.right_top(), full.right_bottom()], Stroke::new(1.0, LINE));
    let lc = Pos2::new(full.left() + 40.0, full.top() + 44.0);
    glow(&p, lc, 34.0, ACCENT, 1.0);
    ring(&p, lc, 15.0, 3.5, 0.75, ACCENT, alpha(ACCENT2, 0.35));
    p.text(lc + Vec2::new(0.0, 1.0), Align2::CENTER_CENTER, "\u{E74A}", ficon(11.0), TEXT);
    p.text(Pos2::new(full.left() + 66.0, full.top() + 34.0), Align2::LEFT_CENTER, "UpdateMaster", fb(20.0), TEXT);
    p.text(Pos2::new(full.left() + 67.0, full.top() + 56.0), Align2::LEFT_CENTER, format!("KEEPS YOUR PC UP TO DATE  ·  {}", update::VERSION), fsb(9.5), alpha(ACCENT, 0.9));

    let scan_or = |part: &str, n: usize, word: (&str, &str)| -> String {
        if app.scanning.contains(part) {
            "Checking…".into()
        } else if n == 0 {
            "Up to date".into()
        } else {
            plural(n, word.0, word.1)
        }
    };
    let (apps_n, _) = count_on(app, Page::Apps);
    let (win_n, _) = count_on(app, Page::Windows);
    let (drv_n, _) = count_on(app, Page::Drivers);
    let nv_new = app.gpus.iter().filter(|g| g.vendor == "NVIDIA").any(|g| matches!(app.nv.get(&g.name), Some(Ok(l)) if g.nvidia_version().map_or(false, |v| nvidia::newer(&l.version, &v))));
    let (ser_n, _) = count_on(app, Page::Serious);
    let (dev_n, _) = count_on(app, Page::Dev);
    let missing = devices_missing_tools(app).len();
    let issues = app.checks.iter().filter(|c| c.lvl <= Lvl::Warn).count();
    let mut entries: Vec<(Page, String, &str, String)> = vec![(Page::Overview, "Overview".into(), "\u{E80F}", if app.pc.is_none() { "Checking your PC…".into() } else { "Summary".into() })];
    if app.busy() || app.jobs.lock().map(|j| !j.list.is_empty()).unwrap_or(false) {
        let (done, total) = app.jobs.lock().map(|j| (j.list.iter().filter(|x| !matches!(x.st, JobSt::Queued | JobSt::Running)).count(), j.list.len())).unwrap_or((0, 0));
        entries.push((Page::Progress, if app.busy() { "Installing".into() } else { "Last install".into() }, "\u{E896}", format!("{done} of {total} done")));
    }
    entries.push((Page::Apps, "Apps".into(), "\u{E71D}", scan_or("apps", apps_n, ("update", "updates"))));
    entries.push((Page::Windows, "Windows".into(), "\u{E770}", scan_or("wu", win_n, ("update", "updates"))));
    entries.push((Page::Drivers, "Drivers".into(), "\u{E964}", if nv_new && drv_n == 0 { "New graphics driver".into() } else { scan_or("wu", drv_n + nv_new as usize, ("update", "updates")) }));
    entries.push((Page::Devices, "Devices & helper apps".into(), "\u{E962}", if app.pc.is_none() { "Checking…".into() } else if missing > 0 { plural(missing, "app missing", "apps missing") } else { "All set".into() }));
    entries.push((Page::Serious, "BIOS & firmware".into(), "\u{E9F9}", if ser_n > 0 { plural(ser_n, "serious update", "serious updates") } else { "Nothing waiting".into() }));
    if !app.dev_tools.is_empty() {
        entries.push((Page::Dev, "Programmer tools".into(), "\u{E943}", scan_or("dev", dev_n, ("update", "updates"))));
    }
    entries.push((Page::Health, "PC health".into(), "\u{E95E}", if app.checks.is_empty() { "Checking…".into() } else if issues == 0 { "Healthy".into() } else { plural(issues, "thing to look at", "things to look at") }));
    entries.push((Page::History, "History".into(), "\u{E81C}", if app.history.is_empty() { "Nothing yet".into() } else { plural(app.history.len(), "update", "updates") }));
    entries.push((
        Page::Settings,
        "Settings".into(),
        "\u{E713}",
        match app.up_status() {
            update::Status::Ready(v) => format!("Update {v} ready"),
            _ => format!("Version {}", update::VERSION),
        },
    ));
    let mut y = full.top() + 92.0;
    let row_h = 48.0;
    for (pg, title, icon, sub) in entries {
        let r = Rect::from_min_size(Pos2::new(full.left() + 12.0, y), Vec2::new(full.width() - 24.0, row_h));
        let resp = ui.interact(r, ui.id().with(("nav", title.as_str())), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let on = app.page == pg && app.review.is_none();
        if on {
            p.rect_filled(r, Rounding::same(12.0), alpha(ACCENT, 0.10));
            p.rect_filled(Rect::from_min_size(Pos2::new(r.left(), r.top() + 12.0), Vec2::new(3.0, 24.0)), Rounding::same(2.0), ACCENT);
        } else if resp.hovered() {
            p.rect_filled(r, Rounding::same(12.0), CARD);
        }
        let col = if on { ACCENT } else { MUTED };
        p.text(Pos2::new(r.left() + 24.0, r.center().y + 1.0), Align2::CENTER_CENTER, icon, ficon(16.0), col);
        p.text(Pos2::new(r.left() + 46.0, r.top() + 15.0), Align2::LEFT_CENTER, &title, fsb(14.0), if on { TEXT } else { SUB });
        let attention = sub.contains("update") && !sub.starts_with("Up to") || sub.contains("missing") || sub.contains("look at") || sub.contains("serious") || sub.starts_with("New");
        p.text(Pos2::new(r.left() + 46.0, r.top() + 33.0), Align2::LEFT_CENTER, &sub, f(11.5), if attention { alpha(ACCENT, 0.95) } else if on { MUTED } else { DIM });
        if resp.clicked() {
            acts.push(A::Nav(pg));
        }
        y += row_h + 2.0;
        if matches!(pg, Page::Overview | Page::Serious | Page::Health) {
            p.line_segment([Pos2::new(r.left() + 10.0, y + 2.0), Pos2::new(r.right() - 10.0, y + 2.0)], Stroke::new(1.0, alpha(LINE, 0.8)));
            y += 6.0;
        }
    }
    let b = Rect::from_min_size(Pos2::new(full.left() + 12.0, full.bottom() - 70.0), Vec2::new(full.width() - 24.0, 56.0));
    p.rect_filled(b, Rounding::same(12.0), CARD);
    let (dot, txt, sub) = if app.admin { (SAFE, "Administrator mode", "Windows won't ask again") } else { (SAFE, "Standard mode", "Windows asks before admin installs") };
    p.circle_filled(Pos2::new(b.left() + 18.0, b.top() + 19.0), 4.0, dot);
    p.text(Pos2::new(b.left() + 30.0, b.top() + 19.0), Align2::LEFT_CENTER, txt, fsb(12.5), TEXT);
    p.text(Pos2::new(b.left() + 30.0, b.top() + 38.0), Align2::LEFT_CENTER, sub, f(11.0), DIM);
}

// ---------- overview ----------
fn overview(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        ui.add_space(30.0);
        egui::Frame::none().inner_margin(egui::Margin::symmetric(36.0, 0.0)).show(ui, |ui| {
            hero(ui, app, acts);
            ui.add_space(20.0);
            if let Some(pc) = &app.pc {
                pc_card(ui, app, pc);
                ui.add_space(20.0);
            }
            tiles(ui, app, acts);
            ui.add_space(20.0);
            card(ui, CARD, |ui| {
                ui.set_width(ui.available_width());
                icon_label(ui, "\u{E83D}", ACCENT, egui::RichText::new("How UpdateMaster keeps your PC safe").font(fsb(15.0)).color(TEXT));
                ui.add_space(6.0);
                for l in [
                    "Installs from official sources only: Windows Update, Microsoft's package catalogue (each download is checked against its fingerprint) and the makers' own apps",
                    "One update at a time, so one problem can't take others with it, and you see every result",
                    "Shows you the list first; anything with a catch starts unticked and says why",
                    "BIOS, firmware and new Windows versions are installed on their own, only when plugged in, after you confirm",
                    "Never flashes firmware itself, never turns off security, never restarts your PC for you",
                ] {
                    icon_label(ui, "\u{E73E}", SAFE, egui::RichText::new(l).font(f(13.5)).color(SUB));
                }
            });
            ui.add_space(30.0);
        });
    });
}

fn hero(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 250.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(r, Rounding::same(22.0), CARD);
    p.rect_stroke(r, Rounding::same(22.0), Stroke::new(1.0, LINE));
    let rc = Pos2::new(r.right() - 150.0, r.center().y);
    let pc = p.with_clip_rect(r.shrink(1.0));
    glow(&pc, rc, 190.0, ACCENT2, 0.8);
    glow(&pc, Pos2::new(r.left() + 40.0, r.top()), 260.0, ACCENT, 0.45);
    let ups = app.updates();
    let safe: Vec<&Upd> = ups.iter().filter(|u| u.safe() && u.page != Page::Dev).collect();
    let other = ups.iter().filter(|u| !u.safe() || u.page == Page::Dev).count();
    let scanning = app.scanning.contains("apps") || app.scanning.contains("wu");
    let busy = app.busy();
    let (kicker, title, sub) = if busy {
        let (done, total) = app.jobs.lock().map(|j| (j.list.iter().filter(|x| !matches!(x.st, JobSt::Queued | JobSt::Running)).count(), j.list.len())).unwrap_or((0, 0));
        ("INSTALLING", format!("Updating: {done} of {total} done"), "You can keep using your PC. Some installers close their own app while they run.".to_string())
    } else if scanning && ups.is_empty() {
        ("CHECKING", "Looking for updates…".to_string(), "Checking your apps, Windows Update, drivers and devices. Nothing is installed without your OK.".to_string())
    } else if safe.is_empty() {
        (
            "UP TO DATE",
            "Everything important is up to date".to_string(),
            if other > 0 { format!("{} more can be looked at on their pages; each says why it isn't automatic.", plural(other, "update", "updates")) } else { "Nothing is waiting. UpdateMaster checks again whenever you open it.".to_string() },
        )
    } else {
        (
            "UPDATES READY",
            format!("{} ready to install", plural(safe.len(), "update", "updates")),
            format!(
                "{}You'll see the list first and can untick anything.{}",
                if other > 0 { format!("{} more need a look first (they start unticked). ", other) } else { String::new() },
                if safe.iter().any(|u| u.admin) && !app.admin { " Windows asks once for its own updates." } else { "" }
            ),
        )
    };
    p.text(Pos2::new(r.left() + 36.0, r.top() + 48.0), Align2::LEFT_CENTER, kicker, fsb(11.0), ACCENT);
    p.text(Pos2::new(r.left() + 36.0, r.top() + 86.0), Align2::LEFT_CENTER, &title, fb(32.0), TEXT);
    let mut job = egui::text::LayoutJob::single_section(sub, egui::TextFormat { font_id: f(14.5), color: SUB, ..Default::default() });
    job.wrap.max_width = (r.width() - 380.0).max(300.0);
    let g = ui.fonts(|f| f.layout_job(job));
    p.galley(Pos2::new(r.left() + 36.0, r.top() + 112.0), g, SUB);
    let t = ui.input(|i| i.time);
    if scanning || busy {
        ring(&p, rc, 78.0, 3.0, 1.0, alpha(LINE, 0.9), Color32::TRANSPARENT);
        spinner_arc(&p, rc, 78.0, 8.0, t, ACCENT);
        let n = if busy { app.jobs.lock().map(|j| j.list.iter().filter(|x| matches!(x.st, JobSt::Queued | JobSt::Running)).count()).unwrap_or(0) } else { ups.len() };
        p.text(rc + Vec2::new(0.0, -8.0), Align2::CENTER_CENTER, format!("{n}"), fb(26.0), TEXT);
        p.text(rc + Vec2::new(0.0, 18.0), Align2::CENTER_CENTER, if busy { "to go" } else { "found so far" }, f(12.0), MUTED);
        ui.ctx().request_repaint();
    } else {
        let col = if safe.is_empty() { SAFE } else { ACCENT };
        ring(&p, rc, 78.0, 10.0, 1.0, col, alpha(LINE, 0.9));
        ring(&p, rc, 60.0, 3.0, 1.0, alpha(ACCENT2, 0.5), Color32::TRANSPARENT);
        if safe.is_empty() {
            p.text(rc, Align2::CENTER_CENTER, "\u{E73E}", ficon(40.0), SAFE);
        } else {
            p.text(rc + Vec2::new(0.0, -8.0), Align2::CENTER_CENTER, format!("{}", safe.len()), fb(30.0), TEXT);
            p.text(rc + Vec2::new(0.0, 20.0), Align2::CENTER_CENTER, "ready", f(12.0), MUTED);
        }
    }
    let br = Rect::from_min_size(Pos2::new(r.left() + 36.0, r.bottom() - 70.0), Vec2::new(r.width() - 360.0, 44.0));
    ui.allocate_ui_at_rect(br, |ui| {
        ui.horizontal(|ui| {
            if busy {
                if button(ui, "See progress", Some("\u{E896}"), B::Primary, true).clicked() {
                    acts.push(A::Nav(Page::Progress));
                }
            } else if button(ui, &format!("Update all  ·  {}", safe.len()), Some("\u{E896}"), B::Primary, !safe.is_empty() || other > 0).clicked() {
                acts.push(A::ReviewSafe(None));
            }
            if button(ui, "Check again", Some("\u{E72C}"), B::Ghost, !scanning && !busy).clicked() {
                acts.push(A::Refresh);
            }
        });
    });
}

fn pc_card(ui: &mut Ui, app: &App, pc: &Pc) {
    ui.label(egui::RichText::new("YOUR PC").font(fsb(11.0)).color(MUTED));
    ui.add_space(4.0);
    let w = ui.available_width();
    let gap = 14.0;
    let cw = (w - gap * 3.0) / 4.0;
    let (area, _) = ui.allocate_exact_size(Vec2::new(w, 108.0), Sense::hover());
    let p = ui.painter().clone();
    let gpu = app.gpus.iter().map(|g| g.name.replace("NVIDIA ", "").replace(" Laptop GPU", "").replace(" Graphics", "")).collect::<Vec<_>>().join(" + ");
    let model = if pc.model.is_empty() || pc.model.to_lowercase().contains("to be filled") { pc.board.clone() } else { pc.model.clone() };
    let checked = if app.checked_at == 0 { "checking now".to_string() } else { format!("checked {}", history::date(app.checked_at)) };
    let cells = [
        ("\u{E770}", "Windows", pc.windows.clone(), format!("build {}", pc.build)),
        ("\u{E7F8}", "PC", format!("{} {}", sys::maker_key(&pc.maker).to_string().replace("", ""), model).trim().to_string(), format!("BIOS {} ({})", pc.bios_version, pc.bios_date)),
        ("\u{E7F4}", "Graphics", if gpu.is_empty() { "—".into() } else { gpu }, plural(app.gpus.len(), "graphics chip", "graphics chips")),
        ("\u{E895}", "Apps", match &app.apps { Some(Ok(s)) => format!("{} installed", s.installed.len()), Some(Err(_)) => "couldn't check".into(), None => "checking…".into() }, checked),
    ];
    for (k, (icon, label, value, sub)) in cells.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(area.left() + k as f32 * (cw + gap), area.top()), Vec2::new(cw, 108.0));
        p.rect_filled(r, Rounding::same(16.0), CARD);
        p.rect_stroke(r, Rounding::same(16.0), Stroke::new(1.0, LINE));
        p.text(Pos2::new(r.left() + 24.0, r.top() + 26.0), Align2::CENTER_CENTER, *icon, ficon(15.0), ACCENT);
        p.text(Pos2::new(r.left() + 44.0, r.top() + 26.0), Align2::LEFT_CENTER, *label, fsb(12.0), MUTED);
        text_line(ui, &p, Pos2::new(r.left() + 18.0, r.top() + 58.0), Align2::LEFT_CENTER, value, fsb(15.0), TEXT, cw - 30.0);
        text_line(ui, &p, Pos2::new(r.left() + 18.0, r.top() + 84.0), Align2::LEFT_CENTER, sub, f(12.0), SUB, cw - 30.0);
    }
}

fn tiles(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    ui.label(egui::RichText::new("WHAT'S KEPT UP TO DATE").font(fsb(11.0)).color(MUTED));
    ui.add_space(4.0);
    let w = ui.available_width();
    let gap = 14.0;
    let tw = (w - gap * 2.0) / 3.0;
    let th = 104.0;
    let n = |pg: Page| count_on(app, pg).0;
    let state = |part: &str, k: usize| -> (String, Color32) {
        if app.scanning.contains(part) {
            ("checking…".into(), MUTED)
        } else if k == 0 {
            ("up to date".into(), SAFE)
        } else {
            (plural(k, "update", "updates"), ACCENT)
        }
    };
    let missing = devices_missing_tools(app).len();
    let issues = app.checks.iter().filter(|c| c.lvl <= Lvl::Warn).count();
    let mut pages: Vec<(Page, &str, &str, String, Color32)> = vec![
        { let (s, c) = state("apps", n(Page::Apps)); (Page::Apps, "Apps", "\u{E71D}", s, c) },
        { let (s, c) = state("wu", n(Page::Windows)); (Page::Windows, "Windows", "\u{E770}", s, c) },
        {
            let nv_new = app.gpus.iter().filter(|g| g.vendor == "NVIDIA").any(|g| matches!(app.nv.get(&g.name), Some(Ok(l)) if g.nvidia_version().map_or(false, |v| nvidia::newer(&l.version, &v))));
            let (s, c) = state("wu", n(Page::Drivers) + nv_new as usize);
            (Page::Drivers, "Drivers", "\u{E964}", if nv_new && n(Page::Drivers) == 0 { "new graphics driver".into() } else { s }, c)
        },
        (Page::Devices, "Devices & helper apps", "\u{E962}", if missing > 0 { plural(missing, "helper app missing", "helper apps missing") } else { "all set".into() }, if missing > 0 { OPT } else { SAFE }),
        { let k = n(Page::Serious); (Page::Serious, "BIOS & firmware", "\u{E9F9}", if k > 0 { plural(k, "serious update", "serious updates") } else { "nothing waiting".into() }, if k > 0 { DANGER } else { SAFE }) },
        (Page::Health, "PC health", "\u{E95E}", if app.checks.is_empty() { "checking…".into() } else if issues == 0 { "healthy".into() } else { plural(issues, "thing to look at", "things to look at") }, if issues == 0 { SAFE } else { OPT }),
    ];
    if !app.dev_tools.is_empty() {
        let (s, c) = state("dev", n(Page::Dev));
        pages.push((Page::Dev, "Programmer tools", "\u{E943}", s, c));
    }
    let rows = (pages.len() as f32 / 3.0).ceil();
    let (area, _) = ui.allocate_exact_size(Vec2::new(w, th * rows + gap * (rows - 1.0)), Sense::hover());
    let p = ui.painter().clone();
    for (k, (pg, title, icon, sub, col)) in pages.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(area.left() + (k % 3) as f32 * (tw + gap), area.top() + (k / 3) as f32 * (th + gap)), Vec2::new(tw, th));
        let resp = ui.interact(r, ui.id().with(("tile", k)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hov = resp.hovered();
        p.rect_filled(r, Rounding::same(16.0), if hov { CARD_HI } else { CARD });
        p.rect_stroke(r, Rounding::same(16.0), Stroke::new(1.0, if hov { alpha(ACCENT, 0.5) } else { LINE }));
        let ic = Rect::from_min_size(r.min + Vec2::new(16.0, 16.0), Vec2::splat(34.0));
        p.rect_filled(ic, Rounding::same(10.0), alpha(ACCENT, 0.10));
        p.text(ic.center(), Align2::CENTER_CENTER, *icon, ficon(16.0), ACCENT);
        p.text(Pos2::new(ic.right() + 12.0, ic.center().y), Align2::LEFT_CENTER, *title, fsb(15.0), TEXT);
        text_line(ui, &p, Pos2::new(r.left() + 18.0, r.top() + 76.0), Align2::LEFT_CENTER, sub, f(12.5), *col, tw - 30.0);
        if resp.clicked() {
            acts.push(A::Nav(*pg));
        }
    }
}

// ---------- an update row ----------
fn upd_row(ui: &mut Ui, app: &App, u: &Upd, acts: &mut Vec<A>) {
    let h = if u.warn.is_some() || u.serious.is_some() { 98.0 } else { 78.0 };
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
    let p = ui.painter().clone();
    let row = r.shrink2(Vec2::new(0.0, 4.0));
    p.rect_filled(row, Rounding::same(14.0), if resp.hovered() { CARD_HI } else { CARD });
    let stripe = if u.serious.is_some() { DANGER } else if u.warn.is_some() { OPT } else { SAFE };
    p.rect_filled(Rect::from_min_size(Pos2::new(row.left(), row.top() + 16.0), Vec2::new(3.0, row.height() - 32.0)), Rounding::same(2.0), stripe);
    let x = row.left() + 22.0;
    let right_w = 270.0;
    let tw = row.width() - 22.0 - right_w;
    let tr = text_line(ui, &p, Pos2::new(x, row.top() + 22.0), Align2::LEFT_CENTER, &u.title, fsb(15.0), TEXT, tw * 0.72);
    let mut px = tr.right() + 10.0;
    let mut pills: Vec<(&str, Color32)> = Vec::new();
    if u.admin && !app.admin {
        pills.push(("ADMIN", MUTED));
    }
    if u.restart {
        pills.push(("MAY RESTART", REVIEW));
    }
    if app.open_now.contains_key(&u.key) {
        pills.push(("OPEN NOW", OPT));
    }
    for (t, c) in pills {
        let pr = pill(ui, &p, Pos2::new(px, row.top() + 22.0), Align2::LEFT_CENTER, t, c, alpha(c, 0.12), 9.5);
        px = pr.right() + 6.0;
    }
    let ver = if u.from.is_empty() && u.to.is_empty() { u.sub.clone() } else { format!("{}  →  {}      {}", if u.from.is_empty() { "?" } else { &u.from }, u.to, u.sub) };
    text_line(ui, &p, Pos2::new(x, row.top() + 46.0), Align2::LEFT_CENTER, &ver, f(12.5), SUB, tw);
    if let Some(s) = &u.serious {
        text_line(ui, &p, Pos2::new(x, row.top() + 70.0), Align2::LEFT_CENTER, &format!("Serious: {s}. Installed on its own, with checks first."), f(12.5), DANGER, tw);
    } else if let Some(wn) = &u.warn {
        text_line(ui, &p, Pos2::new(x, row.top() + 70.0), Align2::LEFT_CENTER, wn, f(12.5), OPT, tw);
    }
    let busy = app.busy();
    let mut right = Pos2::new(row.right() - 16.0, row.center().y);
    let label = if u.serious.is_some() { "Review" } else { "Update" };
    let (clicked, br) = button_at(ui, right, ui.id().with(("up", u.key.as_str())), label, Some(if u.serious.is_some() { "\u{E7BA}" } else { "\u{E896}" }), if u.serious.is_some() { B::Danger } else { B::Primary }, !busy);
    if clicked {
        if u.safe() {
            acts.push(A::ReviewOne(u.key.clone()));
        } else {
            acts.push(A::ReviewOne(u.key.clone()));
        }
    }
    right.x = br.left() - 8.0;
    if let JobKind::App(pk) = &u.kind {
        let (c2, r2) = button_at(ui, right, ui.id().with(("hold", u.key.as_str())), "Hold", Some("\u{E72E}"), B::Ghost, !busy);
        if c2 {
            acts.push(A::Hold(pk.id.clone(), true));
        }
        right.x = r2.left() - 8.0;
    }
    let (c3, _) = button_at(ui, right, ui.id().with(("skip", u.key.as_str())), "Skip", None, B::Ghost, !busy);
    if c3 {
        acts.push(A::Skip(u.key.clone()));
    }
    let tip = format!("{}\n{}{}", u.title, u.sub, u.warn.as_ref().map(|w| format!("\n\n{w}")).unwrap_or_default());
    let _ = resp.on_hover_text_at_pointer(tip);
}

fn page_bar(ui: &mut Ui, app: &App, page: Page, acts: &mut Vec<A>) {
    let ups: Vec<Upd> = app.updates().into_iter().filter(|u| u.page == page && u.serious.is_none()).collect();
    let safe = ups.iter().filter(|u| u.safe()).count();
    ui.horizontal(|ui| {
        let label = if page == Page::Dev { format!("Choose what to update  ·  {}", ups.len()) } else { format!("Update all on this page  ·  {safe}") };
        if button(ui, &label, Some("\u{E896}"), B::Primary, !ups.is_empty() && !app.busy()).clicked() {
            acts.push(A::ReviewSafe(Some(page)));
        }
        if button(ui, "Check again", Some("\u{E72C}"), B::Ghost, app.scanning.is_empty() && !app.busy()).clicked() {
            acts.push(A::Refresh);
        }
    });
    ui.add_space(8.0);
}

fn scan_state(ui: &mut Ui, app: &App, part: &str, err: Option<&String>, empty: bool, empty_text: &str) -> bool {
    if app.scanning.contains(part) && empty {
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(18.0).color(ACCENT));
            ui.label(egui::RichText::new("Checking…").font(fsb(15.0)).color(SUB));
        });
        return false;
    }
    if let Some(e) = err {
        card(ui, alpha(OPT, 0.06), |ui| {
            ui.set_width(ui.available_width());
            icon_label(ui, "\u{E7BA}", OPT, egui::RichText::new(format!("Couldn't check: {e}")).font(f(13.5)).color(OPT));
        });
        return false;
    }
    if empty {
        empty_note(ui, "\u{E73E}", empty_text);
        return false;
    }
    true
}

// ---------- apps ----------
fn apps_page(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    page_frame(ui, |ui| {
        page_header(ui, "Apps", "\u{E71D}", "Programs on this PC with a newer version, through Microsoft's package catalogue (winget): each download comes from the publisher and is checked against its fingerprint before it runs. One app at a time.");
        page_bar(ui, app, Page::Apps, acts);
        let ups: Vec<Upd> = app.updates().into_iter().filter(|u| u.page == Page::Apps).collect();
        let err = match &app.apps {
            Some(Err(e)) => Some(e.clone()),
            _ => None,
        };
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if scan_state(ui, app, "apps", err.as_ref(), ups.is_empty(), "All your apps are up to date.") {
                for u in &ups {
                    upd_row(ui, app, u, acts);
                }
            }
            if let Some(Ok(s)) = &app.apps {
                let held: Vec<&Pkg> = s.updates.iter().filter(|p| p.held).collect();
                let selfup: Vec<&Pkg> = s.updates.iter().filter(|p| !p.held && winget::self_updating(&p.id).is_some()).collect();
                if !held.is_empty() {
                    section(ui, "HELD (YOU CHOSE TO KEEP THESE VERSIONS)");
                    for p in held {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::hover());
                        let pa = ui.painter().clone();
                        let row = r.shrink2(Vec2::new(0.0, 3.0));
                        pa.rect_filled(row, Rounding::same(12.0), alpha(CARD, 0.6));
                        text_line(ui, &pa, Pos2::new(row.left() + 20.0, row.top() + 18.0), Align2::LEFT_CENTER, &p.name, fsb(14.0), SUB, row.width() - 260.0);
                        text_line(ui, &pa, Pos2::new(row.left() + 20.0, row.top() + 37.0), Align2::LEFT_CENTER, &format!("{}  →  {} available  ·  held, so it isn't updated", p.version, p.available), f(12.0), DIM, row.width() - 260.0);
                        let (c, _) = button_at(ui, Pos2::new(row.right() - 14.0, row.center().y), ui.id().with(("rel", p.id.as_str())), "Release", Some("\u{E785}"), B::Ghost, !app.busy());
                        if c {
                            acts.push(A::Hold(p.id.clone(), false));
                        }
                    }
                }
                if !selfup.is_empty() {
                    section(ui, "THESE UPDATE THEMSELVES");
                    for p in selfup {
                        card(ui, alpha(CARD, 0.6), |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(egui::RichText::new(&p.name).font(fsb(14.0)).color(SUB));
                            ui.label(egui::RichText::new(winget::self_updating(&p.id).unwrap_or("")).font(f(12.5)).color(DIM));
                        });
                        ui.add_space(4.0);
                    }
                }
                section(ui, "OTHER WAYS APPS UPDATE");
                ui.horizontal_wrapped(|ui| {
                    if button(ui, "Microsoft Store updates", Some("\u{E719}"), B::Ghost, true).clicked() {
                        acts.push(A::Open("ms-windows-store://downloadsandupdates".into()));
                    }
                    if button(ui, "Steam downloads", Some("\u{E7FC}"), B::Ghost, true).clicked() {
                        acts.push(A::Open("steam://open/downloads".into()));
                    }
                });
                ui.label(egui::RichText::new("Games update through their own launcher (Steam, Epic, EA app, Battle.net, Xbox app) when you open it.").font(f(12.5)).color(MUTED));
            }
            ui.add_space(12.0);
        });
    });
}

// ---------- Windows ----------
fn wu_page(ui: &mut Ui, app: &App, page: Page, acts: &mut Vec<A>) {
    page_frame(ui, |ui| {
        page_header(ui, "Windows", "\u{E770}", "Security fixes, quality updates and virus definitions from Windows Update, the same service as Settings > Windows Update. Windows asks for permission once for the whole batch.");
        page_bar(ui, app, page, acts);
        let ups: Vec<Upd> = app.updates().into_iter().filter(|u| u.page == page).collect();
        let err = match &app.wu {
            Some(Err(e)) => Some(e.clone()),
            _ => None,
        };
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if scan_state(ui, app, "wu", err.as_ref(), ups.is_empty(), "Windows is up to date.") {
                for u in &ups {
                    upd_row(ui, app, u, acts);
                }
            }
            ui.add_space(8.0);
            if button(ui, "Open Windows Update", Some("\u{E8A7}"), B::Ghost, true).clicked() {
                acts.push(A::Open("ms-settings:windowsupdate".into()));
            }
            ui.add_space(12.0);
        });
    });
}

// ---------- drivers ----------
fn gpu_card(ui: &mut Ui, app: &App, g: &Gpu, acts: &mut Vec<A>) {
    let (tool_id, ver) = match g.vendor {
        "NVIDIA" => ("nvidia_app", g.nvidia_version().unwrap_or_else(|| g.driver.clone())),
        "AMD" => ("amd", g.driver.clone()),
        "Intel" => ("intel_dsa", g.driver.clone()),
        _ => ("", g.driver.clone()),
    };
    let tool = catalog::tool(tool_id);
    let found = tool.and_then(|t| app.tools_found.get(t.id).cloned().flatten());
    let latest = app.nv.get(&g.name);
    let newer = match latest {
        Some(Ok(l)) => g.vendor == "NVIDIA" && nvidia::newer(&l.version, &ver),
        _ => false,
    };
    card(ui, if newer { alpha(ACCENT, 0.06) } else { CARD }, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("\u{E7F4}").font(ficon(18.0)).color(ACCENT));
            ui.label(egui::RichText::new(&g.name).font(fsb(16.0)).color(TEXT));
        });
        ui.label(egui::RichText::new(format!("Driver {}  ·  dated {}", ver, if g.driver_date.is_empty() { "unknown" } else { &g.driver_date })).font(f(13.5)).color(SUB));
        match (g.vendor, latest) {
            ("NVIDIA", Some(Ok(l))) => {
                if newer {
                    ui.label(egui::RichText::new(format!("NVIDIA has a newer driver: {} ({}, {}). Install it with the NVIDIA App.", l.version, l.name, l.date)).font(fsb(13.5)).color(ACCENT));
                } else {
                    ui.label(egui::RichText::new(format!("Up to date: {} is NVIDIA's newest Game Ready driver for this card ({}).", l.version, l.date)).font(f(13.5)).color(SAFE));
                }
            }
            ("NVIDIA", Some(Err(e))) => {
                ui.label(egui::RichText::new(format!("Couldn't ask NVIDIA for the newest driver ({e}). The NVIDIA App can check.")).font(f(13.0)).color(MUTED));
            }
            ("NVIDIA", None) => {
                ui.label(egui::RichText::new("Asking NVIDIA for the newest driver…").font(f(13.0)).color(MUTED));
            }
            ("AMD", _) => {
                ui.label(egui::RichText::new("AMD doesn't publish a way for other programs to look up its drivers, so AMD Software checks for you (Home > Check for updates).").font(f(13.0)).color(MUTED));
            }
            ("Intel", _) => {
                ui.label(egui::RichText::new("Intel Driver & Support Assistant finds Intel's newest graphics driver for this chip.").font(f(13.0)).color(MUTED));
            }
            _ => {}
        }
        if let Some(t) = tool {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if found.is_some() {
                    let lbl = if newer { format!("Open {} to update", t.name) } else { format!("Open {}", t.name) };
                    if button(ui, &lbl, Some("\u{E8A7}"), if newer { B::Primary } else { B::Ghost }, true).clicked() {
                        acts.push(A::OpenTool(t.id));
                    }
                } else {
                    ui.label(egui::RichText::new(format!("{} isn't installed.", t.name)).font(fsb(13.0)).color(OPT));
                    if button(ui, &format!("Install {}", t.name), Some("\u{E896}"), B::Primary, !app.busy()).clicked() {
                        acts.push(A::InstallTool(t.id));
                    }
                }
                if let Some(Ok(l)) = latest {
                    if !l.details.is_empty() && button(ui, "Release notes", Some("\u{E774}"), B::Ghost, true).clicked() {
                        acts.push(A::Open(l.details.clone()));
                    }
                }
            });
        }
    });
    ui.add_space(8.0);
}

fn drivers_page(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    page_frame(ui, |ui| {
        page_header(ui, "Drivers", "\u{E964}", "Graphics drivers come from the graphics maker's own app (the safest and newest source). Other drivers come from Windows Update, which only offers drivers tested for your exact device.");
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            section(ui, "GRAPHICS");
            if app.gpus.is_empty() {
                ui.label(egui::RichText::new(if app.pc.is_none() { "Checking…" } else { "No graphics chip found." }).font(f(13.5)).color(SUB));
            }
            for g in &app.gpus {
                gpu_card(ui, app, g, acts);
            }
            section(ui, "FROM WINDOWS UPDATE");
            page_bar(ui, app, Page::Drivers, acts);
            let ups: Vec<Upd> = app.updates().into_iter().filter(|u| u.page == Page::Drivers).collect();
            let err = match &app.wu {
                Some(Err(e)) => Some(e.clone()),
                _ => None,
            };
            if scan_state(ui, app, "wu", err.as_ref(), ups.is_empty(), "Windows Update has no new drivers for this PC.") {
                for u in &ups {
                    upd_row(ui, app, u, acts);
                }
            }
            ui.add_space(12.0);
        });
    });
}

// ---------- devices & helper apps ----------
/// Helper apps this PC should have, given its graphics, maker and devices: (tool, why, devices).
fn relevant_tools(app: &App) -> Vec<(&'static Tool, String, Vec<String>)> {
    let mut v: Vec<(&'static Tool, String, Vec<String>)> = Vec::new();
    let mut add = |id: &str, why: String, devs: Vec<String>| {
        if let Some(t) = catalog::tool(id) {
            if !v.iter().any(|(x, _, _)| x.id == t.id) {
                v.push((t, why, devs));
            }
        }
    };
    for g in &app.gpus {
        match g.vendor {
            "NVIDIA" => {
                add("nvidia_app", "graphics".into(), vec![g.name.clone()]);
                add("nvidia_cp", "graphics".into(), vec![g.name.clone()]);
            }
            "AMD" => add("amd", "graphics".into(), vec![g.name.clone()]),
            "Intel" => add("intel_dsa", "graphics".into(), vec![g.name.clone()]),
            _ => {}
        }
    }
    if let Some(pc) = &app.pc {
        if let Some(id) = catalog::maker_tool(sys::maker_key(&pc.maker)) {
            add(id, "maker".into(), vec![format!("{} {}", sys::maker_key(&pc.maker), pc.model).trim().to_string()]);
        }
    }
    for (b, names) in devices::brands(&app.devs) {
        add(b.tool, "device".into(), if names.is_empty() { vec![b.name.to_string()] } else { names.clone() });
        if b.tool == "logitech" && matches!(app.tools_found.get("logioptions"), Some(Some(_))) {
            add("logioptions", "device".into(), names);
        }
    }
    v
}

fn devices_missing_tools(app: &App) -> Vec<&'static str> {
    if app.apps.is_none() {
        return Vec::new();
    }
    relevant_tools(app).into_iter().filter(|(t, _, _)| !matches!(app.tools_found.get(t.id), Some(Some(_)))).map(|(t, _, _)| t.id).collect()
}

fn tool_row(ui: &mut Ui, app: &App, t: &Tool, devs: &[String], acts: &mut Vec<A>) {
    let found = app.tools_found.get(t.id).cloned().flatten();
    let installed = found.is_some();
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 84.0), Sense::hover());
    let p = ui.painter().clone();
    let row = r.shrink2(Vec2::new(0.0, 4.0));
    p.rect_filled(row, Rounding::same(14.0), if resp.hovered() { CARD_HI } else { CARD });
    p.rect_filled(Rect::from_min_size(Pos2::new(row.left(), row.top() + 16.0), Vec2::new(3.0, row.height() - 32.0)), Rounding::same(2.0), if installed { SAFE } else { OPT });
    let x = row.left() + 22.0;
    let tw = row.width() - 300.0;
    let tr = text_line(ui, &p, Pos2::new(x, row.top() + 21.0), Align2::LEFT_CENTER, t.name, fsb(15.0), TEXT, tw * 0.7);
    let (st, col) = if installed { ("INSTALLED", SAFE) } else if t.web.is_some() && t.exes.is_empty() { ("WORKS IN THE BROWSER", REVIEW) } else { ("NOT INSTALLED", OPT) };
    pill(ui, &p, Pos2::new(tr.right() + 10.0, row.top() + 21.0), Align2::LEFT_CENTER, st, col, alpha(col, 0.12), 9.5);
    text_line(ui, &p, Pos2::new(x, row.top() + 43.0), Align2::LEFT_CENTER, t.what, f(12.5), SUB, tw);
    if !devs.is_empty() {
        text_line(ui, &p, Pos2::new(x, row.top() + 63.0), Align2::LEFT_CENTER, &format!("For: {}", devs.join(", ")), f(12.0), MUTED, tw);
    }
    let right = Pos2::new(row.right() - 16.0, row.center().y);
    if installed || (t.web.is_some() && t.exes.is_empty()) {
        let (c, _) = button_at(ui, right, ui.id().with(("open", t.id)), "Open", Some("\u{E8A7}"), B::Ghost, true);
        if c {
            acts.push(A::OpenTool(t.id));
        }
    } else if t.winget.is_some() {
        let (c, r2) = button_at(ui, right, ui.id().with(("inst", t.id)), "Install", Some("\u{E896}"), B::Primary, !app.busy());
        if c {
            acts.push(A::InstallTool(t.id));
        }
        let (c2, _) = button_at(ui, Pos2::new(r2.left() - 8.0, right.y), ui.id().with(("site", t.id)), "Maker's page", None, B::Ghost, true);
        if c2 {
            acts.push(A::Open(t.url.to_string()));
        }
    } else {
        let (c, _) = button_at(ui, right, ui.id().with(("get", t.id)), "Get it from the maker", Some("\u{E774}"), B::Primary, true);
        if c {
            acts.push(A::Open(t.url.to_string()));
        }
    }
}

fn devices_page(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    page_frame(ui, |ui| {
        page_header(
            ui,
            "Devices & helper apps",
            "\u{E962}",
            "Firmware for your mouse, keyboard, headset and controller, and BIOS and graphics drivers, can only be updated safely by the maker's own app. UpdateMaster finds the right ones, installs them from the official source, and opens them for you.",
        );
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if app.pc.is_none() || app.apps.is_none() {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(18.0).color(ACCENT));
                    ui.label(egui::RichText::new("Checking your devices and apps…").font(fsb(15.0)).color(SUB));
                });
            }
            let tools = relevant_tools(app);
            for (title, why) in [("GRAPHICS", "graphics"), ("YOUR PC MAKER (BIOS, FIRMWARE, MAKER DRIVERS)", "maker"), ("MOUSE, KEYBOARD, HEADSET & CONTROLLERS", "device")] {
                let these: Vec<&(&Tool, String, Vec<String>)> = tools.iter().filter(|(_, w, _)| w == why).collect();
                if these.is_empty() {
                    if why == "device" && app.pc.is_some() {
                        section(ui, title);
                        ui.label(egui::RichText::new("No gaming or office devices with their own app were found plugged in. Plain mice and keyboards get their drivers from Windows Update.").font(f(13.0)).color(MUTED));
                    }
                    continue;
                }
                section(ui, title);
                for (t, _, devs) in these {
                    tool_row(ui, app, t, devs, acts);
                }
            }
            // other helper apps that are installed anyway
            let shown: Vec<&str> = tools.iter().map(|(t, _, _)| t.id).collect();
            let others: Vec<&Tool> = catalog::TOOLS.iter().filter(|t| !shown.contains(&t.id) && matches!(app.tools_found.get(t.id), Some(Some(_)))).collect();
            if !others.is_empty() {
                section(ui, "OTHER HELPER APPS ON THIS PC");
                for t in others {
                    tool_row(ui, app, t, &[], acts);
                }
            }
            ui.add_space(12.0);
        });
    });
}

// ---------- BIOS & firmware ----------
fn serious_page(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    page_frame(ui, |ui| {
        page_header(ui, "BIOS & firmware", "\u{E9F9}", "The BIOS is the chip that starts your PC. Its updates fix real problems but must never be interrupted, so they're never automatic: one at a time, plugged in, after you've read the checklist.");
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if let Some(pc) = &app.pc {
                card(ui, CARD, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new("This PC").font(fsb(16.0)).color(TEXT));
                    ui.label(egui::RichText::new(format!("{} {}", pc.maker, pc.model)).font(f(13.5)).color(SUB));
                    ui.label(egui::RichText::new(format!("BIOS {}  ·  {}  ·  dated {}", pc.bios_version, pc.bios_vendor, pc.bios_date)).font(f(13.5)).color(SUB));
                    if let Some(id) = catalog::maker_tool(sys::maker_key(&pc.maker)) {
                        if let Some(t) = catalog::tool(id) {
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new(format!("{} BIOS updates come from {}. Windows Update also delivers some of them (they appear below).", sys::maker_key(&pc.maker), t.name)).font(f(13.0)).color(MUTED));
                            ui.horizontal(|ui| {
                                if matches!(app.tools_found.get(t.id), Some(Some(_))) {
                                    if button(ui, &format!("Open {}", t.name), Some("\u{E8A7}"), B::Ghost, true).clicked() {
                                        acts.push(A::OpenTool(t.id));
                                    }
                                } else if t.winget.is_some() {
                                    if button(ui, &format!("Install {}", t.name), Some("\u{E896}"), B::Primary, !app.busy()).clicked() {
                                        acts.push(A::InstallTool(t.id));
                                    }
                                } else if button(ui, "Maker's support page", Some("\u{E774}"), B::Ghost, true).clicked() {
                                    acts.push(A::Open(t.url.to_string()));
                                }
                            });
                        }
                    }
                });
                ui.add_space(10.0);
            }
            let ups: Vec<Upd> = app.updates().into_iter().filter(|u| u.page == Page::Serious).collect();
            section(ui, "WAITING FROM WINDOWS UPDATE");
            let err = match &app.wu {
                Some(Err(e)) => Some(e.clone()),
                _ => None,
            };
            if scan_state(ui, app, "wu", err.as_ref(), ups.is_empty(), "No BIOS, firmware or Windows version updates are waiting.") {
                for u in &ups {
                    upd_row(ui, app, u, acts);
                }
            }
            section(ui, "BEFORE ANY BIOS UPDATE");
            card(ui, alpha(OPT, 0.05), |ui| {
                ui.set_width(ui.available_width());
                for l in [
                    "Plug the laptop in to its charger (and keep it plugged in until it's completely done)",
                    "Save your work and close your apps: the PC restarts, sometimes more than once, and the screen may stay black for a few minutes",
                    "Never turn it off or close the lid while it's updating, even if it looks stuck",
                    "If the drive is encrypted with BitLocker, have the recovery key ready (account.microsoft.com/devices/recoverykey): Windows may ask for it once after a BIOS update",
                    "Only install a BIOS update meant for your exact model, from Windows Update or the maker",
                ] {
                    icon_label(ui, "\u{E7BA}", OPT, egui::RichText::new(l).font(f(13.5)).color(SUB));
                }
            });
            ui.add_space(12.0);
        });
    });
}

// ---------- programmer tools ----------
fn dev_page(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    page_frame(ui, |ui| {
        page_header(
            ui,
            "Programmer tools",
            "\u{E943}",
            &format!(
                "Global packages of {} found on this PC. Never part of \"Update all\": a newer package can break a project that needs the older one, so these are picked one by one. (Git, Node.js, Python and editors themselves are on the Apps page.)",
                if app.dev_tools.is_empty() { "programming tools".to_string() } else { app.dev_tools.join(", ") }
            ),
        );
        page_bar(ui, app, Page::Dev, acts);
        let ups: Vec<Upd> = app.updates().into_iter().filter(|u| u.page == Page::Dev).collect();
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if scan_state(ui, app, "dev", None, ups.is_empty(), "Your global packages and toolchains are up to date.") {
                for u in &ups {
                    upd_row(ui, app, u, acts);
                }
            }
            if let Some((_, errs)) = &app.devpk {
                for e in errs {
                    ui.label(egui::RichText::new(format!("Note: {e}")).font(f(12.5)).color(MUTED));
                }
            }
            ui.add_space(12.0);
        });
    });
}

// ---------- health ----------
fn health_page(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    page_frame(ui, |ui| {
        page_header(ui, "PC health", "\u{E95E}", "The things that keep a PC healthy and safe: supported Windows, working updates, fresh virus definitions, free space, working devices. Checking changes nothing.");
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if app.checks.is_empty() {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(18.0).color(ACCENT));
                    ui.label(egui::RichText::new("Checking…").font(fsb(15.0)).color(SUB));
                });
            }
            for (k, c) in app.checks.iter().enumerate() {
                let (icon, col) = lvl_style(c.lvl);
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 76.0), Sense::hover());
                let p = ui.painter().clone();
                let row = r.shrink2(Vec2::new(0.0, 4.0));
                p.rect_filled(row, Rounding::same(14.0), CARD);
                p.rect_stroke(row, Rounding::same(14.0), Stroke::new(1.0, if c.lvl <= Lvl::Warn { alpha(col, 0.4) } else { LINE }));
                p.text(Pos2::new(row.left() + 28.0, row.center().y), Align2::CENTER_CENTER, icon, ficon(18.0), col);
                let tw = row.width() - 290.0;
                text_line(ui, &p, Pos2::new(row.left() + 54.0, row.top() + 23.0), Align2::LEFT_CENTER, &c.title, fsb(15.0), TEXT, tw);
                text_line(ui, &p, Pos2::new(row.left() + 54.0, row.top() + 47.0), Align2::LEFT_CENTER, &c.detail, f(12.5), SUB, tw);
                if let Some((label, target)) = &c.action {
                    let (clicked, _) = button_at(ui, Pos2::new(row.right() - 16.0, row.center().y), ui.id().with(("hc", k)), label, None, B::Ghost, true);
                    if clicked {
                        acts.push(A::Open(target.clone()));
                    }
                }
                ui.interact(row, ui.id().with(("hct", k)), Sense::hover()).on_hover_text_at_pointer(format!("{}\n\n{}", c.title, c.detail));
            }
            ui.add_space(12.0);
        });
    });
}

// ---------- history ----------
fn history_page(ui: &mut Ui, app: &App) {
    page_frame(ui, |ui| {
        page_header(ui, "History", "\u{E81C}", "Everything UpdateMaster has installed, newest first. If an update causes trouble: apps can be reinstalled from their publisher, drivers rolled back in Device Manager, and Windows updates removed in Settings > Windows Update > Update history.");
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            if app.history.is_empty() {
                empty_note(ui, "\u{E81C}", "Nothing installed yet.");
            }
            for e in app.history.iter().rev() {
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.0), Sense::hover());
                let p = ui.painter().clone();
                let row = r.shrink2(Vec2::new(0.0, 3.0));
                p.rect_filled(row, Rounding::same(12.0), CARD);
                let (icon, col) = if e.ok { ("\u{E73E}", SAFE) } else { ("\u{E7BA}", OPT) };
                p.text(Pos2::new(row.left() + 24.0, row.center().y), Align2::CENTER_CENTER, icon, ficon(15.0), col);
                let tw = row.width() - 230.0;
                text_line(ui, &p, Pos2::new(row.left() + 48.0, row.top() + 19.0), Align2::LEFT_CENTER, &e.title, fsb(14.0), TEXT, tw);
                let ver = if e.from.is_empty() && e.to.is_empty() { String::new() } else { format!("{} → {}  ·  ", e.from, e.to) };
                text_line(ui, &p, Pos2::new(row.left() + 48.0, row.top() + 39.0), Align2::LEFT_CENTER, &format!("{}{}", ver, if e.note.is_empty() { if e.ok { "installed" } else { "didn't work" } } else { &e.note }), f(12.0), if e.ok { MUTED } else { OPT }, tw);
                p.text(Pos2::new(row.right() - 18.0, row.center().y), Align2::RIGHT_CENTER, history::date(e.when), f(12.0), DIM);
            }
            ui.add_space(12.0);
        });
    });
}

// ---------- review ----------
fn review_page(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    let r = app.review.as_ref().expect("review");
    let ups = app.updates();
    let items: Vec<&Upd> = r.keys.iter().filter_map(|k| ups.iter().find(|u| &u.key == k)).collect();
    let n = items.iter().filter(|u| r.on.contains(&u.key)).count();
    let (plugged, battery, has_battery) = sys::power();
    egui::Frame::none().inner_margin(egui::Margin { left: 36.0, right: 30.0, top: 28.0, bottom: 20.0 }).show(ui, |ui| {
        ui.label(egui::RichText::new(if r.serious { "SERIOUS UPDATE: READ FIRST" } else { "BEFORE ANYTHING INSTALLS" }).font(fsb(11.0)).color(if r.serious { DANGER } else { ACCENT }));
        ui.label(egui::RichText::new(if r.serious { items.first().map(|u| u.title.clone()).unwrap_or_default() } else { format!("{} to install", plural(items.len(), "update", "updates")) }).font(fb(28.0)).color(TEXT));
        let mut power_ok = true;
        if r.serious {
            if let Some(u) = items.first() {
                card(ui, alpha(DANGER, 0.07), |ui| {
                    ui.set_width(ui.available_width());
                    icon_label(ui, "\u{E7BA}", DANGER, egui::RichText::new(format!("This is {}.", u.serious.clone().unwrap_or_default())).font(fsb(14.5)).color(DANGER));
                    ui.label(egui::RichText::new("It installs on its own. A restore point is made first. Your PC will restart (maybe more than once): don't turn it off, close the lid or unplug it until Windows is fully back.").font(f(13.5)).color(SUB));
                    ui.label(egui::RichText::new("If the drive uses BitLocker, have its recovery key ready (account.microsoft.com/devices/recoverykey).").font(f(13.0)).color(MUTED));
                });
            }
            if has_battery && (!plugged || battery < 50) {
                power_ok = false;
                card(ui, alpha(OPT, 0.08), |ui| {
                    ui.set_width(ui.available_width());
                    icon_label(ui, "\u{E83F}", OPT, egui::RichText::new(if !plugged { "Plug in the charger first. A serious update can't start on battery.".to_string() } else { format!("The battery is at {battery}%. Let it charge to at least 50% first (keep the charger in).") }).font(fsb(14.0)).color(OPT));
                });
            }
        } else {
            ui.label(egui::RichText::new("Untick anything you'd rather leave. Ones with a catch start unticked and say why. They install one at a time; each result is shown.").font(f(14.0)).color(SUB));
            if items.iter().any(|u| u.admin && r.on.contains(&u.key)) && !app.admin {
                ui.label(egui::RichText::new("Windows will ask for permission once, for the Windows updates and drivers.").font(f(13.0)).color(MUTED));
            }
            ui.horizontal(|ui| {
                if button(ui, "Tick all", Some("\u{E73A}"), B::Chip(false), true).clicked() {
                    acts.push(A::ReviewAll(true));
                }
                if button(ui, "Untick all", Some("\u{E739}"), B::Chip(false), true).clicked() {
                    acts.push(A::ReviewAll(false));
                }
            });
        }
        ui.add_space(8.0);
        let footer = if r.serious { 110.0 } else { 64.0 };
        let list_h = (ui.available_height() - footer).max(120.0);
        ui.allocate_ui(Vec2::new(ui.available_width(), list_h), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false; 2]).max_height(list_h).show(ui, |ui| {
                for u in &items {
                    let on = r.on.contains(&u.key);
                    let h = if u.warn.is_some() { 74.0 } else { 58.0 };
                    let (rr, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), if r.serious { Sense::hover() } else { Sense::click() });
                    let resp = if r.serious { resp } else { resp.on_hover_cursor(CursorIcon::PointingHand) };
                    let p = ui.painter().clone();
                    let row = rr.shrink2(Vec2::new(0.0, 3.0));
                    p.rect_filled(row, Rounding::same(12.0), if resp.hovered() { CARD_HI } else if on { CARD } else { alpha(CARD, 0.45) });
                    if !r.serious {
                        check_box(&p, Pos2::new(row.left() + 22.0, row.top() + 22.0), on, true, resp.hovered());
                    }
                    let x = row.left() + if r.serious { 20.0 } else { 46.0 };
                    let tw = row.width() - 70.0;
                    text_line(ui, &p, Pos2::new(x, row.top() + 20.0), Align2::LEFT_CENTER, &u.title, fsb(14.0), if on || r.serious { TEXT } else { DIM }, tw);
                    let ver = if u.from.is_empty() && u.to.is_empty() { u.sub.clone() } else { format!("{}  →  {}", if u.from.is_empty() { "?" } else { &u.from }, u.to) };
                    text_line(ui, &p, Pos2::new(x, row.top() + 40.0), Align2::LEFT_CENTER, &ver, f(12.5), if on { SUB } else { DIM }, tw);
                    if let Some(wn) = &u.warn {
                        text_line(ui, &p, Pos2::new(x, row.top() + 59.0), Align2::LEFT_CENTER, wn, f(12.0), OPT, tw);
                    }
                    if resp.clicked() && !r.serious {
                        acts.push(A::ReviewToggle(u.key.clone()));
                    }
                }
            });
        });
        ui.add_space(8.0);
        if r.serious {
            let (cr, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let p = ui.painter().clone();
            check_box(&p, Pos2::new(cr.left() + 14.0, cr.center().y), r.ack, true, resp.hovered());
            p.text(Pos2::new(cr.left() + 36.0, cr.center().y), Align2::LEFT_CENTER, "I've saved my work, the charger is plugged in, and I won't turn the PC off until it's done", fsb(13.5), TEXT);
            if resp.clicked() {
                acts.push(A::ReviewAck);
            }
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            if button(ui, "Back", Some("\u{E72B}"), B::Ghost, true).clicked() {
                acts.push(A::CloseReview);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if r.serious {
                    if button(ui, "Install this update", Some("\u{E7BA}"), B::Danger, r.ack && power_ok && !app.busy()).clicked() {
                        acts.push(A::ReviewGo);
                    }
                } else if button(ui, &format!("Install {} now", plural(n, "update", "updates")), Some("\u{E896}"), B::Primary, n > 0 && !app.busy()).clicked() {
                    acts.push(A::ReviewGo);
                }
            });
        });
    });
}

// ---------- progress ----------
fn progress_page(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    let (list, running, stop, blocked, restart, restore) = app
        .jobs
        .lock()
        .map(|j| (j.list.clone(), j.running, j.stop, j.blocked, j.restart, j.restore.clone()))
        .unwrap_or_default();
    let done = list.iter().filter(|x| !matches!(x.st, JobSt::Queued | JobSt::Running)).count();
    let failed = list.iter().filter(|x| matches!(x.st, JobSt::Failed(_))).count();
    egui::Frame::none().inner_margin(egui::Margin { left: 36.0, right: 30.0, top: 28.0, bottom: 20.0 }).show(ui, |ui| {
        ui.label(egui::RichText::new(if running { "INSTALLING" } else { "DONE" }).font(fsb(11.0)).color(if running { ACCENT } else { SAFE }));
        let title = if running {
            format!("{} of {} done", done, list.len())
        } else if failed == 0 {
            format!("{} installed", plural(done, "update", "updates"))
        } else {
            format!("{} worked, {} didn't", done - failed, failed)
        };
        ui.label(egui::RichText::new(title).font(fb(28.0)).color(TEXT));
        // progress bar
        let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(bar, Rounding::same(5.0), alpha(LINE, 0.9));
        let frac = if list.is_empty() { 1.0 } else { done as f32 / list.len() as f32 };
        let fill = Rect::from_min_size(bar.min, Vec2::new(bar.width() * frac.max(0.02), bar.height()));
        grad_rect(&p, fill, ACCENT, ACCENT2, true);
        if running {
            let t = ui.input(|i| i.time) as f32;
            let sx = bar.left() + ((t * 0.6).fract()) * bar.width();
            p.rect_filled(Rect::from_min_size(Pos2::new(sx, bar.top()), Vec2::new(60.0_f32.min(bar.right() - sx), bar.height())), Rounding::same(5.0), alpha(Color32::WHITE, 0.18));
            ui.ctx().request_repaint();
        }
        ui.add_space(8.0);
        if restart {
            card(ui, alpha(REVIEW, 0.07), |ui| {
                ui.set_width(ui.available_width());
                icon_label(
                    ui,
                    "\u{E777}",
                    REVIEW,
                    egui::RichText::new(if blocked > 0 {
                        format!("An installer tried to restart your PC; UpdateMaster stopped it ({blocked}x) so nothing restarts unexpectedly. Restart yourself when you're ready, to finish.")
                    } else {
                        "Restart Windows when you're ready to finish some of these updates.".to_string()
                    })
                    .font(f(13.5))
                    .color(REVIEW),
                );
            });
            ui.add_space(4.0);
        }
        if let Some(r) = &restore {
            ui.label(egui::RichText::new(match r { Ok(()) => "A Windows restore point was made first.".to_string(), Err(e) => format!("Restore point: {e}") }).font(f(12.5)).color(MUTED));
        }
        let footer = 60.0;
        let list_h = (ui.available_height() - footer).max(120.0);
        ui.allocate_ui(Vec2::new(ui.available_width(), list_h), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false; 2]).max_height(list_h).show(ui, |ui| {
                for (k, j) in list.iter().enumerate() {
                    let (rr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::hover());
                    let p = ui.painter().clone();
                    let row = rr.shrink2(Vec2::new(0.0, 3.0));
                    p.rect_filled(row, Rounding::same(12.0), if j.st == JobSt::Running { CARD_HI } else { CARD });
                    let c = Pos2::new(row.left() + 26.0, row.center().y);
                    let (detail, col) = match &j.st {
                        JobSt::Queued => {
                            p.circle_stroke(c, 8.0, Stroke::new(2.0, DIM));
                            ("waiting".to_string(), DIM)
                        }
                        JobSt::Running => {
                            spinner_arc(&p, c, 9.0, 3.0, ui.input(|i| i.time) + k as f64, ACCENT);
                            (if j.line.is_empty() { "working…".to_string() } else { j.line.clone() }, ACCENT)
                        }
                        JobSt::Done(n) => {
                            p.text(c, Align2::CENTER_CENTER, "\u{E73E}", ficon(15.0), SAFE);
                            (n.clone().unwrap_or_else(|| "installed".into()), SAFE)
                        }
                        JobSt::Failed(e) => {
                            p.text(c, Align2::CENTER_CENTER, "\u{E7BA}", ficon(15.0), OPT);
                            (e.clone(), OPT)
                        }
                        JobSt::Skipped => {
                            p.text(c, Align2::CENTER_CENTER, "\u{E711}", ficon(13.0), DIM);
                            ("stopped before it started".to_string(), DIM)
                        }
                    };
                    let tw = row.width() - 80.0;
                    let ver = if j.from.is_empty() && j.to.is_empty() { String::new() } else { format!("   {} → {}", j.from, j.to) };
                    text_line(ui, &p, Pos2::new(row.left() + 52.0, row.top() + 20.0), Align2::LEFT_CENTER, &format!("{}{}", j.title, ver), fsb(14.0), TEXT, tw);
                    text_line(ui, &p, Pos2::new(row.left() + 52.0, row.top() + 40.0), Align2::LEFT_CENTER, &detail, f(12.0), col, tw);
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if running {
                if button(ui, if stop { "Stopping after this one…" } else { "Stop after this one" }, Some("\u{E71A}"), B::Ghost, !stop).clicked() {
                    acts.push(A::Stop);
                }
            } else if button(ui, "Back to overview", Some("\u{E72B}"), B::Primary, true).clicked() {
                acts.push(A::CloseProgress);
            }
        });
    });
}

// ---------- settings ----------
fn settings_page(ui: &mut Ui, app: &App, acts: &mut Vec<A>) {
    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        egui::Frame::none().inner_margin(egui::Margin { left: 32.0, right: 26.0, top: 26.0, bottom: 20.0 }).show(ui, |ui| {
            page_header(ui, "Settings", "\u{E713}", "How UpdateMaster behaves, and its own updates.");
            card(ui, CARD, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("While installing").font(fsb(16.0)).color(TEXT));
                ui.label(egui::RichText::new("Some installers try to restart Windows straight away. UpdateMaster can stop that, so the PC never restarts while you're in the middle of something; you restart when you're ready.").font(f(13.5)).color(SUB));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Stop installers from restarting the PC").font(f(13.5)).color(TEXT));
                    if button(ui, "On", None, B::Chip(app.guard_on), true).clicked() {
                        acts.push(A::SetGuard(true));
                    }
                    if button(ui, "Off", None, B::Chip(!app.guard_on), true).clicked() {
                        acts.push(A::SetGuard(false));
                    }
                });
                if !app.skipped.is_empty() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(format!("{} skipped. A skipped version comes back when a newer one appears.", plural(app.skipped.len(), "version is", "versions are"))).font(f(12.5)).color(MUTED));
                }
            });
            ui.add_space(14.0);
            card(ui, CARD, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("UpdateMaster's own updates").font(fsb(16.0)).color(TEXT));
                if app.embedded {
                    ui.label(egui::RichText::new(format!("UpdateMaster {} is part of MasterSuite, which keeps itself and all its tools up to date (MasterSuite > Settings).", update::VERSION)).font(f(13.5)).color(SUB));
                    return;
                }
                ui.label(egui::RichText::new(format!("You have UpdateMaster {}. New versions come from github.com/{} once published there; they're checked against their published fingerprint (SHA-256) and install the next time you open UpdateMaster.", update::VERSION, update::REPO)).font(f(13.5)).color(SUB));
                ui.add_space(8.0);
                let st = app.up_status();
                let (txt, col) = match &st {
                    update::Status::Idle => ("Not checked yet".to_string(), MUTED),
                    update::Status::Checking => ("Checking GitHub…".to_string(), ACCENT),
                    update::Status::UpToDate => ("You have the newest version".to_string(), SAFE),
                    update::Status::Downloading(v) => (format!("Downloading version {v}…"), ACCENT),
                    update::Status::Ready(v) => (format!("Version {v} is ready to install"), ACCENT),
                    update::Status::Failed(e) => (format!("Could not check: {e}"), OPT),
                };
                ui.label(egui::RichText::new(txt).font(fsb(14.0)).color(col));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if let update::Status::Ready(_) = st {
                        if button(ui, "Restart to update", Some("\u{E72C}"), B::Primary, !app.busy()).clicked() {
                            acts.push(A::RestartUpdate);
                        }
                    } else if button(ui, "Check for updates", Some("\u{E895}"), B::Primary, true).clicked() {
                        acts.push(A::CheckUpdate);
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Check automatically when UpdateMaster starts").font(f(13.5)).color(TEXT));
                    if button(ui, "On", None, B::Chip(app.auto_update), true).clicked() {
                        acts.push(A::SetAuto(true));
                    }
                    if button(ui, "Off", None, B::Chip(!app.auto_update), true).clicked() {
                        acts.push(A::SetAuto(false));
                    }
                });
            });
            ui.add_space(14.0);
            card(ui, CARD, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("About").font(fsb(16.0)).color(TEXT));
                ui.label(
                    egui::RichText::new("UpdateMaster installs only from official sources (Windows Update, Microsoft's winget catalogue, the makers' own apps), one update at a time, after you've seen the list. It sends nothing about your PC anywhere: it contacts Windows Update, winget's catalogue, NVIDIA's driver lookup and GitHub (for its own updates).")
                        .font(f(13.5))
                        .color(SUB),
                );
            });
        });
    });
}

// ---------- inside MasterSuite ----------
/// What an app inside MasterSuite asks the suite to do (the suite checks nothing else is busy first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuiteAsk {
    RestartAsAdmin,
}

impl App {
    /// Make this app's colours the active ones (when its tab is shown).
    pub fn activate(&self, ctx: &egui::Context) {
        apply_style(ctx);
    }
    /// Keep background work moving while another tab is shown.
    pub fn background(&mut self, ctx: &egui::Context) {
        self.poll(ctx);
    }
    /// What it's in the middle of, if anything (closing or restarting must wait).
    pub fn busy_reason(&self) -> Option<String> {
        if self.busy() {
            let (done, total) = self.jobs.lock().map(|j| (j.list.iter().filter(|x| !matches!(x.st, JobSt::Queued | JobSt::Running)).count(), j.list.len())).unwrap_or((0, 0));
            Some(format!("installing updates ({done} of {total})"))
        } else {
            None
        }
    }
    /// Why Windows needs a restart to finish installing updates.
    pub fn restart_needed(&self) -> Option<String> {
        let ours = self.jobs.lock().map(|j| j.restart).unwrap_or(false);
        if ours {
            Some("updates installed this session".into())
        } else if wu::restart_pending() {
            Some("Windows updates are waiting for a restart".into())
        } else {
            None
        }
    }
    pub fn take_ask(&mut self) -> Option<SuiteAsk> {
        self.ask.take()
    }
}
