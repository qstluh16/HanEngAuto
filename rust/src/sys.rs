//! Windows 함수 감싸기: 창·배율·레지스트리·한/영 상태·키 보내기·뒷일 처리
use crate::core::Rect;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Condvar, LazyLock, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

// ───────────────────────── 글자와 시각 ─────────────────────────
pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
pub fn from_wide(b: &[u16]) -> String { String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]) }
pub fn utf16_len(s: &str) -> usize { s.encode_utf16().count() }

/// 지금 시각 (%Y %m %d %H %M %S 만)
pub fn now(f: &str) -> String {
    let t = unsafe { GetLocalTime() };
    f.replace("%Y", &format!("{:04}", t.wYear)).replace("%m", &format!("{:02}", t.wMonth)).replace("%d", &format!("{:02}", t.wDay))
     .replace("%H", &format!("{:02}", t.wHour)).replace("%M", &format!("{:02}", t.wMinute)).replace("%S", &format!("{:02}", t.wSecond))
}

pub fn tick() -> u32 { unsafe { GetTickCount() } }

/// 자동 시험용: HANENG_TEST=1 로 실행하면 이 프로그램이 보낸 것이 아닌 가짜 키 입력도 실제 입력처럼 처리
pub static TEST_MODE: LazyLock<bool> = LazyLock::new(|| std::env::var("HANENG_TEST").is_ok_and(|v| v == "1"));

// ───────────────────────── 창 ─────────────────────────
pub fn rect(r: RECT) -> Rect { Rect::ltrb(r.left, r.top, r.right, r.bottom) }
pub fn to_rect(r: Rect) -> RECT { RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() } }

pub fn class_name(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
pub fn class_has(h: HWND, part: &str) -> bool { class_name(h).to_ascii_lowercase().contains(part) }
pub fn window_rect(h: HWND) -> Option<Rect> { let mut r = RECT::default(); unsafe { GetWindowRect(h, &mut r) }.ok().map(|_| rect(r)) }
pub fn client_rect(h: HWND) -> Rect { let mut r = RECT::default(); let _ = unsafe { GetClientRect(h, &mut r) }; rect(r) }
pub fn pid_of(h: HWND) -> u32 { let mut p = 0; unsafe { GetWindowThreadProcessId(h, Some(&mut p)) }; p }
pub fn own_pid() -> u32 { std::process::id() }
pub fn cursor_pos() -> (i32, i32) { let mut p = POINT::default(); let _ = unsafe { GetCursorPos(&mut p) }; (p.x, p.y) }

pub fn gui_info(h: HWND) -> Option<GUITHREADINFO> {
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(h, None), &mut g) }.ok().map(|_| g)
}

/// 지금 키보드 입력을 받는 창
pub fn focus_window() -> HWND {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() { return fg; }
    match gui_info(fg) { Some(g) if !g.hwndFocus.is_invalid() => g.hwndFocus, _ => fg }
}

pub fn module() -> HINSTANCE { unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }.unwrap_or_default().into() }

pub fn vk_to_char(vk: i32) -> u32 { unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) & 0xFFFF } }
pub fn key_down(vk: i32) -> bool { unsafe { GetAsyncKeyState(vk) < 0 } }
pub fn caps_on() -> bool { unsafe { GetKeyState(0x14) & 1 != 0 } }

/// 이 키(+Shift)가 지금 자판에서 입력하는 글자. 없으면 ""
pub fn key_char(vk: i32, shift: bool) -> String {
    let mut state = [0u8; 256];
    if shift { state[0x10] = 0x80; }
    let mut b = [0u16; 8];
    let n = unsafe { ToUnicode(vk as u32, 0, Some(&state), &mut b, 4 /*키보드 상태를 바꾸지 않음*/) };
    if n == 1 && b[0] >= 32 { String::from_utf16_lossy(&b[..1]) } else { String::new() }
}

// ───────────────────────── 배율 ─────────────────────────
struct DpiScope(DPI_AWARENESS_CONTEXT);
impl Drop for DpiScope { fn drop(&mut self) { if !self.0.0.is_null() { unsafe { SetThreadDpiAwarenessContext(self.0) }; } } }

/// 이 안에서는 모든 좌표가 실제 픽셀 기준 (모니터마다 배율이 달라도). 안에서 만든 창은 모니터별 배율 창이 됨
pub fn per_monitor<T>(f: impl FnOnce() -> T) -> T {
    let _old = DpiScope(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) });
    f()
}

fn monitor_dpi(m: HMONITOR) -> Option<u32> {
    let (mut x, mut y) = (0, 0);
    unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.ok().filter(|_| x > 0).map(|_| x)
}

/// 그 점이 있는 모니터의 배율 (1.0 = 100%)
pub fn scale_at(x: i32, y: i32) -> f32 {
    let m = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    monitor_dpi(m).unwrap_or_else(|| unsafe { GetDpiForSystem() }) as f32 / 96.0
}

/// 배율을 직접 처리하지 않는 창을 Windows 가 늘리거나 줄여 그리는 비율 (직접 처리하는 창은 1)
pub fn stretch(h: HWND) -> f64 {
    unsafe {
        let own = GetDpiForWindow(h);
        match monitor_dpi(MonitorFromWindow(GetAncestor(h, GA_ROOT), MONITOR_DEFAULTTONEAREST)) { Some(x) if own > 0 => x as f64 / own as f64, _ => 1.0 }
    }
}

/// (모니터 전체, 작업 표시줄을 뺀 영역)
pub fn monitor_areas(m: HMONITOR) -> (Rect, Rect) {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(m, &mut i) };
    (rect(i.rcMonitor), rect(i.rcWork))
}
pub fn work_area(x: i32, y: i32) -> Rect { monitor_areas(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) }).1 }

// ───────────────────────── 레지스트리 ─────────────────────────
pub struct Key(HKEY);
impl Drop for Key { fn drop(&mut self) { let _ = unsafe { RegCloseKey(self.0) }; } }
impl Key {
    pub fn open(root: HKEY, path: &str) -> Option<Key> {
        let mut k = HKEY::default();
        unsafe { RegOpenKeyExW(root, PCWSTR(wide(path).as_ptr()), None, KEY_READ, &mut k) }.ok().ok().map(|_| Key(k))
    }
    pub fn create(path: &str) -> windows::core::Result<Key> {
        let mut k = HKEY::default();
        unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(wide(path).as_ptr()), None, None, REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut k, None) }.ok()?;
        Ok(Key(k))
    }
    pub fn bytes(&self, name: &str) -> Option<Vec<u8>> {
        let n = wide(name);
        let mut size = 0u32;
        unsafe { RegQueryValueExW(self.0, PCWSTR(n.as_ptr()), None, None, None, Some(&mut size)) }.ok().ok()?;
        let mut b = vec![0u8; size as usize];
        unsafe { RegQueryValueExW(self.0, PCWSTR(n.as_ptr()), None, None, Some(b.as_mut_ptr()), Some(&mut size)) }.ok().ok()?;
        b.truncate(size as usize);
        Some(b)
    }
    pub fn string(&self, name: &str) -> Option<String> {
        self.bytes(name).map(|b| from_wide(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
    }
    pub fn dword(&self, name: &str) -> Option<u32> { self.bytes(name)?.get(..4).map(|b| u32::from_le_bytes(b.try_into().unwrap())) }
    pub fn set(&self, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> windows::core::Result<()> { unsafe { RegSetValueExW(self.0, PCWSTR(wide(name).as_ptr()), None, kind, Some(data)) }.ok() }
    pub fn set_string(&self, name: &str, v: &str) -> windows::core::Result<()> { self.set(name, REG_SZ, &wide(v).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>()) }
    pub fn delete(&self, name: &str) { let _ = unsafe { RegDeleteValueW(self.0, PCWSTR(wide(name).as_ptr())) }; }
    pub fn subkeys(&self) -> Vec<String> {
        let mut l = vec![];
        loop {
            let mut b = [0u16; 256];
            let mut n = 256;
            if unsafe { RegEnumKeyExW(self.0, l.len() as u32, Some(windows::core::PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None) }.is_err() { return l; }
            l.push(String::from_utf16_lossy(&b[..n as usize]));
        }
    }
}

// ───────────────────────── 한/영 상태 ─────────────────────────
pub mod ime {
    use super::*;
    const WM_IME_CONTROL: u32 = 0x283;

    thread_local! {
        static WHY: Cell<Option<&'static str>> = const { Cell::new(None) };
        static ADMIN: Cell<bool> = const { Cell::new(false) };
    }
    /// 한/영을 모를 때(-1) 그 이유
    pub fn why() -> Option<&'static str> { WHY.get() }
    /// 마지막으로 확인한 창이 관리자 권한으로 실행된 프로그램이라 Windows 가 막았음.
    /// 이런 창에는 키 입력을 보지도 보내지도 못하므로 이 프로그램도 관리자 권한으로 실행해야 함
    pub fn admin_window() -> bool { ADMIN.get() }

    fn layout_list() -> Vec<isize> {
        let mut l = [HKL::default(); 16];
        let n = unsafe { GetKeyboardLayoutList(Some(&mut l)) };
        l[..(n.max(0) as usize).min(16)].iter().map(|h| h.0 as isize).collect()
    }
    /// 설치된 키보드 번호 목록 (진단용, 0412 = 한국어)
    pub fn layouts() -> String { layout_list().iter().map(|h| format!("{:08X}", *h as u32)).collect::<Vec<_>>().join(", ") }
    /// 설치된 한국어 키보드
    pub fn korean_layout() -> Option<isize> { layout_list().into_iter().find(|h| h & 0xFFFF == 0x0412) }
    pub fn is_korean(tid: u32) -> bool { unsafe { GetKeyboardLayout(tid) }.0 as isize & 0xFFFF == 0x0412 }

    /// (한/영을 물어볼 창, 키보드 입력을 받는 창)
    fn window() -> (HWND, HWND) {
        let none = HWND::default();
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_invalid() { return (none, none); }
        if !is_korean(unsafe { GetWindowThreadProcessId(fg, None) }) {
            WHY.set(Some(if korean_layout().is_none() { "이 컴퓨터에 한국어 키보드가 없음 (Windows 설정 → 언어에서 추가)" } else { "한국어 입력기가 아님 (Win + Space 로 한국어 선택)" }));
            return (none, fg);
        }
        // 설정·계산기 같은 UWP 앱과 시작 메뉴 검색은 바깥 틀만 보여서 늘 "영문"으로 읽힘 → 모름으로 처리 (그 가짜 영문을 기억해 다른 창까지 영어로 바꾸던 문제)
        if matches!(class_name(fg).as_str(), "ApplicationFrameWindow" | "Windows.UI.Core.CoreWindow") {
            WHY.set(Some("설정·시작 메뉴 같은 Windows 기본 창에서는 동작하지 않음"));
            return (none, fg);
        }
        WHY.set(Some("이 창의 한/영 상태를 읽을 수 없음"));
        let focus = match gui_info(fg) { Some(g) if !g.hwndFocus.is_invalid() => g.hwndFocus, _ => fg };
        let ime = unsafe { ImmGetDefaultIMEWnd(focus) };
        (if ime.is_invalid() { unsafe { ImmGetDefaultIMEWnd(fg) } } else { ime }, focus)
    }

    fn ask(ime: HWND, what: usize, value: isize) -> Option<usize> {
        let mut r = 0usize;
        unsafe { SetLastError(WIN32_ERROR(0)) };
        (unsafe { SendMessageTimeoutW(ime, WM_IME_CONTROL, WPARAM(what), LPARAM(value), SMTO_ABORTIFHUNG, 100, Some(&mut r)) }.0 != 0).then_some(r)
    }

    /// (-1: 알 수 없음/한국어 아님, 0: 영문, 1: 한글 / 키보드 입력을 받는 창)
    pub fn mode_and_focus() -> (i32, HWND) {
        let (ime, focus) = window();
        ADMIN.set(false);
        if ime.is_invalid() { return (-1, focus); }
        match ask(ime, 1 /*IMC_GETCONVERSIONMODE*/, 0) {
            Some(m) => ((m & 1) as i32, focus),
            None => {
                if unsafe { GetLastError() } == ERROR_ACCESS_DENIED { ADMIN.set(true); WHY.set(Some("관리자 권한으로 실행된 창이라 동작할 수 없음")); }
                (-1, focus)
            }
        }
    }
    pub fn mode() -> i32 { mode_and_focus().0 }

    pub fn set_mode(hangul: bool) -> bool {
        let (ime, _) = window();
        if ime.is_invalid() { return false; }
        let Some(cur) = ask(ime, 1, 0) else { return false };
        ask(ime, 2 /*IMC_SETCONVERSIONMODE*/, if hangul { cur | 1 } else { cur & !1 } as isize).is_some()
    }
}

// ───────────────────────── 키 입력 보내기 ─────────────────────────
/// 이 프로그램이 보낸 키라는 표시 'HENG'
pub const TAG: usize = 0x48454E47;

#[derive(Default)]
pub struct Input(Vec<INPUT>);

impl Input {
    fn push(&mut self, vk: u16, scan: u16, flags: u32) {
        self.0.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: KEYBD_EVENT_FLAGS(flags), time: 0, dwExtraInfo: TAG } } });
    }
    /// 오른쪽 Ctrl/Alt, Windows 키, 방향키 등은 "확장 키" 표시가 있어야 그 키로 인식됨.
    /// 없으면 오른쪽 Alt 를 떼는 신호가 왼쪽 Alt 를 떼는 것으로 처리되어 오른쪽 Alt 가 눌린 채로 남았음
    fn vk(&mut self, vk: i32, flags: u32) {
        let ext = matches!(vk, 0xA3 | 0xA5 | 0x5B | 0x5C | 0x21..=0x28 | 0x2D | 0x2E | 0x6F | 0x90);
        self.push(vk as u16, unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16, flags | ext as u32);
    }
    pub fn down(&mut self, vk: i32) { self.vk(vk, 0) }
    pub fn up(&mut self, vk: i32) { self.vk(vk, 2) }
    pub fn key(&mut self, vk: i32) { self.keys(vk, 1) }
    pub fn keys(&mut self, vk: i32, times: usize) { for _ in 0..times { self.down(vk); self.up(vk); } }
    pub fn text(&mut self, s: &str) { for c in s.encode_utf16() { self.push(0, c, 4); self.push(0, c, 6); } }
    pub fn send(&self) { unsafe { SendInput(&self.0, size_of::<INPUT>() as i32) }; }
}

// ───────────────────────── 나중에 할 일 / 뒷일 ─────────────────────────
type Job = Box<dyn FnOnce() + Send>;
const WM_RUN: u32 = WM_APP + 1;
static INVOKER: AtomicIsize = AtomicIsize::new(0);
static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());

/// 화면 스레드에서만 부르는 일들 (Send 가 아니어도 됨)
type Callback = Box<dyn FnOnce(Box<dyn std::any::Any + Send>)>;
thread_local! {
    static WAITING: RefCell<(usize, HashMap<usize, Callback>)> = RefCell::default();
    static TIMERS: RefCell<HashMap<usize, (std::rc::Rc<dyn Fn()>, bool)>> = RefCell::default();
}

/// 오류가 나도 프로그램이 멈추지 않게 (C# 판의 try/catch). 어디서 났는지는 log.txt 에
pub fn guard<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|_| crate::store::log(format!("{what}: 오류 (바로 위 줄)"))).ok()
}

unsafe extern "system" fn invoker_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_RUN {
        loop {
            let job = JOBS.lock().unwrap().pop_front();
            let Some(job) = job else { break };
            guard("invoke", job);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// 화면 스레드에서 한 번 부름
pub fn start_invoker() {
    unsafe {
        let c = WNDCLASSW { lpfnWndProc: Some(invoker_proc), hInstance: module(), lpszClassName: w!("HanEngAuto_Invoker"), ..Default::default() };
        RegisterClassW(&c);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), c.lpszClassName, None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module()), None).unwrap_or_default();
        INVOKER.store(h.0 as isize, Ordering::SeqCst);
    }
}

/// 화면 스레드의 다음 차례에 실행 (어느 스레드에서나 부를 수 있음)
pub fn post(job: impl FnOnce() + Send + 'static) {
    JOBS.lock().unwrap().push_back(Box::new(job));
    let _ = unsafe { PostMessageW(Some(HWND(INVOKER.load(Ordering::SeqCst) as *mut _)), WM_RUN, WPARAM(0), LPARAM(0)) };
}

fn wait_for(done: Callback) -> usize {
    WAITING.with_borrow_mut(|(n, map)| { *n += 1; map.insert(*n, done); *n })
}
fn finish(id: usize, v: Box<dyn std::any::Any + Send>) {
    let done = WAITING.with_borrow_mut(|(_, map)| map.remove(&id));
    if let Some(done) = done { done(v); }
}

/// 화면 스레드에서 부름: 다음 차례에 실행
pub fn defer(f: impl FnOnce() + 'static) {
    let id = wait_for(Box::new(move |_| f()));
    post(move || finish(id, Box::new(())));
}

/// work 를 다른 스레드에서 하고 결과를 화면 스레드의 done 에 넘김
pub fn background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
    let id = wait_for(Box::new(move |v| if let Ok(v) = v.downcast::<T>() { done(*v) }));
    spawn(move || { let v = work(); post(move || finish(id, Box::new(v))); });
}

static POOL: (Mutex<(VecDeque<Job>, usize)>, Condvar) = (Mutex::new((VecDeque::new(), 0)), Condvar::new());

/// 쉬는 스레드가 있으면 거기서, 없으면 새로 만들어서 실행 (응답 없는 앱에 물은 스레드가 멈춰 있어도 다음 일이 밀리지 않음)
pub fn spawn(job: impl FnOnce() + Send + 'static) {
    let mut q = POOL.0.lock().unwrap();
    q.0.push_back(Box::new(job));
    if q.1 >= q.0.len() { POOL.1.notify_one(); return; }
    drop(q);
    std::thread::spawn(|| {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        loop {
            let mut q = POOL.0.lock().unwrap();
            while q.0.is_empty() {
                q.1 += 1;
                q = POOL.1.wait(q).unwrap();
                q.1 -= 1;
            }
            let job = q.0.pop_front().unwrap();
            drop(q);
            guard("뒷일", job);
        }
    });
}

unsafe extern "system" fn timer_proc(_h: HWND, _m: u32, id: usize, _t: u32) {
    let f = TIMERS.with_borrow_mut(|t| {
        let once = t.get(&id)?.1;
        if once { let _ = unsafe { KillTimer(None, id) }; t.remove(&id).map(|x| x.0) } else { t.get(&id).map(|x| x.0.clone()) }
    });
    if let Some(f) = f { guard("timer", || f()); }
}

/// 화면 스레드 타이머. 없어지면 저절로 멈춤.
/// (번호, 동작): Windows 는 끝난 타이머의 번호를 다른 타이머에 다시 줌 → 동작까지 같아야 내 타이머
pub struct Timer(RefCell<(usize, std::rc::Weak<dyn Fn()>)>);
impl Default for Timer { fn default() -> Self { Timer(RefCell::new((0, std::rc::Weak::<fn()>::new()))) } }
impl Timer {
    pub fn is_on(&self) -> bool {
        let (id, mine) = &*self.0.borrow();
        TIMERS.with_borrow(|t| t.get(id).is_some_and(|x| std::ptr::addr_eq(std::rc::Rc::as_ptr(&x.0), mine.as_ptr())))
    }
    pub fn stop(&self) {
        if !self.is_on() { return; }
        let id = self.0.borrow().0;
        let _ = unsafe { KillTimer(None, id) };
        let _gone = TIMERS.with_borrow_mut(|t| t.remove(&id));
    }
    fn set(&self, ms: u32, once: bool, f: impl Fn() + 'static) {
        self.stop();
        let f: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(f);
        let id = unsafe { SetTimer(None, 0, ms, Some(timer_proc)) };
        *self.0.borrow_mut() = (id, std::rc::Rc::downgrade(&f));
        let _old = TIMERS.with_borrow_mut(|t| t.insert(id, (f, once)));
    }
    pub fn every(&self, ms: u32, f: impl Fn() + 'static) { self.set(ms, false, f) }
    /// 한 번만. 다시 부르면 처음부터 셈
    pub fn after(&self, ms: u32, f: impl Fn() + 'static) { self.set(ms, true, f) }
}
impl Drop for Timer { fn drop(&mut self) { self.stop(); } }

/// 묶어 두지 않는 한 번짜리 타이머
pub fn after(ms: u32, f: impl FnOnce() + 'static) {
    let f = Cell::new(Some(f));
    std::mem::forget(Timer::default().tap(|t| t.after(ms, move || if let Some(f) = f.take() { f() })));
}
trait Tap: Sized { fn tap(self, f: impl FnOnce(&Self)) -> Self { f(&self); self } }
impl Tap for Timer {}

/// 지금 한글을 조합 중 (WPF 는 이때 I 커서 대신 조합 중인 글자가 통째로 깜빡임)
pub static COMPOSING: AtomicBool = AtomicBool::new(false);
/// 설정 창에서 단축키를 입력받는 중: 키보드 처리를 잠시 멈춤
pub static CAPTURING: AtomicBool = AtomicBool::new(false);

pub fn is_admin() -> bool { unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() }

// ───────────────────────── 창 만들기 ─────────────────────────
/// 메시지를 받아 처리했으면 Some(결과)
pub type Handler = std::rc::Rc<dyn Fn(HWND, u32, WPARAM, LPARAM) -> Option<LRESULT>>;
thread_local! { static WINDOWS: RefCell<HashMap<isize, Handler>> = RefCell::default(); }

unsafe extern "system" fn window_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let f = WINDOWS.with_borrow(|t| t.get(&(h.0 as isize)).cloned());
    let r = f.and_then(|f| guard("창", || f(h, m, w, l)).flatten());
    if m == WM_NCDESTROY { let _gone = WINDOWS.with_borrow_mut(|t| t.remove(&(h.0 as isize))); }
    r.unwrap_or_else(|| unsafe { DefWindowProcW(h, m, w, l) })
}

/// 창 하나. at 은 (x, y, 폭, 높이), 부모가 있으면 부모 안 좌표. 처리기는 만든 뒤부터 불림
pub fn window(title: &str, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE, at: Rect, parent: Option<HWND>, f: Handler) -> HWND {
    static ONCE: std::sync::Once = std::sync::Once::new();
    unsafe {
        ONCE.call_once(|| {
            let c = WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: module(), lpszClassName: w!("HanEngAuto_Window"),
                                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hIcon: app_icon(), ..Default::default() };
            RegisterClassW(&c);
        });
        let t = wide(title);
        match CreateWindowExW(ex, w!("HanEngAuto_Window"), PCWSTR(t.as_ptr()), style, at.x, at.y, at.w, at.h, parent, None, Some(module()), None) {
            Ok(h) => { WINDOWS.with_borrow_mut(|m| m.insert(h.0 as isize, f)); h }
            Err(e) => { crate::store::log(format!("창 만들기: {e}")); HWND::default() }
        }
    }
}

thread_local! { static OLD: RefCell<HashMap<isize, WNDPROC>> = RefCell::default(); }

unsafe extern "system" fn control_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let id = h.0 as isize;
    let old = OLD.with_borrow(|t| t.get(&id).copied().flatten());
    let f = WINDOWS.with_borrow(|t| t.get(&id).cloned());
    let r = f.and_then(|f| guard("부품", || f(h, m, w, l)).flatten());
    if m == WM_NCDESTROY {
        let _gone = WINDOWS.with_borrow_mut(|t| t.remove(&id));
        OLD.with_borrow_mut(|t| t.remove(&id));
    }
    r.unwrap_or_else(|| unsafe { CallWindowProcW(old, h, m, w, l) })
}

/// Windows 기본 부품(EDIT, LISTBOX 등)을 만들고 메시지를 f 가 먼저 받음 (None 이면 원래대로)
pub fn control(class: &str, text: &str, style: WINDOW_STYLE, parent: HWND, f: Handler) -> HWND {
    let (c, t) = (wide(class), wide(text));
    match unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), PCWSTR(c.as_ptr()), PCWSTR(t.as_ptr()), style | WS_CHILD, 0, 0, 0, 0, Some(parent), None, Some(module()), None) } {
        Ok(h) => {
            let id = h.0 as isize;
            WINDOWS.with_borrow_mut(|m| m.insert(id, f));
            OLD.with_borrow_mut(|m| m.insert(id, unsafe { std::mem::transmute::<isize, WNDPROC>(GetWindowLongPtrW(h, GWLP_WNDPROC)) }));
            unsafe { SetWindowLongPtrW(h, GWLP_WNDPROC, control_proc as *const () as isize) };
            h
        }
        Err(e) => { crate::store::log(format!("{class} 만들기: {e}")); HWND::default() }
    }
}

pub fn app_icon() -> HICON { unsafe { LoadIconW(Some(module()), PCWSTR(1 as *const u16)) }.unwrap_or_default() }
pub fn lo(l: LPARAM) -> i32 { (l.0 & 0xFFFF) as i16 as i32 }
pub fn hi(l: LPARAM) -> i32 { (l.0 >> 16 & 0xFFFF) as i16 as i32 }

#[cfg(test)]
mod tests {
    use super::*;

    /// 끝난 타이머의 번호가 다른 타이머에 다시 쓰여도 헷갈리지 않음
    #[test]
    fn reused_timer_id() {
        let (old, new) = (Timer::default(), Timer::default());
        old.after(60_000, || {});
        let id = old.0.borrow().0;
        unsafe { timer_proc(HWND::default(), 0, id, 0) };   // old 가 끝남
        new.every(60_000, || {});
        let real = new.0.borrow().0;
        let job = TIMERS.with_borrow_mut(|t| t.remove(&real)).unwrap();
        TIMERS.with_borrow_mut(|t| t.insert(id, job));      // Windows 가 같은 번호를 다시 준 상황
        new.0.borrow_mut().0 = id;
        assert!(!old.is_on() && new.is_on());
        old.stop();
        assert!(new.is_on());
        let _ = unsafe { KillTimer(None, real) };
    }
}
