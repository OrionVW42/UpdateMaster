//! The devices plugged into this PC (read-only, through Windows' SetupAPI): which brands of mouse, keyboard,
//! headset and controller are here, and which devices Windows reports a problem with.
use std::ffi::c_void;
use std::ptr::null;

#[link(name = "setupapi", kind = "raw-dylib")]
extern "system" {
    fn SetupDiGetClassDevsW(guid: *const c_void, enumerator: *const u16, hwnd: isize, flags: u32) -> isize;
    fn SetupDiEnumDeviceInfo(set: isize, i: u32, data: *mut DevInfo) -> i32;
    fn SetupDiGetDeviceRegistryPropertyW(set: isize, data: *mut DevInfo, prop: u32, typ: *mut u32, buf: *mut u8, size: u32, req: *mut u32) -> i32;
    fn SetupDiDestroyDeviceInfoList(set: isize) -> i32;
}
#[link(name = "cfgmgr32", kind = "raw-dylib")]
extern "system" {
    fn CM_Get_DevNode_Status(status: *mut u32, problem: *mut u32, devinst: u32, flags: u32) -> u32;
}

#[repr(C)]
struct DevInfo {
    size: u32,
    class: [u8; 16],
    devinst: u32,
    reserved: usize,
}

#[derive(Clone, Debug)]
pub struct Device {
    pub name: String,
    pub class: String,
    pub vid: u16,
    pub pid: u16,
    pub hwid: String,
    /// Device Manager problem code (0 = working).
    pub problem: u32,
}

fn prop(set: isize, d: &mut DevInfo, p: u32) -> String {
    let mut buf = vec![0u8; 2048];
    let mut typ = 0u32;
    let mut req = 0u32;
    if unsafe { SetupDiGetDeviceRegistryPropertyW(set, d, p, &mut typ, buf.as_mut_ptr(), buf.len() as u32, &mut req) } == 0 {
        return String::new();
    }
    let n = (req as usize).min(buf.len()) / 2;
    let w: Vec<u16> = (0..n).map(|i| u16::from_le_bytes([buf[i * 2], buf[i * 2 + 1]])).collect();
    // REG_MULTI_SZ: first string is the most specific
    String::from_utf16_lossy(&w).split('\0').next().unwrap_or("").to_string()
}

/// Vendor and product numbers from a hardware id: USB\VID_046D&PID_C539, HID\VID_1532&..., or Bluetooth's
/// BTHENUM\{...}_VID&0002046D_PID&B023.
pub fn parse_ids(hwid: &str) -> (u16, u16) {
    let u = hwid.to_uppercase();
    let hex4 = |s: &str| u16::from_str_radix(s.get(..4).unwrap_or(""), 16).ok();
    let mut vid = None;
    let mut pid = None;
    if let Some(i) = u.find("VID_") {
        vid = hex4(&u[i + 4..]);
    } else if let Some(i) = u.find("VID&") {
        // VID&0002046D: 4 digits of source type, then the id
        vid = u.get(i + 8..).and_then(hex4);
    }
    if let Some(i) = u.find("PID_") {
        pid = hex4(&u[i + 4..]);
    } else if let Some(i) = u.find("PID&") {
        pid = hex4(&u[i + 4..]);
    }
    (vid.unwrap_or(0), pid.unwrap_or(0))
}

/// Every device that is plugged in right now.
pub fn present() -> Vec<Device> {
    let mut out = Vec::new();
    unsafe {
        let set = SetupDiGetClassDevsW(null(), null(), 0, 0x2 | 0x4); // DIGCF_PRESENT | DIGCF_ALLCLASSES
        if set == -1 {
            return out;
        }
        let mut i = 0;
        loop {
            let mut d = DevInfo { size: std::mem::size_of::<DevInfo>() as u32, class: [0; 16], devinst: 0, reserved: 0 };
            if SetupDiEnumDeviceInfo(set, i, &mut d) == 0 {
                break;
            }
            i += 1;
            let hwid = prop(set, &mut d, 1);
            let mut name = prop(set, &mut d, 0xC);
            if name.is_empty() {
                name = prop(set, &mut d, 0);
            }
            let class = prop(set, &mut d, 7);
            let (vid, pid) = parse_ids(&hwid);
            let (mut st, mut problem) = (0u32, 0u32);
            if CM_Get_DevNode_Status(&mut st, &mut problem, d.devinst, 0) != 0 {
                problem = 0;
            }
            out.push(Device { name, class, vid, pid, hwid, problem });
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// Device Manager's problem codes that mean "this device doesn't work" (not just "switched off").
pub fn real_problem(code: u32) -> Option<&'static str> {
    match code {
        0 | 22 | 45 => None, // working, switched off on purpose, or not connected right now
        28 => Some("has no driver"),
        10 => Some("can't start"),
        43 => Some("was stopped by Windows because it reported a problem"),
        52 => Some("its driver isn't signed"),
        31 | 39 => Some("its driver didn't load"),
        18 => Some("needs its driver reinstalled"),
        _ => Some("isn't working properly"),
    }
}

/// A brand of gaming / office device that has its own app for firmware and settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brand {
    pub name: &'static str,
    /// The helper app (an id in catalog::TOOLS).
    pub tool: &'static str,
}

pub fn brand_of(vid: u16, pid: u16) -> Option<Brand> {
    Some(match vid {
        0x046D => Brand { name: "Logitech", tool: "logitech" },
        0x1532 => Brand { name: "Razer", tool: "razer" },
        0x1B1C => Brand { name: "Corsair", tool: "corsair" },
        0x1038 => Brand { name: "SteelSeries", tool: "steelseries" },
        0x0B05 => Brand { name: "ASUS ROG", tool: "armoury" },
        0x31E3 => Brand { name: "Wooting", tool: "wooting" },
        0x3434 => Brand { name: "Keychron", tool: "keychron" },
        0x10F5 | 0x1E7D => Brand { name: "Turtle Beach / ROCCAT", tool: "turtlebeach" },
        0x045E if is_xbox_controller(pid) => Brand { name: "Xbox controller", tool: "xboxacc" },
        0x054C if matches!(pid, 0x0CE6 | 0x0DF2 | 0x05C4 | 0x09CC) => Brand { name: "PlayStation controller", tool: "playstation" },
        0x0FD9 => Brand { name: "Elgato", tool: "elgato" },
        _ => return None,
    })
}
fn is_xbox_controller(pid: u16) -> bool {
    matches!(pid, 0x02DD | 0x02E0 | 0x02E3 | 0x02EA | 0x02FD | 0x0B00 | 0x0B05 | 0x0B12 | 0x0B13 | 0x0B20 | 0x0B21 | 0x0B22 | 0x02FF | 0x0B0A)
}

/// Brands found among the plugged-in devices, with a friendly example device name for each.
pub fn brands(devs: &[Device]) -> Vec<(Brand, Vec<String>)> {
    let mut out: Vec<(Brand, Vec<String>)> = Vec::new();
    for d in devs {
        let by_name = if d.name.to_lowercase().contains("hyperx") { Some(Brand { name: "HyperX", tool: "hyperx" }) } else { None };
        let Some(b) = brand_of(d.vid, d.pid).or(by_name) else { continue };
        // skip the plumbing (hubs, composite parents, Windows' generic names)
        let n = d.name.to_lowercase();
        let generic = n.is_empty() || ["usb composite", "usb input device", "hid-compliant", "root hub", "usb hub", "hid keyboard device", "control device", "consumer control", "vendor-defined", "system controller"].iter().any(|g| n.contains(g));
        let entry = match out.iter_mut().find(|(x, _)| x == &b) {
            Some(e) => e,
            None => {
                out.push((b, Vec::new()));
                out.last_mut().expect("just pushed")
            }
        };
        if !generic && !entry.1.contains(&d.name) && entry.1.len() < 4 {
            entry.1.push(d.name.clone());
        }
    }
    for (b, names) in out.iter_mut() {
        if names.is_empty() {
            names.push(format!("{} device", b.name));
        }
    }
    out
}
