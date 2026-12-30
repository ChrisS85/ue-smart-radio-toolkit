// win.rs - what Radio Viewer asks of Windows: a window nobody sees, a job that ends SqueezePlay with this program, paths an older program can read, the folder and file windows, https
use std::ffi::{c_void, OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;

#[link(name = "kernel32")]
extern "system" {
    fn GetACP() -> u32;
    fn WideCharToMultiByte(page: u32, flags: u32, wide: *const u16, wide_len: i32, out: *mut u8, out_len: i32, default: *const u8, used: *mut i32) -> i32;
    fn GetShortPathNameW(long: *const u16, short: *mut u16, len: u32) -> u32;
    fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, len: u32) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Handle, menu: Handle, instance: Handle, param: *const c_void) -> Handle;
    fn GetMessageW(message: *mut [usize; 8], window: Handle, first: u32, last: u32) -> i32;
    fn DispatchMessageW(message: *const [usize; 8]) -> isize;
    fn SystemParametersInfoW(action: u32, param: u32, out: *mut c_void, ini: u32) -> i32;
    fn GetDpiForSystem() -> u32;
    fn GetForegroundWindow() -> Handle;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn MessageBoxW(owner: Handle, text: *const u16, title: *const u16, kind: u32) -> i32;
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

fn from_wide(s: &[u16]) -> OsString {
    OsString::from_wide(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

/// The work area of the main screen: left, top, width, height in points of the window.
pub fn work_area() -> Option<(f32, f32, f32, f32)> {
    let mut r = [0i32; 4];
    const GET_WORK_AREA: u32 = 0x30;
    if unsafe { SystemParametersInfoW(GET_WORK_AREA, 0, r.as_mut_ptr() as *mut c_void, 0) } == 0 {
        return None;
    }
    let scale = (unsafe { GetDpiForSystem() } as f32 / 96.0).max(1.0);
    let r = r.map(|v| v as f32 / scale);
    Some((r[0], r[1], r[2] - r[0], r[3] - r[1]))
}

/// This program's window when it is the one in use, for the windows that open over it.
pub fn own_window() -> usize {
    unsafe {
        let (window, mut process) = (GetForegroundWindow(), 0);
        GetWindowThreadProcessId(window, &mut process);
        if process == std::process::id() { window as usize } else { 0 }
    }
}

/// A small window with a text and "OK", for what goes wrong before the program's own window is there.
pub fn message(title: &str, text: &str) {
    const ERROR_SIGN: u32 = 0x10;
    unsafe { MessageBoxW(null_mut(), wide(OsStr::new(text)).as_ptr(), wide(OsStr::new(title)).as_ptr(), ERROR_SIGN) };
}

/// A window that is never shown, for SqueezePlay to draw in: with it SqueezePlay opens none of its own, so nothing
/// flashes up, nothing stands in the taskbar and the focus stays where it is. It lives as long as this program.
/// SqueezePlay asks Windows again and again where the mouse is and takes a mouse over this window for its own: so the
/// window is far outside of every screen.
pub fn unseen_window() -> usize {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let (class, name) = (wide(OsStr::new("STATIC")), wide(OsStr::new("")));
        const POPUP: u32 = 0x8000_0000;
        let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), POPUP, 30000, 30000, 320, 240, null_mut(), null_mut(), null_mut(), null());
        let _ = send.send(window as usize);
        let mut message = [0usize; 8];
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    });
    receive.recv().unwrap_or(0)
}

/// Processes that end when this program ends, however it ends.
pub struct Job(Handle);
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    pub fn new() -> Job {
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION for 64 bit: 144 bytes, the limit flags at 16
        let mut info = [0u32; 36];
        const KILL_ON_JOB_CLOSE: u32 = 0x2000;
        const EXTENDED_LIMITS: i32 = 9;
        info[4] = KILL_ON_JOB_CLOSE;
        unsafe {
            let job = CreateJobObjectW(null(), null());
            SetInformationJobObject(job, EXTENDED_LIMITS, info.as_ptr() as *const c_void, std::mem::size_of_val(&info) as u32);
            Job(job)
        }
    }

    pub fn take(&self, child: &std::process::Child) -> bool {
        use std::os::windows::io::AsRawHandle;
        unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as Handle) != 0 }
    }
}

/// Whether a program that knows only the letters of this PC's code page can open the path.
fn is_plain(path: &Path) -> bool {
    let w = wide(path.as_os_str());
    // Lua divides its search path at ";"; the longest path below is about 110 letters and 259 is the limit
    // SqueezePlay loads no pictures and smears the screen in a folder with accents, also when the code page has them
    if w.contains(&(b';' as u16)) || w.len() > 140 || w.iter().any(|c| *c > 126) {
        return false;
    }
    const UTF8: u32 = 65001;
    const NO_BEST_FIT: u32 = 0x400;
    unsafe {
        let mut used = 0;
        GetACP() == UTF8 || (WideCharToMultiByte(0, NO_BEST_FIT, w.as_ptr(), -1, null_mut(), 0, null(), &mut used) > 0 && used == 0)
    }
}

/// The path, or Windows' short form of it, in letters that an older program reads; None when there is none.
pub fn plain_path(path: &Path) -> Option<PathBuf> {
    if is_plain(path) {
        return Some(path.to_path_buf());
    }
    let mut out = [0u16; 512];
    let long = wide(path.as_os_str());
    let n = unsafe { GetShortPathNameW(long.as_ptr(), out.as_mut_ptr(), out.len() as u32) } as usize;
    let short = PathBuf::from(from_wide(&out[..n.min(out.len())]));
    (n > 0 && n < out.len() && is_plain(&short)).then_some(short)
}

// ---- the windows for a folder and for a file -------------------------------------------------------------------------

/// The Windows window for choosing a folder, opened in `start`; None when it is closed without a choice.
pub fn pick_folder(owner: usize, start: Option<&Path>) -> Option<PathBuf> {
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, model: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(class: *const Guid, outer: *mut c_void, context: u32, interface: *const Guid, out: *mut *mut c_void) -> i32;
        fn CoTaskMemFree(p: *mut c_void);
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHCreateItemFromParsingName(path: *const u16, bind: *mut c_void, interface: *const Guid, out: *mut *mut c_void) -> i32;
    }
    // CLSID_FileOpenDialog, IID_IFileOpenDialog, IID_IShellItem
    const FILE_OPEN_DIALOG: Guid = Guid(0xDC1C_5A9C, 0xE88A, 0x4DDE, [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7]);
    const I_FILE_OPEN_DIALOG: Guid = Guid(0xD57C_7288, 0xD4AD, 0x4768, [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60]);
    const I_SHELL_ITEM: Guid = Guid(0x4382_6D1E, 0xE718, 0x42EE, [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE]);
    /// The method at `index` of a COM object's table. IFileDialog: 3 Show, 9 SetOptions, 12 SetFolder, 20 GetResult;
    /// IShellItem: 5 GetDisplayName; every object: 2 Release.
    unsafe fn method(object: *mut c_void, index: usize) -> *const c_void {
        *(*(object as *const *const *const c_void)).add(index)
    }
    unsafe fn release(object: *mut c_void) {
        let f: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(method(object, 2));
        f(object);
    }
    let start = start.map(|p| wide(p.as_os_str()));
    let mut chosen = None;
    unsafe {
        let init = CoInitializeEx(null_mut(), 0x2);
        let mut dialog: *mut c_void = null_mut();
        if CoCreateInstance(&FILE_OPEN_DIALOG, null_mut(), 1, &I_FILE_OPEN_DIALOG, &mut dialog) >= 0 && !dialog.is_null() {
            let show: unsafe extern "system" fn(*mut c_void, usize) -> i32 = std::mem::transmute(method(dialog, 3));
            let set_options: unsafe extern "system" fn(*mut c_void, u32) -> i32 = std::mem::transmute(method(dialog, 9));
            let set_folder: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 = std::mem::transmute(method(dialog, 12));
            let get_result: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 = std::mem::transmute(method(dialog, 20));
            // FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM: folders only, real ones
            set_options(dialog, 0x20 | 0x40);
            if let Some(start) = &start {
                let mut item: *mut c_void = null_mut();
                if SHCreateItemFromParsingName(start.as_ptr(), null_mut(), &I_SHELL_ITEM, &mut item) >= 0 && !item.is_null() {
                    set_folder(dialog, item);
                    release(item);
                }
            }
            let mut item: *mut c_void = null_mut();
            if show(dialog, owner) >= 0 && get_result(dialog, &mut item) >= 0 && !item.is_null() {
                let get_name: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> i32 = std::mem::transmute(method(item, 5));
                let mut name: *mut u16 = null_mut();
                const PATH_OF_THE_FILE_SYSTEM: u32 = 0x8005_8000;
                if get_name(item, PATH_OF_THE_FILE_SYSTEM, &mut name) >= 0 && !name.is_null() {
                    let len = (0..).take_while(|i| *name.add(*i) != 0).count();
                    chosen = Some(PathBuf::from(from_wide(std::slice::from_raw_parts(name, len))));
                    CoTaskMemFree(name as *mut c_void);
                }
                release(item);
            }
            release(dialog);
        }
        if init >= 0 {
            CoUninitialize();
        }
    }
    chosen
}

/// The Windows window for saving a PNG file under a name; None when it is closed without a choice.
pub fn pick_png(owner: usize, name: &str) -> Option<PathBuf> {
    // OPENFILENAMEW for 64 bit
    #[repr(C)]
    struct Ask {
        size: u32,
        owner: usize,
        instance: usize,
        filter: *const u16,
        custom: usize,
        custom_len: u32,
        filter_index: u32,
        file: *mut u16,
        file_len: u32,
        title_out: usize,
        title_len: u32,
        folder: usize,
        title: usize,
        flags: u32,
        offsets: u32,
        ending: *const u16,
        rest: [usize; 5],
    }
    #[link(name = "comdlg32")]
    extern "system" {
        fn GetSaveFileNameW(ask: *mut Ask) -> i32;
    }
    let filter = wide(OsStr::new("PNG\0*.png\0"));
    let ending = wide(OsStr::new("png"));
    let mut file = wide(OsStr::new(name));
    file.resize(1024, 0);
    const OVERWRITE_PROMPT: u32 = 0x2;
    const HIDE_READ_ONLY: u32 = 0x4;
    const KEEP_THE_FOLDER: u32 = 0x8;
    const PATH_MUST_EXIST: u32 = 0x800;
    unsafe {
        let mut ask: Ask = std::mem::zeroed();
        ask.size = std::mem::size_of::<Ask>() as u32;
        ask.owner = owner;
        ask.filter = filter.as_ptr();
        ask.file = file.as_mut_ptr();
        ask.file_len = file.len() as u32;
        ask.flags = OVERWRITE_PROMPT | HIDE_READ_ONLY | KEEP_THE_FOLDER | PATH_MUST_EXIST;
        ask.ending = ending.as_ptr();
        (GetSaveFileNameW(&mut ask) != 0).then(|| PathBuf::from(from_wide(&file)))
    }
}

// ---- https -----------------------------------------------------------------------------------------------------------

type Internet = *mut c_void;
#[link(name = "winhttp", kind = "raw-dylib")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> Internet;
    fn WinHttpSetTimeouts(h: Internet, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSetOption(h: Internet, option: u32, buffer: *const c_void, len: u32) -> i32;
    fn WinHttpConnect(session: Internet, server: *const u16, port: u16, reserved: u32) -> Internet;
    fn WinHttpOpenRequest(connect: Internet, verb: *const u16, object: *const u16, version: *const u16, referrer: *const u16, accept: *const *const u16, flags: u32) -> Internet;
    fn WinHttpSendRequest(request: Internet, headers: *const u16, headers_len: u32, optional: *const c_void, optional_len: u32, total: u32, context: usize) -> i32;
    fn WinHttpReceiveResponse(request: Internet, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(request: Internet, info: u32, name: *const u16, buffer: *mut c_void, len: *mut u32, index: *mut u32) -> i32;
    fn WinHttpQueryDataAvailable(request: Internet, len: *mut u32) -> i32;
    fn WinHttpReadData(request: Internet, buffer: *mut c_void, len: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: Internet) -> i32;
}

struct Closed(Internet);
impl Drop for Closed {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// An answer from the internet, read piece by piece.
pub struct Answer {
    pub status: u32,
    /// The lines of its head behind the first, as "Name: value".
    pub headers: Vec<String>,
    request: Closed,
    _connect: Closed,
    _session: Closed,
}

/// Asks for an address with Windows' own means, which check the site's certificate and use the system's proxy. An
/// answer that says where the page is now is followed, also from https to http.
pub fn ask(url: &str, verb: &str, headers: &str) -> Option<Answer> {
    let held = |h: Internet| (!h.is_null()).then_some(Closed(h));
    let wide = |s: &str| wide(OsStr::new(s));
    let (secure, rest) = url.strip_prefix("https://").map(|r| (true, r)).or_else(|| url.strip_prefix("http://").map(|r| (false, r)))?;
    let split = rest.find(['/', '?']).unwrap_or(rest.len());
    let (server, path) = rest.split_at(split);
    let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    let (server, port) = match server.rsplit_once(':') {
        Some((s, p)) => (s, p.parse::<u16>().ok()?),
        None => (server, if secure { 443 } else { 80 }),
    };
    const AUTOMATIC_PROXY: u32 = 4;
    const SECURE: u32 = 0x0080_0000;
    const REDIRECT_POLICY: u32 = 88;
    const ALWAYS: u32 = 2;
    const STATUS_AS_NUMBER: u32 = 19 | 0x2000_0000;
    const ALL_AS_LINES: u32 = 22;
    unsafe {
        let session = held(WinHttpOpen(null(), AUTOMATIC_PROXY, null(), null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000);
        WinHttpSetOption(session.0, REDIRECT_POLICY, &ALWAYS as *const u32 as *const c_void, 4);
        let connect = held(WinHttpConnect(session.0, wide(server).as_ptr(), port, 0))?;
        let request = held(WinHttpOpenRequest(connect.0, wide(verb).as_ptr(), wide(&path).as_ptr(), null(), null(), null(), if secure { SECURE } else { 0 }))?;
        let head = wide(headers);
        let all = u32::MAX; // the headers end with a zero
        if WinHttpSendRequest(request.0, if headers.is_empty() { null() } else { head.as_ptr() }, if headers.is_empty() { 0 } else { all }, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return None;
        }
        let (mut status, mut len) = (0u32, 4u32);
        if WinHttpQueryHeaders(request.0, STATUS_AS_NUMBER, null(), &mut status as *mut u32 as *mut c_void, &mut len, null_mut()) == 0 {
            return None;
        }
        let mut len = 0u32;
        WinHttpQueryHeaders(request.0, ALL_AS_LINES, null(), null_mut(), &mut len, null_mut());
        let mut text = vec![0u16; len as usize / 2 + 1];
        len = text.len() as u32 * 2;
        WinHttpQueryHeaders(request.0, ALL_AS_LINES, null(), text.as_mut_ptr() as *mut c_void, &mut len, null_mut());
        let headers = from_wide(&text).to_string_lossy().split("\r\n").skip(1).filter(|l| l.contains(':')).map(str::to_string).collect();
        Some(Answer { status, headers, request, _connect: connect, _session: session })
    }
}

impl Answer {
    /// The next piece, as soon as there is one: reading alone would wait until the buffer is full. None at the end or
    /// when the connection broke off.
    pub fn read(&mut self, buffer: &mut [u8]) -> Option<usize> {
        let (mut there, mut read) = (0u32, 0u32);
        let good = unsafe {
            WinHttpQueryDataAvailable(self.request.0, &mut there) != 0
                && there > 0
                && WinHttpReadData(self.request.0, buffer.as_mut_ptr() as *mut c_void, there.min(buffer.len() as u32), &mut read) != 0
        };
        (good && read > 0).then_some(read as usize)
    }
}
