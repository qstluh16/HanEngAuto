//! 입력 중인 위치(글자 커서) 찾기, 비밀번호 칸 감지, 커서 앞 글자 읽기
//!  1) Windows 기본 캐럿 (메모장, 대부분의 일반 프로그램) — 빠름
//!  2) 접근성(MSAA) 캐럿 — 크롬/엣지/브레이브 등 브라우저, 화면 확대기가 쓰는 방식
//!  3) UI Automation 텍스트 커서 — 화면 읽기 프로그램이 쓰는 방식 (일렉트론 앱 등)
//!  4) 지금 입력칸의 아래 왼쪽
//! 2~4 는 다른 프로그램에 물어보는 것이라 시간이 걸릴 수 있어서 백그라운드에서 처리
use crate::core::{Rect, caret_math};
use crate::sys::{self, COMPOSING, background, class_has, class_name, focus_window, per_monitor, spawn, tick};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Mutex, mpsc};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Interface;

// ───────────────────────── 비밀번호 칸 ─────────────────────────
/// 지금 입력칸이 비밀번호 칸 (키보드 후킹에서 바로 읽음). 비밀번호 칸에서는 변환·미리보기·되돌리기를 모두 하지 않음
pub static IN_PASSWORD: AtomicBool = AtomicBool::new(false);
/// 확인하는 사이에 입력칸이 또 바뀌었으면 옛 결과는 버림
static GENERATION: AtomicU32 = AtomicU32::new(0);
thread_local! { static FOCUS_HOOK: Cell<Option<HWINEVENTHOOK>> = const { Cell::new(None) }; }

/// 입력칸이 바뀔 때마다 Windows 가 보내는 접근성 알림을 받아서, 그 칸이 "보호된(비밀번호) 칸"인지 물어봄.
/// 다른 프로그램에 아무것도 넣지 않는 방식(OUTOFCONTEXT)이고, 게임 보호 중에는 해제됨
pub fn watch_passwords(on: bool) {
    if on == FOCUS_HOOK.get().is_some() { return; }
    if on {
        let h = unsafe { SetWinEventHook(EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS, None, Some(on_focus), 0, 0, WINEVENT_OUTOFCONTEXT) };
        if h.is_invalid() { return; }
        FOCUS_HOOK.set(Some(h));
        let f = focus_window();   // 켜는 순간 이미 비밀번호 칸에 있을 수 있음
        if !f.is_invalid() { check_password(f, OBJID_CLIENT.0, 0); }
    } else if let Some(h) = FOCUS_HOOK.take() {
        let _ = unsafe { UnhookWinEvent(h) };
        GENERATION.fetch_add(1, SeqCst);
        IN_PASSWORD.store(false, SeqCst);
    }
}

unsafe extern "system" fn on_focus(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) { check_password(h, object, child); }

fn check_password(h: HWND, object: i32, child: i32) {
    let g = GENERATION.fetch_add(1, SeqCst) + 1;
    // 일반 Windows 입력칸은 창 스타일만 보면 바로 앎. 0x20 은 입력칸이 아닌 창에서는 다른 뜻이라 종류도 확인
    if !h.is_invalid() && unsafe { GetWindowLongW(h, GWL_STYLE) } & 0x20 /*ES_PASSWORD*/ != 0 && class_has(h, "edit") { IN_PASSWORD.store(true, SeqCst); return; }
    IN_PASSWORD.store(false, SeqCst);
    let h = h.0 as isize;
    spawn(move || {
        let state = || unsafe {
            let (mut acc, mut kid) = (None::<IAccessible>, VARIANT::default());
            AccessibleObjectFromEvent(HWND(h as *mut _), object as u32, child as u32, &mut acc, &mut kid).ok()?;
            i32::try_from(&acc?.get_accState(&kid).ok()?).ok()
        };
        let pw = state().is_some_and(|s| s & 0x2000_0000 /*STATE_SYSTEM_PROTECTED*/ != 0);
        if g == GENERATION.load(SeqCst) { IN_PASSWORD.store(pw, SeqCst); }
    });
}

// ───────────────────────── 커서 앞 글자 ─────────────────────────
/// 키보드 후킹 안에서 기다리므로 짧게 (후킹 제한 0.3초)
const WAIT_MS: u32 = 100;
/// 앞의 읽기가 아직 안 끝났으면 (응답 없는 앱) 기다리지 않음
static BUSY: AtomicBool = AtomicBool::new(false);

/// 서식 입력칸(RichEdit)인지. 여기서 한글을 조합하는 중에 UI Automation 으로 물으면 그 창이 통째로 멈춤 (실측: 창을 닫을 때까지 23초) → 창 메시지와 MSAA 만 씀
fn is_rich_edit(h: HWND) -> bool { class_has(h, "richedit") }

/// 커서 바로 앞에 실제로 찍힌 글자. 못 읽으면 None. Windows 가 알려 주는 한/영이 실제와 다른 컴퓨터가 있어서 단어를 바꾸기 전에 대조함.
/// 읽은 글자는 비교에만 쓰고 저장하지 않음. 비밀번호 칸에서는 부르지 않음
pub fn before_caret(count: usize) -> Option<String> {
    let focus = focus_window();
    let (own, rich) = (sys::pid_of(focus) == sys::own_pid(), is_rich_edit(focus));
    if rich || class_has(focus, "edit") {   // 입력칸은 창 메시지로 바로 읽음 (UI Automation 보다 훨씬 빠름)
        let t = from_edit(focus, count, rich);
        if t.is_some() || rich { return t; }
    }
    if own || BUSY.swap(true, SeqCst) { return None; }   // 이 프로그램 창에 UI Automation 으로 물으면 지금 이 스레드의 대답을 기다리게 됨
    let (tx, rx) = mpsc::channel();
    spawn(move || {
        let t = uia::before_caret(count as i32);
        BUSY.store(false, SeqCst);
        let _ = tx.send(t);
    });
    rx.recv_timeout(Duration::from_millis(WAIT_MS as u64)).ok().flatten()
}

fn from_edit(h: HWND, count: usize, rich: bool) -> Option<String> {
    let (mut start, mut end, mut r) = (0u32, 0u32, 0usize);
    let ask = |m: u32, w: usize, l: isize, r: &mut usize| unsafe { SendMessageTimeoutW(h, m, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, WAIT_MS / 2, Some(r)) }.0 != 0;
    if !ask(0xB0 /*EM_GETSEL*/, &mut start as *mut u32 as usize, &mut end as *mut u32 as isize, &mut r) || end == 0 || end > 100_000 { return None; }
    let end = end as usize;
    let mut b = vec![0u16; if rich { end * 2 } else { end } + 1];
    if !ask(WM_GETTEXT, b.len(), b.as_mut_ptr() as isize, &mut r) { return None; }
    b.truncate(b.iter().position(|c| *c == 0).unwrap_or(b.len()));
    if rich { let mut prev = 0; b.retain(|c| { let skip = prev == 13 && *c == 10; prev = *c; !skip }); }   // 서식 입력칸은 줄바꿈을 한 글자로 셈
    b.get(end.saturating_sub(count)..end).map(String::from_utf16_lossy)
}

/// UI Automation 은 처음 부를 때 느려서 미리 한 번 불러 둠
pub fn warm() { spawn(|| { uia::before_caret(1); }); }

// ───────────────────────── 기본 캐럿 ─────────────────────────
/// visible_only: 화면에 보이는 캐럿만 (Qt 등은 입력기 위치용으로 안 보이는 캐럿을 만들어 둠)
pub fn system_caret(visible_only: bool) -> Option<Rect> {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() { return None; }
    let g = sys::gui_info(fg)?;
    // 측정: 보이는 캐럿은 깜빡임과 상관없이 늘 1, 숨긴 캐럿은 0
    if g.hwndCaret.is_invalid() || visible_only && !g.flags.contains(GUI_CARETBLINKING) { return None; }
    let mut o = POINT::default();
    let _ = unsafe { ClientToScreen(g.hwndCaret, &mut o) };
    let r = caret_math::stretch(sys::rect(g.rcCaret), (o.x, o.y), sys::stretch(g.hwndCaret));
    (!visible_only || unclipped(g.hwndCaret, r)).then_some(r)
}

/// 캐럿이 입력칸 바깥 창들 안에 실제로 보이는지. 스크롤로 가려진 칸에 포커스가 남아 있으면 창 아래쪽 엉뚱한 자리에 한/A 표시가 떴음
fn unclipped(h: HWND, c: Rect) -> bool {
    unsafe {
        let desk = GetDesktopWindow();
        // 입력칸 자신은 빼고 바깥 창들만 (오른쪽 정렬 숫자 칸은 캐럿이 칸 오른쪽 끝 바로 밖에 있음, 실측 +10px)
        let mut p = GetAncestor(h, GA_PARENT);
        while !p.is_invalid() && p != desk {
            let Some(r) = sys::window_rect(p) else { return true };
            if !r.inflate(4, 4).contains(c.x, c.y + c.h / 2) { return false; }
            p = GetAncestor(p, GA_PARENT);
        }
    }
    true
}

/// 팝업을 붙일 기준: 입력 위치(주어진 것 → 기본 캐럿), 모르면 마우스 커서 (아래쪽에 약간 여유)
pub fn anchor(at: Option<Rect>) -> Rect {
    at.or_else(|| system_caret(false)).unwrap_or_else(|| { let (x, y) = sys::cursor_pos(); Rect::new(x + 12, y, 1, 22) })
}

/// 팝업 위치: 기준(입력 중인 글자) 바로 아래, 아래가 모자라면 위. 그 모니터 안에서만. 반드시 per_monitor 안에서 부를 것
pub fn place(w: i32, h: i32, k: f32, c: Rect) -> (i32, i32) {
    let gap = (6.0 * k) as i32;
    let wa = sys::work_area(c.x, c.y);
    let y = if c.bottom() + gap + h > wa.bottom() { c.y - h - gap } else { c.bottom() + gap };
    ((c.x - (10.0 * k) as i32).min(wa.right() - w).max(wa.x), y.min(wa.bottom() - h).max(wa.y))
}

// ───────────────────────── 캐럿 찾기 ─────────────────────────
/// 캐럿 위치를 찾아서 done 을 화면 스레드에서 호출 (못 찾으면 None). 기본 캐럿이 있으면 바로, 아니면 백그라운드에서 접근성 정보로 찾음.
/// strict: 캐럿이 분명할 때만 (입력 위치 표시용): 숨긴 캐럿·입력칸이 아닌 요소·칸 테두리로 짐작한 자리는 버림
pub fn find(strict: bool, done: impl FnOnce(Option<Rect>) + 'static) {
    let (found, hidden) = per_monitor(|| {
        let f = system_caret(strict);   // 실제 픽셀 좌표 (보조 모니터 대응)
        (f, if f.is_none() && strict { system_caret(false) } else { None })   // 안 보이는 기본 캐럿만 있음 (Qt 등)
    });
    if found.is_some() { return done(found); }

    let focus = focus_window();
    let rich = is_rich_edit(focus);
    if rich && COMPOSING.load(SeqCst) && let Some(r) = hidden {   // 조합 중에는 기본 캐럿을 잠깐 숨기지만 자리는 맞음
        return done(Some(if r.w > r.h / 4 { Rect::new(r.right(), r.y, 1, r.h) } else { r }));
    }
    if focus.is_invalid() || sys::pid_of(focus) == sys::own_pid() { return done(None); }   // 이 프로그램 창은 기본 캐럿으로 충분

    let (focus, hidden) = (focus.0 as isize, hidden.is_some());
    background(move || per_monitor(|| {
        let m = from_msaa(HWND(focus as *mut _), strict);
        let u = if rich { None } else { ask_uia(strict || m.is_some() && !hidden) };
        // 숨긴 기본 캐럿이 있으면(Qt·크롬 계열) MSAA 가 그 자리를 줄 수 있어 혼자서는 안 씀 — UIA 와 같은 자리일 때 보정에만
        let r = if hidden { u.map(|u| caret_math::refine(u, m)) } else { m.map(|m| caret_math::refine(m, u)).or(u) };
        r.map(|r| if strict && r.w <= 3 { snap(r) } else { r })
    }), done);
}

/// strict: 안 보이는 캐럿은 버림. 크롬 계열은 입력칸 밖을 클릭한 뒤에도 옛 캐럿 자리를 주지만 상태에 STATE_SYSTEM_INVISIBLE 이 붙음
fn from_msaa(h: HWND, strict: bool) -> Option<Rect> {
    unsafe {
        let mut p = std::ptr::null_mut();
        AccessibleObjectFromWindow(h, OBJID_CARET.0 as u32, &IAccessible::IID, &mut p).ok()?;
        if p.is_null() { return None; }
        let acc = IAccessible::from_raw(p);
        let me = VARIANT::from(0i32);
        if strict && i32::try_from(&acc.get_accState(&me).ok()?).ok()? & 0x8000 /*STATE_SYSTEM_INVISIBLE*/ != 0 { return None; }
        let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
        acc.accLocation(&mut x, &mut y, &mut w, &mut h, &me).ok()?;
        (!(w <= 0 && h <= 0 || x == 0 && y == 0)).then(|| Rect::new(x, y, w.max(1), h.max(1)))
    }
}

/// UI Automation 에 묻는 중이면 시작한 때 (0: 안 묻는 중)
static UIA_SINCE: AtomicU32 = AtomicU32::new(0);

/// 앞의 물음이 아직 안 끝났으면(멈춘 앱) 5초 동안은 더 묻지 않음 — 답 없는 창에 물음이 쌓이지 않게
fn ask_uia(strict: bool) -> Option<Rect> {
    let (since, now) = (UIA_SINCE.load(SeqCst), tick() | 1);
    if since != 0 && now.wrapping_sub(since) < 5000 { return None; }
    UIA_SINCE.store(now, SeqCst);
    let r = uia::caret(strict);
    let _ = UIA_SINCE.compare_exchange(now, 0, SeqCst, SeqCst);
    r
}

/// 접근성 정보가 준 자리, 그때 실제 픽셀로 찾은 자리
static SNAPPED: Mutex<Option<(Rect, Rect)>> = Mutex::new(None);

/// 접근성 정보의 캐럿 x 는 소수점을 버린 값이라 0.5~1.5px 왼쪽으로 치우칠 때가 있음 (브레이브 주소창에서 실측).
/// 그 자리 주변 몇 픽셀에서 실제로 그려진 세로선을 찾아 맞춤. 깜빡여서 안 보일 때는 같은 자리에서 찾았던 값을 씀. 읽은 픽셀은 저장하지 않음
fn snap(r: Rect) -> Rect {
    const PAD: i32 = 6;
    const ABOVE: i32 = 4;
    if r.h < 8 || r.h > 200 { return r; }
    let (w, h) = (PAD * 2 + 1, r.h + ABOVE * 2);
    let px = screen_pixels(r.x - PAD, r.y - ABOVE, w, h);
    let mut last = SNAPPED.lock().unwrap();
    if let Some((start, width)) = caret_math::find_line(&px, w as usize, h as usize, ABOVE as usize, PAD as usize) {
        let s = Rect::new(r.x - PAD + start as i32, r.y, width as i32, r.h);
        *last = Some((r, s));
        return s;
    }
    match *last { Some((raw, s)) if raw == r => s, _ => r }
}

fn screen_pixels(x: i32, y: i32, w: i32, h: i32) -> Vec<i32> {
    let mut px = vec![0i32; (w * h) as usize];
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bmp.into());
        let _ = BitBlt(dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY);
        SelectObject(dc, old);
        let mut i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut i, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
    }
    px
}

/// 지금 포커스된 입력칸의 화면 영역(실제 픽셀)을 백그라운드에서 물어서 done 을 화면 스레드에서 호출
pub fn focus_bounds(done: impl FnOnce(Option<Rect>) + 'static) { background(|| per_monitor(uia::focus_bounds), done) }

/// 옛 WPF(.NET Framework 4.7.2 이하 대상)는 글자 영역을 "창 안쪽 왼쪽 위 + 배율을 곱하지 않은 거리"로 알려 줌
/// (실측 175%: 실제 1684, 알려 준 값 1565) → 배율을 곱해 바로잡음. 4.8 대상과 .NET 8·10 은 맞게 주므로 건드리지 않음 (글자 높이로 구분)
mod old_wpf {
    use super::*;
    static LAST: Mutex<(isize, bool)> = Mutex::new((0, false));

    pub fn fix(h: HWND, r: [f64; 4], at: &IUIAutomationTextRange) -> [f64; 4] { try_fix(h, r, at).unwrap_or(r) }

    fn try_fix(h: HWND, [x, y, w, t]: [f64; 4], at: &IUIAutomationTextRange) -> Option<[f64; 4]> {
        if !is_old(h) { return None; }
        unsafe {
            let k = GetDpiForWindow(h) as f64 / 96.0;
            let size = f64::try_from(&at.GetAttributeValue(UIA_FontSizeAttributeId).ok()?).ok()?;   // pt. 글꼴이 섞여 있으면 숫자가 아님
            if k <= 1.0 || size <= 0.0 { return None; }
            let font = at.GetAttributeValue(UIA_FontNameAttributeId).ok().map(|v| variant_text(&v)).unwrap_or_default();
            let line = crate::gfx::line_ratio(&font).unwrap_or(1.33);   // 글꼴 크기 대비 한 줄 높이
            let mut o = POINT::default();
            if !caret_math::unscaled(t, size * 96.0 / 72.0 * line, k) || !ClientToScreen(h, &mut o).as_bool() { return None; }
            let (ox, oy) = (o.x as f64, o.y as f64);
            Some([(ox + (x - ox) * k).round(), (oy + (y - oy) * k).round(), w * k, t * k])
        }
    }

    fn is_old(h: HWND) -> bool {
        let mut last = LAST.lock().unwrap();
        if h.0 as isize != last.0 { *last = (h.0 as isize, class_name(h).starts_with("HwndWrapper[") && has_module(sys::pid_of(h), "wpfgfx_v0400.dll")); }
        last.1
    }

    fn has_module(pid: u32, name: &str) -> bool {
        unsafe {
            let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) else { return false };
            let mut m = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
            let mut ok = Module32FirstW(s, &mut m).is_ok();
            let mut found = false;
            while ok && !found {
                found = sys::from_wide(&m.szModule).eq_ignore_ascii_case(name);
                ok = Module32NextW(s, &mut m).is_ok();
            }
            let _ = CloseHandle(s);
            found
        }
    }
}

mod uia {
    use super::*;
    use windows::core::Result;

    thread_local! { static UIA: RefCell<Option<IUIAutomation>> = const { RefCell::new(None) }; }

    fn focused() -> Result<IUIAutomationElement> {
        unsafe {
            if UIA.with_borrow(|u| u.is_none()) { UIA.set(Some(CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?)); }
            UIA.with_borrow(|u| u.clone()).unwrap().GetFocusedElement()
        }
    }

    fn selection(el: &IUIAutomationElement) -> Option<IUIAutomationTextRange> {
        unsafe {
            let sel = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?.GetSelection().ok()?;
            (sel.Length().ok()? > 0).then(|| sel.GetElement(0).ok()).flatten()
        }
    }

    pub fn before_caret(count: i32) -> Option<String> {
        unsafe {
            let sel = selection(&focused().ok()?)?;
            let r = sel.Clone().ok()?;
            r.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &sel, TextPatternRangeEndpoint_End).ok()?;   // 조합 중인 글자가 선택으로 잡혀 있어도 그 끝부터
            r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -count).ok()?;
            Some(r.GetText(count + 8).ok()?.to_string())
        }
    }

    fn bounds(el: &IUIAutomationElement) -> Option<Rect> {
        unsafe { el.CurrentBoundingRectangle() }.ok().map(sys::rect).filter(|r| r.w > 0 && r.h > 0)
    }
    pub fn focus_bounds() -> Option<Rect> { bounds(&focused().ok()?) }

    /// [왼쪽, 위, 폭, 높이] 들. egui(크래프트 애니띵 등)는 캐럿 영역을 NaN 으로 줄 때가 많아서 쓸 수 있는 값만
    fn rects(r: &IUIAutomationTextRange) -> Vec<[f64; 4]> {
        unsafe {
            let Ok(a) = r.GetBoundingRectangles() else { return vec![] };
            if a.is_null() { return vec![]; }
            let n = SafeArrayGetUBound(a, 1).unwrap_or(-1) - SafeArrayGetLBound(a, 1).unwrap_or(0) + 1;
            let mut p = std::ptr::null_mut();
            let mut v = vec![];
            if n > 0 && SafeArrayAccessData(a, &mut p).is_ok() {
                v = std::slice::from_raw_parts(p as *const f64, n as usize).chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
                let _ = SafeArrayUnaccessData(a);
            }
            let _ = SafeArrayDestroy(a);
            v.retain(|r| r.iter().all(|x| x.is_finite()) && r[0].abs() < 1e5 && r[1].abs() < 1e5);
            v
        }
    }

    /// 글을 칠 수 있는 칸: 입력칸·문서 종류이고 읽기 전용이 아님.
    /// (Qt 는 목록 항목·카드도 '값 바꿀 수 있음'으로 알려서 그것만으로는 판단하지 않음)
    fn editable(el: &IUIAutomationElement) -> bool {
        unsafe {
            el.CurrentControlType().is_ok_and(|t| t == UIA_EditControlTypeId || t == UIA_DocumentControlTypeId)
                && !el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|v| v.CurrentIsReadOnly()).is_ok_and(|r| r.as_bool())
        }
    }

    pub fn caret(strict: bool) -> Option<Rect> {
        let el = focused().ok()?;
        if strict && !editable(&el) { return None; }   // 버튼·목록·카드·읽기 전용 페이지 등 글을 칠 수 없는 곳엔 캐럿이 없음
        if let Some(r) = selection(&el).and_then(|s| from_range(&s)) { return Some(r); }
        if strict { return None; }   // 글자 위치를 모르면 짐작해서 표시하지 않음
        bounds(&el).filter(|b| b.h < 400).map(|b| Rect::new(b.x + 6, b.y, 1, b.h))   // 글자 위치를 못 주는 입력칸이면 그 칸의 아래 왼쪽
    }

    fn from_range(sel: &IUIAutomationTextRange) -> Option<Rect> {
        unsafe {
            let tall = |h: f64| (h as i32).max(1);
            let (mut src, mut rs) = (sel.clone(), rects(sel));
            if rs.is_empty() {
                // 글자 커서는 폭이 0 이라 영역이 안 나옴 → 바로 앞 글자의 오른쪽 끝을 캐럿으로 봄
                src = sel.Clone().ok()?;
                let _ = src.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1);
                rs = rects(&src);
            }
            if let Some(last) = rs.last() {
                let [x, y, w, h] = old_wpf::fix(focus_window(), *last, sel);
                let empty = src.GetText(1).is_ok_and(|t| t.is_empty());
                return Some(Rect::new(caret_math::range_x(x, x + w, empty), y as i32, 1, tall(h)));
            }
            // 줄 맨 앞이라 앞 글자가 없음 → 바로 뒤 글자의 왼쪽 끝
            let next = sel.Clone().ok()?;
            let _ = next.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, 1);
            let [x, y, _, h] = old_wpf::fix(focus_window(), *rects(&next).first()?, &next);
            Some(Rect::new(x.round() as i32, y as i32, 1, tall(h)))
        }
    }
}

/// 글자가 든 VARIANT 의 글자 (다른 종류면 빈 글자)
fn variant_text(v: &windows::Win32::System::Variant::VARIANT) -> String {
    unsafe { let a = &v.Anonymous.Anonymous; if a.vt == windows::Win32::System::Variant::VT_BSTR { a.Anonymous.bstrVal.to_string() } else { String::new() } }
}
