//! A small late-bound COM (IDispatch) client: call objects' properties and methods by name, the way scripts do.
//! Used for the Windows Update service, so no PowerShell or other helper program is needed.
use crate::win::{w, Guid};
use std::ffi::c_void;
use std::ptr::null_mut;

#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(r: *mut c_void, flags: u32) -> i32;
    fn CoCreateInstance(clsid: *const Guid, outer: *mut c_void, ctx: u32, iid: *const Guid, out: *mut *mut c_void) -> i32;
}
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysAllocString(s: *const u16) -> *mut u16;
    fn SysStringLen(s: *const u16) -> u32;
    fn VariantClear(v: *mut Variant) -> i32;
    fn SysFreeString(s: *mut u16);
}

pub const IID_IDISPATCH: Guid = Guid(0x0002_0400, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

/// Call once per thread before using COM.
pub fn init() {
    unsafe { CoInitializeEx(null_mut(), 0x2) }; // apartment threaded
}

#[repr(C)]
pub struct Variant {
    pub vt: u16,
    r1: u16,
    r2: u16,
    r3: u16,
    data: [u64; 2],
}
const VT_EMPTY: u16 = 0;
const VT_I2: u16 = 2;
const VT_I4: u16 = 3;
const VT_R8: u16 = 5;
const VT_DATE: u16 = 7;
const VT_BSTR: u16 = 8;
const VT_DISPATCH: u16 = 9;
const VT_BOOL: u16 = 11;
const VT_DECIMAL: u16 = 14;
const VT_I1: u16 = 16;
const VT_UI1: u16 = 17;
const VT_UI2: u16 = 18;
const VT_UI4: u16 = 19;
const VT_I8: u16 = 20;
const VT_UI8: u16 = 21;
const VT_INT: u16 = 22;
const VT_UINT: u16 = 23;

impl Variant {
    pub fn empty() -> Variant {
        Variant { vt: VT_EMPTY, r1: 0, r2: 0, r3: 0, data: [0; 2] }
    }
    pub fn i4(v: i32) -> Variant {
        let mut x = Variant::empty();
        x.vt = VT_I4;
        x.data[0] = v as u32 as u64;
        x
    }
    pub fn bool(v: bool) -> Variant {
        let mut x = Variant::empty();
        x.vt = VT_BOOL;
        x.data[0] = if v { 0xFFFF } else { 0 };
        x
    }
    pub fn str(s: &str) -> Variant {
        let mut x = Variant::empty();
        x.vt = VT_BSTR;
        x.data[0] = unsafe { SysAllocString(w(s).as_ptr()) } as u64;
        x
    }
    /// Wraps an object (adds a reference; the variant releases it).
    pub fn disp(d: &Disp) -> Variant {
        let mut x = Variant::empty();
        x.vt = VT_DISPATCH;
        unsafe { d.addref() };
        x.data[0] = d.0 as u64;
        x
    }
    pub fn is_empty(&self) -> bool {
        self.vt == VT_EMPTY || self.vt == 1
    }
    pub fn as_i64(&self) -> i64 {
        let d = self.data[0];
        match self.vt {
            VT_I1 => d as u8 as i8 as i64,
            VT_UI1 => d as u8 as i64,
            VT_I2 => d as u16 as i16 as i64,
            VT_UI2 => d as u16 as i64,
            VT_I4 | VT_INT => d as u32 as i32 as i64,
            VT_UI4 | VT_UINT => d as u32 as i64,
            VT_I8 | VT_UI8 => d as i64,
            VT_BOOL => {
                if d as u16 != 0 {
                    1
                } else {
                    0
                }
            }
            VT_R8 | VT_DATE => f64::from_bits(d) as i64,
            VT_DECIMAL => {
                // DECIMAL overlays the whole variant: scale at byte 2, sign at 3, high 32 bits at 4..8, low 64 at 8..16
                let scale = (self.r1 & 0xFF) as u32;
                let neg = (self.r1 >> 8) & 0x80 != 0;
                let hi = (self.r2 as u64) | ((self.r3 as u64) << 16);
                let v = ((hi as u128) << 64 | self.data[0] as u128) / 10u128.pow(scale.min(28));
                let v = v.min(i64::MAX as u128) as i64;
                if neg {
                    -v
                } else {
                    v
                }
            }
            _ => 0,
        }
    }
    pub fn as_f64(&self) -> f64 {
        match self.vt {
            VT_R8 | VT_DATE => f64::from_bits(self.data[0]),
            _ => self.as_i64() as f64,
        }
    }
    pub fn as_bool(&self) -> bool {
        self.as_i64() != 0
    }
    pub fn as_string(&self) -> String {
        match self.vt {
            VT_BSTR => {
                let p = self.data[0] as *const u16;
                if p.is_null() {
                    return String::new();
                }
                let n = unsafe { SysStringLen(p) } as usize;
                String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
            }
            VT_EMPTY | 1 => String::new(),
            VT_BOOL => (if self.as_bool() { "true" } else { "false" }).into(),
            _ => self.as_i64().to_string(),
        }
    }
    /// Takes the object out of the variant (the variant is left empty).
    pub fn take_disp(&mut self) -> Option<Disp> {
        if self.vt == VT_DISPATCH && self.data[0] != 0 {
            let d = Disp(self.data[0] as *mut c_void);
            self.vt = VT_EMPTY;
            self.data[0] = 0;
            Some(d)
        } else {
            None
        }
    }
}
impl Drop for Variant {
    fn drop(&mut self) {
        unsafe { VariantClear(self) };
    }
}

#[repr(C)]
struct DispParams {
    args: *mut Variant,
    named: *mut i32,
    n_args: u32,
    n_named: u32,
}
#[repr(C)]
struct ExcepInfo {
    code: u16,
    res: u16,
    source: *mut u16,
    desc: *mut u16,
    help: *mut u16,
    ctx: u32,
    reserved: *mut c_void,
    deferred: *mut c_void,
    scode: i32,
}

type FnQi = unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32;
type FnRef = unsafe extern "system" fn(*mut c_void) -> u32;
type FnIds = unsafe extern "system" fn(*mut c_void, *const Guid, *const *const u16, u32, u32, *mut i32) -> i32;
type FnInvoke = unsafe extern "system" fn(*mut c_void, i32, *const Guid, u32, u16, *mut DispParams, *mut Variant, *mut ExcepInfo, *mut u32) -> i32;

/// An IDispatch object. Released when dropped.
pub struct Disp(pub *mut c_void);
unsafe impl Send for Disp {}

const NULL_GUID: Guid = Guid(0, 0, 0, [0; 8]);

impl Disp {
    unsafe fn vt(&self, i: usize) -> *const c_void {
        let tbl = *(self.0 as *const *const *const c_void);
        *tbl.add(i)
    }
    unsafe fn addref(&self) {
        let f: FnRef = std::mem::transmute(self.vt(1));
        f(self.0);
    }
    /// Creates an object by class id.
    pub fn create(clsid: &Guid) -> Result<Disp, String> {
        let mut p = null_mut();
        let hr = unsafe { CoCreateInstance(clsid, null_mut(), 0x17, &IID_IDISPATCH, &mut p) };
        if hr < 0 || p.is_null() {
            return Err(hresult_text(hr));
        }
        Ok(Disp(p))
    }
    /// Ask the object for another of its interfaces (which must be a dual/dispatch interface).
    pub fn query(&self, iid: &Guid) -> Option<Disp> {
        let mut p = null_mut();
        let f: FnQi = unsafe { std::mem::transmute(self.vt(0)) };
        let hr = unsafe { f(self.0, iid, &mut p) };
        if hr < 0 || p.is_null() {
            None
        } else {
            Some(Disp(p))
        }
    }
    fn dispid(&self, name: &str) -> Result<i32, String> {
        let wn = w(name);
        let names = [wn.as_ptr()];
        let mut id = 0i32;
        let f: FnIds = unsafe { std::mem::transmute(self.vt(5)) };
        let hr = unsafe { f(self.0, &NULL_GUID, names.as_ptr(), 1, 0x0409, &mut id) };
        if hr < 0 {
            return Err(format!("{name}: {}", hresult_text(hr)));
        }
        Ok(id)
    }
    /// Invoke. `args` are given in normal order (reversed here, as COM expects).
    fn invoke(&self, name: &str, flags: u16, mut args: Vec<Variant>) -> Result<Variant, String> {
        let id = self.dispid(name)?;
        args.reverse();
        let mut put_id = -3i32; // DISPID_PROPERTYPUT
        let mut dp = DispParams {
            args: if args.is_empty() { null_mut() } else { args.as_mut_ptr() },
            named: if flags & 12 != 0 { &mut put_id } else { null_mut() },
            n_args: args.len() as u32,
            n_named: if flags & 12 != 0 { 1 } else { 0 },
        };
        let mut res = Variant::empty();
        let mut ex: ExcepInfo = unsafe { std::mem::zeroed() };
        let mut arg_err = 0u32;
        let f: FnInvoke = unsafe { std::mem::transmute(self.vt(6)) };
        let hr = unsafe { f(self.0, id, &NULL_GUID, 0x0409, flags, &mut dp, if flags & 12 != 0 { null_mut() } else { &mut res }, &mut ex, &mut arg_err) };
        let code = if hr == 0x8002_0009u32 as i32 && ex.scode != 0 { ex.scode } else { hr };
        unsafe {
            for s in [ex.source, ex.desc, ex.help] {
                if !s.is_null() {
                    SysFreeString(s);
                }
            }
        }
        if hr < 0 {
            return Err(hresult_text(code));
        }
        Ok(res)
    }
    pub fn get(&self, name: &str) -> Result<Variant, String> {
        self.invoke(name, 2 | 1, Vec::new())
    }
    pub fn get_args(&self, name: &str, args: Vec<Variant>) -> Result<Variant, String> {
        self.invoke(name, 2 | 1, args)
    }
    pub fn call(&self, name: &str, args: Vec<Variant>) -> Result<Variant, String> {
        self.invoke(name, 1, args)
    }
    pub fn put(&self, name: &str, v: Variant) -> Result<(), String> {
        self.invoke(name, 4, vec![v]).map(|_| ())
    }
    pub fn put_ref(&self, name: &str, d: &Disp) -> Result<(), String> {
        self.invoke(name, 8, vec![Variant::disp(d)]).map(|_| ())
    }
    pub fn obj(&self, name: &str) -> Result<Disp, String> {
        self.get(name)?.take_disp().ok_or_else(|| format!("{name}: no object"))
    }
    pub fn call_obj(&self, name: &str, args: Vec<Variant>) -> Result<Disp, String> {
        self.call(name, args)?.take_disp().ok_or_else(|| format!("{name}: no object"))
    }
    pub fn s(&self, name: &str) -> String {
        self.get(name).map(|v| v.as_string()).unwrap_or_default()
    }
    pub fn n(&self, name: &str) -> i64 {
        self.get(name).map(|v| v.as_i64()).unwrap_or(0)
    }
    pub fn b(&self, name: &str) -> bool {
        self.get(name).map(|v| v.as_bool()).unwrap_or(false)
    }
    /// The items of a collection object (Count + Item(i)).
    pub fn items(&self) -> Vec<Variant> {
        let n = self.n("Count");
        (0..n).filter_map(|i| self.get_args("Item", vec![Variant::i4(i as i32)]).ok()).collect()
    }
}
impl Drop for Disp {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let f: FnRef = std::mem::transmute(self.vt(2));
                f(self.0);
            }
        }
    }
}

/// Windows Update and COM error codes in plain words.
pub fn hresult_text(hr: i32) -> String {
    let c = hr as u32;
    let msg = match c {
        0x8024_402C | 0x8024_401B | 0x8024_4022 | 0x8024_402F | 0x8007_2EE7 | 0x8007_2EFD | 0x8007_2EFE => "Windows Update couldn't connect. Check the internet connection",
        0x8007_0005 => "needs administrator rights",
        0x8024_0438 | 0x8024_0439 => "Windows Update's servers couldn't be reached",
        0x8024_001E => "Windows Update was busy or shutting down",
        0x8024_0016 => "another update is being installed. Try again in a while",
        0x8024_0020 => "Windows Update needs someone signed in at the PC",
        0x8024_A000 => "a restart is needed before more updates can be installed",
        0x8024_0017 => "this update doesn't apply to this PC",
        0x8024_000B => "the operation was cancelled",
        0x8024_0042 => "Windows Update is turned off by a policy on this PC",
        0x8007_0422 => "the Windows Update service is disabled",
        0x8024_0009 => "Windows Update is busy with another task. Try again in a minute",
        0x8007_0070 | 0x8007_0027 => "the drive is full",
        0x8024_2016 => "a restart is pending; restart Windows and try again",
        0x8002_0006 => "this Windows doesn't know that command",
        _ => "",
    };
    if msg.is_empty() {
        format!("Windows error 0x{c:08X}")
    } else {
        format!("{msg} (0x{c:08X})")
    }
}
