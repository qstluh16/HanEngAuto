//! 설정 창에 쓰는 색과 부품 (스위치, 버튼, 고르기 상자, 글자·숫자 칸, 목록, 한 줄, 스크롤 화면)
//!
//! 누르는 부품은 모두 진짜 Windows 창이라 Tab 키와 화면 읽기 프로그램이 그대로 동작함. 모양만 직접 그림.
use crate::core::Rect;
use crate::gfx::{self, Box4, Color, G, Shape, rgb};
use crate::sys::{self, control, from_wide, guard, hi, lo, rect, to_rect, wide};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, w};

pub type Act = Rc<dyn Fn()>;
const CHILD: WINDOW_STYLE = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_CLIPCHILDREN.0);
/// 부모에게 온 색·그리기 물음을 그 부품에게 돌려줄 때 더하는 번호
const REFLECT: u32 = WM_APP + 0x1000;
/// Tab 으로 옮긴 부품이 보이게 스크롤하라는 요청
const WM_REVEAL: u32 = WM_APP + 7;

// ───────────────────────── 색 ─────────────────────────
pub mod theme {
    use super::*;
    thread_local! { static DARK: Cell<bool> = const { Cell::new(false) }; }
    pub fn dark() -> bool { DARK.get() }
    macro_rules! colors { ($($n:ident $l:literal $d:literal)*) => { $(pub fn $n() -> Color { rgb(if dark() { $d } else { $l }) })* } }
    colors! {
        bg 0xFFFFFF 0x1B1D22   side 0xF4F5F7 0x15171B   ink 0x15181E 0xECEEF2   sub 0x5D6573 0xA0A7B4   line 0xE6E8EC 0x2E3139
        blue 0x2563EB 0x5B8CFF   on_blue 0xFFFFFF 0x0C1220   soft 0xE8EFFE 0x22304F   off 0xC5CAD3 0x4A4F5A   key 0xF4F5F7 0x262930   dim 0xA9AFBA 0x5F6572
    }

    /// mode 0: 윈도우 설정 따름, 1: 밝게, 2: 어둡게
    pub fn want_dark(mode: i32) -> bool {
        if mode != 0 { return mode == 2; }
        sys::Key::open(windows::Win32::System::Registry::HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").and_then(|k| k.dword("AppsUseLightTheme")) == Some(0)
    }
    pub fn apply(mode: i32) { DARK.set(want_dark(mode)); }

    /// 창의 제목 표시줄도 같은 색으로
    pub fn title(h: HWND) {
        let on = dark() as i32;
        let _ = unsafe { windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const on).cast(), 4) };
    }
    /// 스크롤 막대를 어두운 색으로
    pub fn bars(h: HWND) { if dark() { let _ = unsafe { SetWindowTheme(h, w!("DarkMode_Explorer"), None) }; } }
}
pub fn colorref(c: Color) -> COLORREF { COLORREF((c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF) }

// ───────────────────────── 글꼴과 글자 ─────────────────────────
pub struct Face { pub h: HFONT, pub height: i32 }
impl Drop for Face { fn drop(&mut self) { let _ = unsafe { DeleteObject(self.h.into()) }; } }
impl Face {
    pub fn new(px: f32, bold: bool) -> Rc<Face> {
        unsafe {
            let h = CreateFontW(-(px.round() as i32), 0, 0, 0, if bold { 700 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, DEFAULT_QUALITY, 0, w!("Malgun Gothic"));
            let mut t = TEXTMETRICW::default();
            with_dc(h, |dc| { let _ = GetTextMetricsW(dc, &mut t); });
            Rc::new(Face { h, height: t.tmHeight.max(1) })
        }
    }
}

fn with_dc<T>(f: HFONT, work: impl FnOnce(HDC) -> T) -> T {
    unsafe {
        let dc = GetDC(None);
        let old = SelectObject(dc, f.into());
        let r = work(dc);
        SelectObject(dc, old);
        ReleaseDC(None, dc);
        r
    }
}
/// 한 줄 글자의 폭
pub fn measure(f: &Face, s: &str) -> i32 {
    let t: Vec<u16> = s.encode_utf16().collect();
    let mut z = SIZE::default();
    with_dc(f.h, |dc| { let _ = unsafe { GetTextExtentPoint32W(dc, &t, &mut z) }; });
    z.cx
}
/// 버튼처럼 양옆에 숨 쉴 틈을 둔 폭
fn padded(f: &Face, s: &str) -> i32 { measure(f, s) + f.height * 5 / 12 }
/// 폭 w 에서 줄을 바꿨을 때의 높이
pub fn measure_wrapped(f: &Face, s: &str, w: i32) -> i32 {
    let (mut t, mut r) = (wide(s), RECT { right: w, ..Default::default() });
    let n = t.len() - 1;
    with_dc(f.h, |dc| unsafe { DrawTextW(dc, &mut t[..n], &mut r, DT_CALCRECT | WRAP) });
    r.bottom
}
pub const WRAP: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_WORDBREAK.0 | DT_NOPREFIX.0);
pub const ONE: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_SINGLELINE.0 | DT_NOPREFIX.0 | DT_END_ELLIPSIS.0);
pub const MID: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_SINGLELINE.0 | DT_NOPREFIX.0 | DT_VCENTER.0);

/// 한 창의 글꼴들. 창이 뜬 모니터의 배율에 맞춰 픽셀 단위로 만듦
pub struct Fonts { pub k: f32, pub base: Rc<Face>, pub bold: Rc<Face>, pub small: Rc<Face>, pub title: Rc<Face>, pub state: Rc<Face>, pub input: Rc<Face> }
impl Fonts {
    pub fn new(k: f32) -> Rc<Fonts> {
        let f = |pt: f32, b| Face::new(pt * 96.0 / 72.0 * k, b);
        Rc::new(Fonts { k, base: f(10.5, false), bold: f(10.5, true), small: f(9.5, false), title: f(16.0, true), state: f(14.0, true), input: f(11.5, false) })
    }
}
/// 배치할 때 쓰는 것: 글꼴(배율)과 한 줄의 너비
#[derive(Clone)]
pub struct Ctx { pub f: Rc<Fonts>, pub row_w: i32 }
impl Ctx { pub fn s(&self, v: f32) -> i32 { (v * self.f.k).round_ties_even() as i32 } }

// ───────────────────────── 그리기 ─────────────────────────
pub struct Canvas { pub dc: HDC, pub r: Rect }
impl Canvas {
    pub fn fill(&self, r: Rect, c: Color) { unsafe { SetDCBrushColor(self.dc, colorref(c)); FillRect(self.dc, &to_rect(r), HBRUSH(GetStockObject(DC_BRUSH).0)) }; }
    pub fn text(&self, s: &str, f: &Face, r: Rect, ink: Color, how: DRAW_TEXT_FORMAT) {
        let (mut t, mut r) = (wide(s), to_rect(r));
        let n = t.len() - 1;
        unsafe {
            let old = SelectObject(self.dc, f.h.into());
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, colorref(ink));
            DrawTextW(self.dc, &mut t[..n], &mut r, how);
            SelectObject(self.dc, old);
        }
    }
    pub fn g(&self) -> G { G::on_dc(self.dc) }
    /// 둥근 네모
    pub fn round(&self, r: Rect, radius: f32, fill: Color, border: Color, dashed: bool) {
        let (g, b) = (self.g(), Box4::new(r.x as f32 + 0.5, r.y as f32 + 0.5, r.w as f32 - 1.5, r.h as f32 - 1.5));
        let s = Shape::round_rect(b, radius.min(b.w.min(b.h) / 2.0 - 0.01));
        g.fill(&s, fill);
        if border != fill { let p = gfx::pen(border, 1.0); g.stroke(&s, &if dashed { p.dashed() } else { p }); }
    }
}

/// WM_PAINT: 안 보이는 곳에 다 그린 뒤 한 번에 옮김 (깜빡임 없음)
pub fn paint(h: HWND, back: Color, f: impl FnOnce(&Canvas)) -> Option<LRESULT> {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut ps);
        let r = sys::client_rect(h);
        if r.w > 0 && r.h > 0 {
            let mem = CreateCompatibleDC(Some(dc));
            let bmp = CreateCompatibleBitmap(dc, r.w, r.h);
            let old = SelectObject(mem, bmp.into());
            let c = Canvas { dc: mem, r };
            c.fill(r, back);
            guard("그리기", || f(&c));
            let _ = BitBlt(dc, 0, 0, r.w, r.h, Some(mem), 0, 0, SRCCOPY);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
        }
        let _ = EndPaint(h, &ps);
    }
    Some(LRESULT(0))
}

// ───────────────────────── 창 다루기 ─────────────────────────
pub fn redraw(h: HWND) { let _ = unsafe { InvalidateRect(Some(h), None, false) }; }
pub fn place(h: HWND, r: Rect) { let _ = unsafe { SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS) }; }
pub fn show(h: HWND, on: bool) { let _ = unsafe { ShowWindow(h, if on { SW_SHOWNA } else { SW_HIDE }) }; }
pub fn is_visible(h: HWND) -> bool { unsafe { IsWindowVisible(h) }.as_bool() }
pub fn enabled(h: HWND) -> bool { unsafe { IsWindowEnabled(h) }.as_bool() }
pub fn focus(h: HWND) { let _ = unsafe { SetFocus(Some(h)) }; }
pub fn focused() -> HWND { unsafe { GetFocus() } }
pub fn send(h: HWND, m: u32, w: usize, l: isize) -> isize { unsafe { SendMessageW(h, m, Some(WPARAM(w)), Some(LPARAM(l))) }.0 }
pub fn root(h: HWND) -> HWND { unsafe { GetAncestor(h, GA_ROOT) } }
pub fn set_text(h: HWND, s: &str) { let _ = unsafe { SetWindowTextW(h, PCWSTR(wide(s).as_ptr())) }; }
pub fn text_of(h: HWND) -> String {
    let mut b = vec![0u16; unsafe { GetWindowTextLengthW(h) }.max(0) as usize + 1];
    unsafe { GetWindowTextW(h, &mut b) };
    from_wide(&b)
}
pub fn destroy(h: HWND) { let _ = unsafe { DestroyWindow(h) }; }

/// 안의 여러 칸을 바꾸는 동안 그리지 않다가 끝난 뒤 한 번만 그림 (깜빡임 없이, 빠르게)
pub fn draw_once(h: HWND, change: impl FnOnce()) {
    if !is_visible(h) { change(); return; }
    send(h, WM_SETREDRAW, 0, 0);
    guard("배치", change);
    send(h, WM_SETREDRAW, 1, 0);
    let _ = unsafe { RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW | RDW_FRAME) };
}

pub fn message(owner: HWND, text: &str, caption: &str, how: MESSAGEBOX_STYLE) -> bool {
    let owner = (!owner.is_invalid()).then_some(owner);
    matches!(unsafe { MessageBoxW(owner, PCWSTR(wide(text).as_ptr()), PCWSTR(wide(caption).as_ptr()), how) }, IDYES | IDOK)
}

/// 화면 읽기 프로그램에 알려 줄 역할과 이름, 값 (빈 이름이면 창의 글자를 그대로 읽음)
pub fn describe(h: HWND, role: Option<u32>, name: &str, value: Option<&str>) {
    use windows::Win32::System::{Com::*, Variant::*};
    thread_local! { static S: Option<IAccPropServices> = unsafe { CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER) }.ok(); }
    S.with(|s| {
        let Some(s) = s else { return };
        let id = OBJID_CLIENT.0 as u32;
        unsafe {
            if !name.is_empty() { let _ = s.SetHwndPropStr(h, id, 0, PROPID_ACC_NAME, PCWSTR(wide(name).as_ptr())); }
            if let Some(v) = value { let _ = s.SetHwndPropStr(h, id, 0, PROPID_ACC_VALUE, PCWSTR(wide(v).as_ptr())); }
            if let Some(r) = role {
                let mut v = VARIANT::default();
                let a = &mut *v.Anonymous.Anonymous;
                a.vt = VT_I4;
                a.Anonymous.lVal = r as i32;
                let _ = s.SetHwndProp(h, id, 0, PROPID_ACC_ROLE, &v);
            }
        }
    });
}
const ROLE_BUTTON: u32 = 0x2B;
const ROLE_COMBO: u32 = 0x2E;

fn reflect(m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let child = match m {
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX => HWND(l.0 as *mut _),
        WM_DRAWITEM if w.0 != 0 || unsafe { (*(l.0 as *const DRAWITEMSTRUCT)).CtlType } == ODT_LISTBOX => unsafe { (*(l.0 as *const DRAWITEMSTRUCT)).hwndItem },
        _ => return None,
    };
    let r = send(child, m + REFLECT, w.0, l.0);
    (r != 0).then_some(LRESULT(r))
}
/// 글자색과 바탕색을 정하고 바탕 붓을 돌려줌
fn paper(dc: usize, ink: Color, back: Color) -> Option<LRESULT> {
    let dc = HDC(dc as *mut _);
    unsafe { SetTextColor(dc, colorref(ink)); SetBkColor(dc, colorref(back)); SetDCBrushColor(dc, colorref(back)); Some(LRESULT(GetStockObject(DC_BRUSH).0 as isize)) }
}
fn hand() -> Option<LRESULT> { unsafe { SetCursor(LoadCursorW(None, IDC_HAND).ok()) }; Some(LRESULT(1)) }
fn cues() -> bool { CUES.get() }

// ───────────────────────── 메시지 처리 (Tab, 화살표, 단축키 입력받기) ─────────────────────────
/// 창마다 Enter, Esc 로 할 일
type FormKeys = (isize, Option<Act>, Option<Act>);
thread_local! {
    static FORMS: RefCell<Vec<FormKeys>> = RefCell::default();
    static CAPTURE: RefCell<Option<Rc<KeyCapture>>> = RefCell::default();
    /// 키보드로 옮겨 다니기 시작하면 지금 칸을 테두리로 보여 줌
    static CUES: Cell<bool> = const { Cell::new(false) };
}
pub fn add_form(h: HWND, enter: Option<Act>, esc: Option<Act>) { FORMS.with_borrow_mut(|f| f.push((h.0 as isize, enter, esc))); }
pub fn remove_form(h: HWND) { let _gone = FORMS.with_borrow_mut(|f| f.extract_if(.., |x| x.0 == h.0 as isize).collect::<Vec<_>>()); }

/// true 면 이 메시지는 여기서 처리함
fn before_dispatch(m: &MSG) -> bool {
    if let Some(c) = CAPTURE.with_borrow(Clone::clone) {
        match m.message {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN if m.hwnd != c.h() => c.stop(),
            WM_KEYDOWN | WM_SYSKEYDOWN if m.hwnd == c.h() => { c.down(m.wParam.0 as i32, m.lParam.0); return true; }
            WM_KEYUP | WM_SYSKEYUP if m.hwnd == c.h() => { c.up(m.wParam.0 as i32, m.lParam.0); return true; }
            _ => {}
        }
        return false;
    }
    if m.message != WM_KEYDOWN { return false; }
    let top = root(m.hwnd);
    let Some((_, enter, esc)) = FORMS.with_borrow(|f| f.iter().find(|x| x.0 == top.0 as isize).cloned()) else { return false };
    let now = m.hwnd;   // 키 메시지는 포커스가 있는 칸으로 옴
    let on_button = !now.is_invalid() && sys::class_name(now) == "Button";
    let key = VIRTUAL_KEY(m.wParam.0 as u16);
    let (inside, back) = match key {
        VK_TAB if unsafe { GetKeyState(0x11) } >= 0 => (top, unsafe { GetKeyState(0x10) } < 0),
        VK_LEFT | VK_UP if on_button => (unsafe { GetAncestor(now, GA_PARENT) }, true),
        VK_RIGHT | VK_DOWN if on_button => (unsafe { GetAncestor(now, GA_PARENT) }, false),
        VK_RETURN if !on_button => { if let Some(f) = &enter { f(); } return enter.is_some(); }
        VK_ESCAPE => { if let Some(f) = &esc { f(); } return esc.is_some(); }
        _ => return false,
    };
    CUES.set(true);
    if let Ok(next) = unsafe { GetNextDlgTabItem(inside, (!now.is_invalid()).then_some(now), back) } {
        focus(next);
        redraw(next);
        let mut p = next;
        while p != top && !p.is_invalid() { p = unsafe { GetAncestor(p, GA_PARENT) }; send(p, WM_REVEAL, next.0 as usize, 0); }
    }
    true
}

fn dispatch(m: &MSG) {
    if guard("메시지", || before_dispatch(m)) == Some(true) { return; }
    unsafe { let _ = TranslateMessage(m); DispatchMessageW(m); }
}

/// done 이 true 가 될 때까지 메시지 처리
pub fn run(done: &Cell<bool>) {
    let mut m = MSG::default();
    while !done.get() {
        match unsafe { GetMessageW(&mut m, None, 0, 0) }.0 { 0 => { unsafe { PostQuitMessage(m.wParam.0 as i32) }; return; } -1 => return, _ => dispatch(&m) }
    }
}
/// 쌓여 있는 메시지만 처리하고 돌아옴
pub fn do_events() {
    let mut m = MSG::default();
    while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
        if m.message == WM_QUIT { unsafe { PostQuitMessage(m.wParam.0 as i32) }; return; }
        dispatch(&m);
    }
}

// ───────────────────────── 부품 ─────────────────────────
/// 화면에 놓이는 부품. fit: 글꼴과 안쪽 배치를 맞추고 자기 크기를 돌려줌
pub trait Part { fn h(&self) -> HWND; fn fit(&self, c: &Ctx) -> (i32, i32); }

#[derive(Clone, Copy, PartialEq)]
pub enum Look { Normal, Primary, Nav, Tab, Plain, Hint, Switch }

/// 둥근 버튼. Nav: 왼쪽 메뉴, Tab: 둘 중 하나 고르기, Plain: 테두리 없음(×), Hint: 동그란 ?, Switch: 켜고 끄는 스위치
pub struct Btn {
    h: OnceCell<HWND>, look: Look, back: Color, text: RefCell<String>, pub face: RefCell<Rc<Face>>,
    hover: Cell<bool>, down: Cell<bool>, selected: Cell<bool>, on: Cell<bool>,
    /// 글자 대신 이 글자로 폭을 잼 / 고정 크기 (배율 100% 기준)
    pub measure_as: Cell<Option<&'static str>>, pub fixed: Cell<Option<(f32, f32)>>,
    pub click: RefCell<Option<Act>>, pub blur: RefCell<Option<Act>>,
}

impl Btn {
    /// name: 화면 읽기 프로그램이 읽을 이름
    pub fn new(parent: HWND, look: Look, text: &str, name: &str, back: Color, face: &Rc<Face>) -> Rc<Btn> {
        let b = Rc::new(Btn { h: OnceCell::new(), look, back, text: RefCell::new(text.into()), face: RefCell::new(face.clone()), hover: Cell::default(), down: Cell::default(), selected: Cell::default(), on: Cell::default(),
                              measure_as: Cell::default(), fixed: Cell::new((look == Look::Switch).then_some((42.0, 24.0))), click: RefCell::default(), blur: RefCell::default() });
        let me = b.clone();
        let style = WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(if look == Look::Switch { BS_CHECKBOX } else { BS_PUSHBUTTON } as u32);
        let _ = b.h.set(control("BUTTON", name, style, parent, Rc::new(move |h, m, w, l| me.msg(h, m, w, l))));
        b
    }
    pub fn on_click(&self, f: impl Fn() + 'static) { *self.click.borrow_mut() = Some(Rc::new(f)); }
    pub fn checked(&self) -> bool { self.on.get() }
    /// 이벤트 없이 값만 맞춤
    pub fn set(&self, on: bool) {
        if self.on.replace(on) == on { return; }
        redraw(self.h());
        unsafe { NotifyWinEvent(EVENT_OBJECT_STATECHANGE, self.h(), OBJID_CLIENT.0, 0) };
    }
    pub fn select(&self, on: bool) { if self.selected.replace(on) != on { redraw(self.h()); } }
    pub fn text(&self) -> String { self.text.borrow().clone() }
    pub fn set_text(&self, s: &str) { *self.text.borrow_mut() = s.into(); set_text(self.h(), s); redraw(self.h()); }
    /// 글자에 맞는 크기
    pub fn size_for(&self, f: &Rc<Face>) -> (i32, i32) {
        *self.face.borrow_mut() = f.clone();
        let w = self.measure_as.get().map_or_else(|| padded(f, &self.text.borrow()), |t| padded(f, t));
        (w + f.height, (f.height as f32 * 1.8) as i32)
    }

    fn fire(&self) {
        if !enabled(self.h()) { return; }
        if self.look == Look::Switch { self.set(!self.on.get()); }
        let f = self.click.borrow().clone();
        if let Some(f) = f { f(); }
    }

    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let zero = Some(LRESULT(0));
        match m {
            WM_PAINT => return paint(h, self.back, |c| self.paint(c, h)),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SETCURSOR => return hand(),
            WM_MOUSEMOVE => if !self.hover.replace(true) {
                let _ = unsafe { TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }) };
                redraw(h);
            },
            WM_MOUSELEAVE => { self.hover.set(false); redraw(h); }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { focus(h); unsafe { SetCapture(h) }; self.down.set(true); }   // 빠르게 두 번 눌러도 두 번 바뀌게
            WM_LBUTTONUP => if self.down.replace(false) { let _ = unsafe { ReleaseCapture() }; if sys::client_rect(h).contains(lo(l), hi(l)) { self.fire(); } },
            WM_CAPTURECHANGED => self.down.set(false),
            WM_KEYDOWN if l.0 >> 30 & 1 == 0 && (w.0 == 0x20 || w.0 == 0x0D && self.look != Look::Switch) => self.fire(),
            WM_KEYDOWN | WM_KEYUP | WM_CHAR | WM_ENABLE | BM_SETCHECK | BM_SETSTATE | BM_SETSTYLE | WM_UPDATEUISTATE => redraw(h),
            WM_SETFOCUS => redraw(h),
            WM_KILLFOCUS => { redraw(h); let f = self.blur.borrow().clone(); if let Some(f) = f { f(); } }
            BM_GETCHECK => return Some(LRESULT(self.on.get() as isize)),
            BM_GETSTATE => return Some(LRESULT(self.on.get() as isize | (self.down.get() as isize) << 2 | ((focused() == h) as isize) << 3)),
            BM_CLICK => self.fire(),
            _ => return None,
        }
        zero
    }

    fn paint(&self, c: &Canvas, h: HWND) {
        let (on, lit, hover, sel) = (enabled(h), focused() == h && cues(), self.hover.get(), self.selected.get());
        if self.look == Look::Switch {
            let g = c.g();
            let (w, t) = (c.r.w as f32 - 2.0, c.r.h as f32 - 2.0);
            let (gap, s) = ((t * 0.13).max(2.0), Shape::round_rect(Box4::new(1.0, 1.0, w, t), t / 2.0 - 0.01));
            let d = t - gap * 2.0;
            g.fill(&s, if !on { theme::line() } else if self.on.get() { theme::blue() } else { theme::off() });
            if lit { g.stroke(&s, &gfx::pen(theme::ink(), 1.5)); }
            g.ellipse(Box4::new(if self.on.get() { 1.0 + w - gap - d } else { 1.0 + gap }, 1.0 + gap, d, d), if on { gfx::WHITE } else { theme::dim() });
            return;
        }
        let (mut fill, mut border, mut ink) = (self.back, self.back, theme::ink());
        match self.look {
            Look::Normal => { fill = if hover { theme::key() } else { theme::bg() }; border = theme::off(); }
            Look::Primary => { fill = theme::blue(); border = fill; ink = theme::on_blue(); }
            Look::Nav => if sel { fill = theme::soft(); border = fill; ink = theme::blue(); } else if hover { fill = theme::line(); border = fill; },
            Look::Tab => if sel { fill = theme::bg(); border = theme::off(); } else if !hover { ink = theme::sub(); },
            Look::Plain => if !hover { ink = theme::sub(); },
            _ => { border = theme::off(); ink = theme::sub(); }
        }
        if !on { ink = theme::dim(); }
        if lit { border = if self.look == Look::Primary { theme::ink() } else { theme::blue() }; }
        let f = self.face.borrow().clone();
        if fill != self.back || border != self.back { c.round(c.r, if self.look == Look::Hint { c.r.h as f32 } else { f.height as f32 * 0.38 }, fill, border, false); }
        let t = self.text.borrow();
        if self.look == Look::Nav { let x = (f.height as f32 * 0.95) as i32; c.text(&t, &f, Rect::new(x, 0, c.r.w - x, c.r.h), ink, MID); } else { c.text(&t, &f, c.r, ink, MID | DT_CENTER); }
    }
}
impl Part for Btn {
    fn h(&self) -> HWND { self.h.get().copied().unwrap_or_default() }
    fn fit(&self, c: &Ctx) -> (i32, i32) { match self.fixed.get() { Some((w, h)) => (c.s(w), c.s(h)), None => self.size_for(&c.f.base) } }
}

/// 누르면 목록이 펼쳐지는 고르기 상자
pub struct Picker { h: OnceCell<HWND>, name: String, items: &'static [&'static str], index: Cell<usize>, face: RefCell<Option<Rc<Face>>>, pub changed: RefCell<Option<Rc<dyn Fn(i32)>>> }

/// 메뉴 한 줄의 글자. 앞 세 칸은 화면 읽기 프로그램이 직접 그린 메뉴를 읽는 약속(MSAAMENUINFO)
#[repr(C)]
struct MenuText { mark: u32, len: u32, text: PWSTR, index: usize }

impl Picker {
    pub fn new(parent: HWND, name: &str, items: &'static [&'static str]) -> Rc<Picker> {
        let p = Rc::new(Picker { h: OnceCell::new(), name: name.into(), items, index: Cell::default(), face: RefCell::default(), changed: RefCell::default() });
        let me = p.clone();
        let _ = p.h.set(sys::window(items[0], CHILD | WS_TABSTOP, WINDOW_EX_STYLE(0), Rect::default(), Some(parent), Rc::new(move |h, m, w, l| me.msg(h, m, w, l))));
        describe(p.h(), Some(ROLE_COMBO), name, Some(items[0]));
        p
    }
    pub fn set(&self, i: i32) {
        let i = (i.max(0) as usize).min(self.items.len() - 1);
        if self.index.replace(i) == i { return; }
        set_text(self.h(), self.items[i]);
        describe(self.h(), None, &self.name, Some(self.items[i]));
        unsafe { NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, self.h(), OBJID_CLIENT.0, 0) };
        redraw(self.h());
    }
    fn choose(&self, i: usize) {
        if i == self.index.get() || i >= self.items.len() { return; }
        self.set(i as i32);
        let f = self.changed.borrow().clone();
        if let Some(f) = f { f(i as i32); }
    }

    fn open(&self, h: HWND) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let mut texts: Vec<Vec<u16>> = self.items.iter().map(|s| wide(s)).collect();
            let data: Vec<MenuText> = texts.iter_mut().enumerate().map(|(i, t)| MenuText { mark: 0xAA0DF00D, len: t.len() as u32 - 1, text: PWSTR(t.as_mut_ptr()), index: i }).collect();
            for (i, d) in data.iter().enumerate() {
                let _ = AppendMenuW(menu, MF_OWNERDRAW | if i == self.index.get() { MF_CHECKED } else { MF_UNCHECKED }, i + 1, PCWSTR((d as *const MenuText).cast()));
            }
            let back = CreateSolidBrush(colorref(theme::bg()));
            let _ = SetMenuInfo(menu, &MENUINFO { cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_BACKGROUND, hbrBack: back, ..Default::default() });
            for _ in 0..=self.index.get() { let _ = PostMessageW(Some(h), WM_KEYDOWN, WPARAM(0x28), LPARAM(0)); }   // 지금 값에 놓고 시작
            let r = sys::window_rect(h).unwrap_or_default();
            let keep = TPMPARAMS { cbSize: size_of::<TPMPARAMS>() as u32, rcExclude: to_rect(r) };
            let n = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_NONOTIFY | TPM_VERTICAL).0, r.x, r.bottom(), h, Some(&keep)).0;
            let _ = DestroyMenu(menu);
            let _ = DeleteObject(back.into());
            if n > 0 { self.choose(n as usize - 1); }
        }
    }

    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let i = self.index.get();
        match m {
            WM_PAINT => return paint(h, theme::bg(), |c| {
                let Some(f) = self.face.borrow().clone() else { return };
                let u = f.height as f32;
                c.round(c.r, u * 0.38, theme::bg(), if focused() == h && cues() { theme::blue() } else { theme::off() }, false);
                c.text(self.items[i], &f, Rect::new((u * 0.67) as i32, 0, c.r.w - u as i32, c.r.h), if enabled(h) { theme::ink() } else { theme::dim() }, MID);
                let (x, y, s) = (c.r.w as f32 - u * 0.95, c.r.h as f32 / 2.0 - u * 0.08, u * 0.2);
                c.g().lines(&gfx::pen(theme::sub(), (u / 13.0).max(1.4)), &[(x - s, y), (x, y + s), (x + s, y)]);
            }),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SETCURSOR => return hand(),
            WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE => { redraw(h); return None; }
            WM_LBUTTONDOWN => { focus(h); self.open(h); }
            WM_KEYDOWN => match w.0 { 0x26 if i > 0 => self.choose(i - 1), 0x28 => self.choose(i + 1), 0x20 | 0x0D | 0x73 => self.open(h), _ => return None },
            WM_SYSKEYDOWN if w.0 == 0x28 => self.open(h),
            WM_MEASUREITEM => {
                let f = self.face.borrow().clone()?;
                let d = unsafe { &mut *(l.0 as *mut MEASUREITEMSTRUCT) };
                d.itemHeight = (f.height as f32 * 1.6) as u32;
                d.itemWidth = (self.items.iter().map(|s| measure(&f, s)).max().unwrap_or(0) + f.height * 2) as u32;
                return Some(LRESULT(1));
            }
            WM_DRAWITEM => {
                let (f, d) = (self.face.borrow().clone()?, unsafe { &*(l.0 as *const DRAWITEMSTRUCT) });
                let n = unsafe { (*(d.itemData as *const MenuText)).index };
                let (c, r, u) = (Canvas { dc: d.hDC, r: rect(d.rcItem) }, rect(d.rcItem), f.height);
                c.fill(r, if d.itemState.0 & ODS_SELECTED.0 != 0 { theme::soft() } else { theme::bg() });
                if n == i {   // 체크 표시
                    let (x, y, s) = ((r.x + u) as f32, r.y as f32 + r.h as f32 / 2.0, u as f32 * 0.2);
                    c.g().lines(&gfx::pen(theme::blue(), (u as f32 / 10.0).max(1.6)), &[(x - s, y), (x - s * 0.2, y + s * 0.8), (x + s * 1.2, y - s * 0.8)]);
                }
                c.text(self.items[n], &f, Rect::new(r.x + u * 7 / 4, r.y, r.w, r.h), theme::ink(), MID);
                return Some(LRESULT(1));
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}
impl Part for Picker {
    fn h(&self) -> HWND { self.h.get().copied().unwrap_or_default() }
    fn fit(&self, c: &Ctx) -> (i32, i32) {
        let f = &c.f.base;
        *self.face.borrow_mut() = Some(f.clone());
        (self.items.iter().map(|s| padded(f, s)).max().unwrap_or(0) + f.height * 2, (f.height as f32 * 1.8) as i32)
    }
}

/// 둥근 테두리 안의 글자 칸. num 이 있으면 숫자 칸: 위·아래 화살표로도 바뀌고, 범위를 벗어난 값은 칸을 떠날 때 되돌림
pub struct Field { h: OnceCell<HWND>, pub edit: OnceCell<HWND>, lines: i32, num: Option<(i32, i32)>, value: Cell<i32>, pub width: Cell<i32>, face: RefCell<Option<Rc<Face>>>, pub enter: RefCell<Option<Act>>, pub changed: RefCell<Option<Rc<dyn Fn(i32)>>> }

impl Field {
    pub fn new(parent: HWND, name: &str, hint: Option<&str>, lines: i32, num: Option<(i32, i32)>) -> Rc<Field> {
        let f = Rc::new(Field { h: OnceCell::new(), edit: OnceCell::new(), lines, num, value: Cell::new(num.map_or(0, |n| n.0)), width: Cell::default(), face: RefCell::default(), enter: RefCell::default(), changed: RefCell::default() });
        let (me, me2) = (f.clone(), f.clone());
        let _ = f.h.set(sys::window("", CHILD, WS_EX_CONTROLPARENT, Rect::default(), Some(parent), Rc::new(move |h, m, w, l| me.msg(h, m, w, l))));
        let style = WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(if lines > 1 { ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN } else if num.is_some() { ES_NUMBER | ES_CENTER | ES_AUTOHSCROLL } else { ES_AUTOHSCROLL } as u32);
        let e = control("EDIT", "", style, f.h(), Rc::new(move |_, m, w, _| me2.key(m, w)));
        let _ = f.edit.set(e);
        if num.is_some() { send(e, EM_SETLIMITTEXT, 3, 0); set_text(e, &f.value.get().to_string()); }
        if let Some(t) = hint { send(e, EM_SETCUEBANNER, 1, wide(t).as_ptr() as isize); }
        describe(e, None, name, None);
        f
    }
    fn e(&self) -> HWND { self.edit.get().copied().unwrap_or_default() }
    pub fn text(&self) -> String { text_of(self.e()) }
    pub fn clear(&self) { set_text(self.e(), ""); }
    pub fn focus(&self) { focus(self.e()); }
    /// 이벤트 없이 값만 맞춤
    pub fn set(&self, v: i32) { self.value.set(v); set_text(self.e(), &v.to_string()); }

    /// 글자 칸이 받은 키
    fn key(&self, m: u32, w: WPARAM) -> Option<LRESULT> {
        match (m, w.0) {
            (WM_KEYDOWN, 0x0D) if self.lines == 1 => { let f = self.enter.borrow().clone(); if let Some(f) = f { f(); } }
            (WM_KEYDOWN, 0x26 | 0x28) if self.num.is_some() => { let (a, b) = self.num?; set_text(self.e(), &(self.value.get() + if w.0 == 0x26 { 1 } else { -1 }).clamp(a, b).to_string()); }
            (WM_CHAR, 9 | 13 | 27) if self.lines == 1 => {}   // 삑 소리 막기
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn msg(&self, h: HWND, m: u32, w: WPARAM, _l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_PAINT => return paint(h, theme::bg(), |c| {
                let u = self.face.borrow().as_ref().map_or(16, |f| f.height);
                c.round(c.r, u as f32 * 0.38, theme::bg(), if focused() == self.e() { theme::blue() } else { theme::off() }, false);
            }),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => return paper(w.0, theme::ink(), theme::bg()),
            WM_LBUTTONDOWN => self.focus(),
            WM_ENABLE => { let _ = unsafe { EnableWindow(self.e(), w.0 != 0) }; return None; }
            WM_COMMAND => match (w.0 >> 16) as u32 {
                EN_CHANGE => {
                    let (a, b) = self.num?;
                    let v = self.text().parse::<i32>().ok().filter(|v| (a..=b).contains(v) && *v != self.value.get())?;
                    self.value.set(v);
                    let f = self.changed.borrow().clone();
                    if let Some(f) = f { f(v); }
                }
                EN_SETFOCUS => redraw(h),
                EN_KILLFOCUS => { redraw(h); if self.num.is_some() { set_text(self.e(), &self.value.get().to_string()); } }
                _ => return None,
            },
            _ => return None,
        }
        Some(LRESULT(0))
    }

    /// 폭을 정해서 맞추고 높이를 돌려줌
    pub fn fit_to(&self, f: &Rc<Face>, width: i32) -> i32 {
        *self.face.borrow_mut() = Some(f.clone());
        send(self.e(), WM_SETFONT, f.h.0 as usize, 1);
        let (pad, t) = (f.height / 2, f.height * self.lines);
        let h = ((f.height as f32 * 1.8) as i32).max(t + pad);
        place(self.e(), Rect::new(pad, (h - t) / 2, width - pad * 2, t));
        h
    }
}
impl Part for Field {
    fn h(&self) -> HWND { self.h.get().copied().unwrap_or_default() }
    fn fit(&self, c: &Ctx) -> (i32, i32) {
        if self.num.is_some() { let w = (c.f.base.height as f32 * 3.6) as i32; (w, self.fit_to(&c.f.base, w)) } else { (c.row_w, self.fit_to(&c.f.input, c.row_w)) }
    }
}

/// 줄을 바꾸는 안내 글
pub struct Label { h: OnceCell<HWND>, face: fn(&Fonts) -> &Rc<Face> }
impl Label {
    pub fn new(parent: HWND, text: &str, face: fn(&Fonts) -> &Rc<Face>, ink: Color) -> Rc<Label> {
        let l = Rc::new(Label { h: OnceCell::new(), face });
        let _ = l.h.set(control("STATIC", text, WS_VISIBLE | WINDOW_STYLE(0x80 /*SS_NOPREFIX*/), parent, Rc::new(move |_, m, w, _| if m == WM_CTLCOLORSTATIC + REFLECT { paper(w.0, ink, theme::bg()) } else { None })));
        l
    }
}
impl Part for Label {
    fn h(&self) -> HWND { self.h.get().copied().unwrap_or_default() }
    fn fit(&self, c: &Ctx) -> (i32, i32) {
        let f = (self.face)(&c.f);
        send(self.h(), WM_SETFONT, f.h.0 as usize, 1);
        (c.row_w, measure_wrapped(f, &text_of(self.h()), c.row_w).max(1))
    }
}

/// 여러 부품을 묶거나 카드를 그리는 칸
pub struct Panel { h: HWND, pub fit: RefCell<Option<Box<dyn Fn(&Ctx) -> (i32, i32)>>> }
impl Panel {
    pub fn new(parent: HWND, back: Color, draw: impl Fn(&Canvas) + 'static) -> Rc<Panel> {
        let f = move |h, m, w, l| match m { WM_PAINT => paint(h, back, &draw), WM_ERASEBKGND => Some(LRESULT(1)), _ => reflect(m, w, l) };
        Rc::new(Panel { h: sys::window("", CHILD, WS_EX_CONTROLPARENT, Rect::default(), Some(parent), Rc::new(f)), fit: RefCell::default() })
    }
    pub fn on_fit(&self, f: impl Fn(&Ctx) -> (i32, i32) + 'static) { *self.fit.borrow_mut() = Some(Box::new(f)); }
}
impl Part for Panel {
    fn h(&self) -> HWND { self.h }
    fn fit(&self, c: &Ctx) -> (i32, i32) { self.fit.borrow().as_ref().map_or((0, 0), |f| f(c)) }
}

#[derive(Clone, Default, PartialEq)]
/// 목록 한 줄. note 가 있으면 버튼 대신 그 글자
pub struct Entry { pub text: String, pub note: Option<String>, pub tag: String }

/// 줄마다 오른쪽에 버튼이 있는 목록. 단어가 수백 개여도 빠르게 (줄마다 부품을 만들지 않고 그림)
pub struct EntryList { h: OnceCell<HWND>, button: &'static str, max_rows: usize, items: RefCell<Vec<Entry>>, face: RefCell<Option<Rc<Face>>>, button_w: Cell<i32>, row_h: Cell<i32>, pressed: Rc<dyn Fn(&str)> }
impl EntryList {
    pub fn new(parent: HWND, name: &str, button: &'static str, max_rows: usize, pressed: Rc<dyn Fn(&str)>) -> Rc<EntryList> {
        let l = Rc::new(EntryList { h: OnceCell::new(), button, max_rows, items: RefCell::default(), face: RefCell::default(), button_w: Cell::default(), row_h: Cell::new(1), pressed });
        let me = l.clone();
        let style = WS_TABSTOP | WS_VSCROLL | WINDOW_STYLE((LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT) as u32);
        let h = control("LISTBOX", "", style, parent, Rc::new(move |h, m, w, l| me.msg(h, m, w, l)));
        let _ = l.h.set(h);
        theme::bars(h);
        describe(h, None, name, None);
        l
    }
    pub fn fill(&self, list: Vec<Entry>) {
        let h = self.h();
        let top = send(h, LB_GETTOPINDEX, 0, 0);
        send(h, WM_SETREDRAW, 0, 0);
        send(h, LB_RESETCONTENT, 0, 0);
        for e in &list { send(h, LB_ADDSTRING, 0, wide(&e.text).as_ptr() as isize); }
        *self.items.borrow_mut() = list;
        if top > 0 { send(h, LB_SETTOPINDEX, top as usize, 0); }
        send(h, WM_SETREDRAW, 1, 0);
        redraw(h);
    }
    pub fn len(&self) -> usize { self.items.borrow().len() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }

    fn button_at(&self, row: Rect, f: &Face) -> Rect {
        let h = (f.height as f32 * 1.8) as i32;
        Rect::new(row.right() - self.button_w.get() - 2, row.y + (row.h - h) / 2, self.button_w.get(), h)
    }
    /// 그 자리에 있는 버튼의 줄 번호
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let r = send(self.h(), LB_ITEMFROMPOINT, 0, (y as isize) << 16 | x as isize & 0xFFFF);
        let i = (r >> 16 == 0).then_some((r & 0xFFFF) as usize)?;
        if self.items.borrow().get(i)?.note.is_some() { return None; }
        let mut row = RECT::default();
        send(self.h(), LB_GETITEMRECT, i, &raw mut row as isize);
        self.button_at(rect(row), self.face.borrow().as_ref()?).contains(x, y).then_some(i)
    }
    fn press(&self, i: usize) {
        let tag = self.items.borrow().get(i).filter(|e| e.note.is_none()).map(|e| e.tag.clone());
        if let Some(t) = tag { (self.pressed)(&t); }
    }
    fn selected(&self) -> Option<usize> { usize::try_from(send(self.h(), LB_GETCURSEL, 0, 0)).ok() }

    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            m if m == WM_CTLCOLORLISTBOX + REFLECT => return paper(w.0, theme::ink(), theme::bg()),
            m if m == WM_DRAWITEM + REFLECT => { self.draw(h, unsafe { &*(l.0 as *const DRAWITEMSTRUCT) }); return Some(LRESULT(1)); }
            // 다 보이는 목록 위에서 휠을 굴리면 페이지가 움직이게
            WM_MOUSEWHEEL if self.len() <= self.max_rows => { send(unsafe { GetAncestor(h, GA_PARENT) }, m, w.0, l.0); return Some(LRESULT(0)); }
            WM_SETCURSOR => {
                let mut p = POINT::default();
                let _ = unsafe { GetCursorPos(&mut p) };
                let _ = unsafe { ScreenToClient(h, &mut p) };
                if self.hit(p.x, p.y).is_some() { return hand(); }
            }
            WM_SETFOCUS | WM_KILLFOCUS => redraw(h),
            WM_KEYDOWN if matches!(w.0, 0x2E | 0x0D) => if let Some(i) = self.selected() { self.press(i); return Some(LRESULT(0)); },
            WM_LBUTTONUP => {
                let (i, sel) = (self.hit(lo(l), hi(l)), self.selected());
                if i.is_some() && i == sel { sys::defer(move || { send(h, REFLECT, i.unwrap_or(0), 0); }); }   // 누른 줄에서 뗐을 때만. 목록이 마우스를 놓은 다음에
            }
            REFLECT => self.press(w.0),
            _ => {}
        }
        None
    }

    fn draw(&self, h: HWND, d: &DRAWITEMSTRUCT) {
        let (items, Some(f)) = (self.items.borrow(), self.face.borrow().clone()) else { return };
        let Some(it) = items.get(d.itemID as usize) else { return };
        let (r, at) = (rect(d.rcItem), self.button_at(rect(d.rcItem), &f));
        let c = Canvas { dc: d.hDC, r };
        c.fill(r, if focused() == h && d.itemState.0 & ODS_SELECTED.0 != 0 { theme::key() } else { theme::bg() });
        c.text(&it.text, &f, Rect::new(r.x, r.y, at.x - r.x - 6, r.h), theme::ink(), ONE | DT_VCENTER);
        match &it.note {
            Some(n) => c.text(n, &f, Rect::new(r.x, r.y, r.w - 2, r.h), theme::sub(), ONE | DT_VCENTER | DT_RIGHT),
            None => { c.round(at, f.height as f32 * 0.38, theme::bg(), theme::off(), false); c.text(self.button, &f, at, theme::ink(), MID | DT_CENTER); }
        }
        c.fill(Rect::new(r.x, r.bottom() - 1, r.w, 1), theme::line());
    }
}
impl Part for EntryList {
    fn h(&self) -> HWND { self.h.get().copied().unwrap_or_default() }
    fn fit(&self, c: &Ctx) -> (i32, i32) {
        let f = &c.f.base;
        *self.face.borrow_mut() = Some(f.clone());
        self.row_h.set(((f.height as f32 * 2.5) as i32).min(255));
        self.button_w.set(padded(f, self.button) + f.height);
        send(self.h(), LB_SETITEMHEIGHT, 0, self.row_h.get() as isize);
        (c.row_w, self.len().min(self.max_rows) as i32 * self.row_h.get())
    }
}

// ───────────────────────── 스크롤 화면 ─────────────────────────
/// 설정 한 줄: 제목, 한 줄 설명, (있으면) ? 설명, 오른쪽 부품 또는 아래쪽 부품
pub struct Row { pub title: String, pub desc: String, pub hint: Option<Rc<Btn>>, pub right: Option<Rc<dyn Part>>, pub below: Option<Rc<dyn Part>>, pub indent: f32, on: Cell<bool>, at: Cell<Rect>, desc_h: Cell<i32>, text_w: Cell<i32> }
impl Row {
    pub fn new(title: &str, desc: &str, hint: Option<Rc<Btn>>, right: Option<Rc<dyn Part>>, below: Option<Rc<dyn Part>>, indent: f32) -> Rc<Row> {
        Rc::new(Row { title: title.into(), desc: desc.into(), hint, right, below, indent, on: Cell::new(true), at: Cell::default(), desc_h: Cell::default(), text_w: Cell::default() })
    }
    /// 끄면 글자가 흐려지고 부품을 못 씀 (? 설명과, 아래 칸이 있으면 오른쪽 스위치는 계속 쓸 수 있음)
    pub fn enable(&self, on: bool) {
        if self.on.replace(on) == on { return; }
        if let Some(p) = self.below.as_ref().or(self.right.as_ref()) { let _ = unsafe { EnableWindow(p.h(), on) }; redraw(unsafe { GetAncestor(p.h(), GA_PARENT) }); }
    }
    fn desc_top(u: i32) -> i32 { u / 2 + u + u / 8 }

    /// y 는 내용 안의 자리. 놓을 부품들을 out 에 넣고 줄 높이를 돌려줌
    fn layout(&self, c: &Ctx, x0: i32, y: i32, out: &mut Vec<(HWND, Rect)>) -> i32 {
        let (u, left, w) = (c.f.bold.height, c.s(self.indent), c.row_w);
        let right = self.right.as_ref().map(|p| (p.h(), p.fit(c)));
        let tw = w - left - right.map_or(0, |r| r.1.0 + u / 2);
        self.text_w.set(tw);
        self.desc_h.set(measure_wrapped(&c.f.small, &self.desc, tw));   // 창이 좁으면 설명을 자르지 않고 줄을 바꿈
        let text_h = Self::desc_top(u) - u / 2 + self.desc_h.get();
        let mut h = text_h + u;
        if let Some(p) = &self.below {
            let (top, (bw, bh)) = (u / 2 + text_h + u / 3, p.fit(c));
            out.push((p.h(), Rect::new(x0 + left, y + top, bw, bh)));
            h = top + bh + u / 3;
        }
        if let Some((r, (rw, rh))) = right { out.push((r, Rect::new(x0 + w - rw, y + ((if self.below.is_some() { text_h + u } else { h }) - rh) / 2, rw, rh))); }
        if let Some(b) = &self.hint {
            *b.face.borrow_mut() = c.f.small.clone();
            let s = (u as f32 * 0.95) as i32;
            out.push((b.h(), Rect::new(x0 + left + measure(&c.f.bold, &self.title) + u / 3, y + u / 2 + 1, s, s)));
        }
        self.at.set(Rect::new(x0, y, w, h));
        h
    }
    fn paint(&self, c: &Canvas, x: &Ctx, scroll: i32) {
        let (r, u, on) = (self.at.get(), x.f.bold.height, self.on.get());
        let (y, left) = (r.y - scroll, r.x + x.s(self.indent));
        if y + r.h < 0 || y > c.r.h { return; }
        c.text(&self.title, &x.f.bold, Rect::new(left, y + u / 2, self.text_w.get(), u), if on { theme::ink() } else { theme::dim() }, ONE);
        c.text(&self.desc, &x.f.small, Rect::new(left, y + Self::desc_top(u), self.text_w.get(), self.desc_h.get()), if on { theme::sub() } else { theme::dim() }, WRAP);
        c.fill(Rect::new(r.x, y + r.h - 1, r.w, 1), theme::line());
    }
}

pub enum Item { Part { p: Rc<dyn Part>, top: f32, bottom: f32, shown: Cell<bool> }, Row(Rc<Row>) }

/// 위에서 아래로 쌓이는 스크롤 화면 (메뉴 하나)
pub struct Page { h: OnceCell<HWND>, pub items: RefCell<Vec<Rc<Item>>>, ctx: RefCell<Ctx>, scroll: Cell<i32>, height: Cell<i32>, pub stale: Cell<bool>, busy: Cell<bool> }

impl Page {
    pub fn new(parent: HWND, c: &Ctx) -> Rc<Page> {
        let p = Rc::new(Page { h: OnceCell::new(), items: RefCell::default(), ctx: RefCell::new(c.clone()), scroll: Cell::default(), height: Cell::default(), stale: Cell::new(true), busy: Cell::default() });
        let me = p.clone();
        let _ = p.h.set(sys::window("", (CHILD & !WS_VISIBLE) | WS_VSCROLL, WS_EX_CONTROLPARENT, Rect::default(), Some(parent), Rc::new(move |h, m, w, l| me.msg(h, m, w, l))));
        theme::bars(p.h());
        p
    }
    pub fn h(&self) -> HWND { self.h.get().copied().unwrap_or_default() }
    pub fn add(&self, p: Rc<dyn Part>, top: f32, bottom: f32) -> Rc<Item> {
        let i = Rc::new(Item::Part { p, top, bottom, shown: Cell::new(true) });
        self.items.borrow_mut().push(i.clone());
        i
    }
    pub fn add_row(&self, r: Rc<Row>) -> Rc<Row> { self.items.borrow_mut().push(Rc::new(Item::Row(r.clone()))); r }
    pub fn scroll_pos(&self) -> i32 { self.scroll.get() }
    pub fn set_ctx(&self, c: &Ctx) { *self.ctx.borrow_mut() = c.clone(); self.stale.set(true); }

    /// 모든 부품의 크기와 자리를 다시 정함
    pub fn layout(&self) {
        if self.busy.replace(true) { return; }
        self.stale.set(false);
        draw_once(self.h(), || {
            let (c, mut out, mut y) = (self.ctx.borrow().clone(), vec![], 0);
            let (x0, items) = (c.s(26.0), self.items.borrow().clone());
            for it in &items {
                match &**it {
                    Item::Row(r) => y += r.layout(&c, x0, y, &mut out),
                    Item::Part { p, top, bottom, shown } => {
                        show(p.h(), shown.get());
                        if !shown.get() { continue; }
                        let (w, h) = p.fit(&c);
                        out.push((p.h(), Rect::new(x0, y + c.s(*top), w, h)));
                        y += c.s(*top) + h + c.s(*bottom);
                    }
                }
            }
            self.height.set(y + c.s(24.0));
            self.scroll.set(self.clamp(self.scroll.get()));
            for (h, r) in out { place(h, Rect::new(r.x, r.y - self.scroll.get(), r.w, r.h)); }
            self.bar();
        });
        self.busy.set(false);
    }
    fn view(&self) -> i32 { sys::client_rect(self.h()).h }
    fn clamp(&self, y: i32) -> i32 { y.min(self.height.get() - self.view()).max(0) }
    fn bar(&self) {
        let i = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_RANGE | SIF_PAGE | SIF_POS, nMin: 0, nMax: self.height.get() - 1, nPage: self.view().max(0) as u32, nPos: self.scroll.get(), nTrackPos: 0 };
        unsafe { SetScrollInfo(self.h(), SB_VERT, &i, true) };
    }
    pub fn scroll_to(&self, y: i32) {
        let (y, old) = (self.clamp(y), self.scroll.get());
        if y == old { return; }
        self.scroll.set(y);
        unsafe { ScrollWindowEx(self.h(), 0, old - y, None, None, None, None, SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE) };
        self.bar();
        let _ = unsafe { UpdateWindow(self.h()) };
    }

    fn msg(&self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_PAINT => return paint(h, theme::bg(), |c| {
                let x = self.ctx.borrow().clone();
                for it in self.items.borrow().iter() { if let Item::Row(r) = &**it { r.paint(c, &x, self.scroll.get()); } }
            }),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_MOUSEWHEEL => { let k = self.ctx.borrow().f.k; self.scroll_to(self.scroll.get() - ((w.0 >> 16) as i16 as f32 * k) as i32); }
            WM_VSCROLL => {
                let (line, page, now) = (self.ctx.borrow().s(40.0), self.view() * 9 / 10, self.scroll.get());
                self.scroll_to(match SCROLLBAR_COMMAND((w.0 & 0xFFFF) as i32) {
                    SB_LINEUP => now - line, SB_LINEDOWN => now + line, SB_PAGEUP => now - page, SB_PAGEDOWN => now + page, SB_TOP => 0, SB_BOTTOM => i32::MAX / 2,
                    SB_THUMBTRACK | SB_THUMBPOSITION => {
                        let mut i = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_TRACKPOS, ..Default::default() };
                        let _ = unsafe { GetScrollInfo(h, SB_VERT, &mut i) };
                        i.nTrackPos
                    }
                    _ => now,
                });
            }
            WM_REVEAL => {
                let (Some(c), Some(p)) = (sys::window_rect(HWND(w.0 as *mut _)), sys::window_rect(h)) else { return None };
                let (top, pad) = (c.y - p.y, self.ctx.borrow().s(30.0));
                if top < 0 { self.scroll_to(self.scroll.get() + top - pad); } else if top + c.h > p.h { self.scroll_to(self.scroll.get() + top + c.h - p.h + pad); }
            }
            _ => return reflect(m, w, l),
        }
        Some(LRESULT(0))
    }
}
pub fn show_item(i: &Item, on: bool) -> bool { matches!(i, Item::Part { shown, .. } if shown.replace(on) != on) }

// ───────────────────────── 도구 설명 ─────────────────────────
/// ? 버튼: 마우스를 올리거나 누르면 자세한 설명
pub struct Tips { form: HWND, h: HWND, hide: sys::Timer }
impl Tips {
    pub fn new(form: HWND) -> Rc<Tips> {
        let h = unsafe { CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, None, WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX), 0, 0, 0, 0, Some(form), None, Some(sys::module()), None) }.unwrap_or_default();
        theme::bars(h);
        send(h, TTM_SETMAXTIPWIDTH, 0, 2000);
        for (what, ms) in [(TTDT_INITIAL, 150), (TTDT_RESHOW, 50), (TTDT_AUTOPOP, 30000)] { send(h, TTM_SETDELAYTIME, what as usize, ms); }
        Rc::new(Tips { form, h, hide: sys::Timer::default() })
    }
    pub fn font(&self, f: &Face) { send(self.h, WM_SETFONT, f.h.0 as usize, 1); }
    fn tool(&self, id: usize, flags: TOOLTIP_FLAGS, text: &mut [u16]) -> TTTOOLINFOW { TTTOOLINFOW { cbSize: size_of::<TTTOOLINFOW>() as u32, uFlags: flags, hwnd: self.form, uId: id, lpszText: PWSTR(text.as_mut_ptr()), ..Default::default() } }

    /// 길면 두세 줄로 (도구 설명은 저절로 줄을 바꾸지 않음)
    pub fn wrap(text: &str) -> String {
        let (mut s, mut col) = (String::new(), 0);
        for w in text.split(' ') {
            let n = w.chars().count();
            if col > 0 && col + n > 40 { s.push('\n'); col = 0; } else if col > 0 { s.push(' '); }
            s += w;
            col += n + 1;
        }
        s
    }
    pub fn attach(self: &Rc<Self>, b: &Rc<Btn>, text: &str) {
        let mut t = wide(&Self::wrap(text));
        // 마우스를 올렸을 때 (Windows 가 알아서) / 눌렀을 때 (버튼 바로 아래에 10초)
        send(self.h, TTM_ADDTOOLW, 0, &raw const *&self.tool(b.h().0 as usize, TTF_IDISHWND | TTF_SUBCLASS, &mut t) as isize);
        let id = b.h().0 as usize + 1;
        send(self.h, TTM_ADDTOOLW, 0, &raw const *&self.tool(id, TTF_TRACK | TTF_ABSOLUTE, &mut t) as isize);
        let (me, me2, h) = (self.clone(), self.clone(), b.h());
        b.on_click(move || {
            let r = sys::window_rect(h).unwrap_or_default();
            send(me.h, TTM_TRACKPOSITION, 0, ((r.bottom() + r.h / 4) as isize) << 16 | r.x as isize & 0xFFFF);
            me.track(id, true);
            let m = Rc::downgrade(&me);
            me.hide.after(10000, move || if let Some(m) = m.upgrade() { m.track(id, false); });
        });
        *b.blur.borrow_mut() = Some(Rc::new(move || me2.track(id, false)));
    }
    fn track(&self, id: usize, on: bool) { let t = self.tool(id, TTF_TRACK | TTF_ABSOLUTE, &mut []); send(self.h, TTM_TRACKACTIVATE, on as usize, &raw const t as isize); }
}

// ───────────────────────── 단축키 입력 칸 ─────────────────────────
use crate::store::HotKey;
use std::sync::atomic::Ordering::SeqCst;

/// 누르면 "키를 누르세요"로 바뀌고, 그때 누른 키나 조합을 단축키로 받는 칸
pub struct KeyCapture {
    h: OnceCell<HWND>, me: Weak<KeyCapture>, key: Cell<HotKey>, back: Color, face: Rc<Face>,
    capturing: Cell<bool>, other: Cell<bool>, pending: Cell<i32>,
    /// 방금 Space 를 단축키로 지정했으면 그 키를 떼는 것은 무시
    just_set: Cell<bool>,
    check: Box<dyn Fn(HotKey) -> Option<String>>, changed: Box<dyn Fn(HotKey)>, resized: Box<dyn Fn()>,
}

impl KeyCapture {
    fn h(&self) -> HWND { self.h.get().copied().unwrap_or_default() }
    fn text(&self) -> String { if self.capturing.get() { "키를 누르세요 (빈 곳 클릭: 취소)".into() } else if self.key.get().is_none() { "+ 키 추가".into() } else { self.key.get().to_string() } }
    /// 지금 보이는 글자에 맞는 크기 (키를 기다리는 동안은 안내 문구만큼 넓어짐)
    fn size(&self) -> (i32, i32) { let u = self.face.height; (padded(&self.face, &self.text()).max(u) + u / 2, (u as f32 * 1.7) as i32) }
    fn refresh(&self) { set_text(self.h(), &self.text()); redraw(self.h()); (self.resized)(); }

    fn start(&self) {
        focus(self.h());
        let old = CAPTURE.with_borrow_mut(|c| std::mem::replace(c, self.me.upgrade()));
        if let Some(o) = old && o.h() != self.h() { o.capturing.set(false); o.refresh(); }
        self.capturing.set(true);
        sys::CAPTURING.store(true, SeqCst);
        self.pending.set(0);
        self.other.set(false);
        self.refresh();
    }
    fn stop(&self) {
        if !self.capturing.replace(false) { return; }
        let _gone = CAPTURE.take();
        sys::CAPTURING.store(false, SeqCst);
        self.pending.set(0);
        self.refresh();
    }

    fn specific(vk: i32, l: isize) -> i32 {
        let ext = l >> 24 & 1 != 0;
        match vk { 0x10 => if l >> 16 & 0xFF == 0x36 { 0xA1 } else { 0xA0 }, 0x11 => if ext { 0xA3 } else { 0xA2 }, 0x12 => if ext { 0xA5 } else { 0xA4 }, _ => vk }
    }
    fn down(&self, mut vk: i32, l: isize) {
        let held = |vk| unsafe { GetKeyState(vk) } < 0;
        if matches!(vk, 0x10..=0x12) { if self.pending.get() == 0 { self.pending.set(Self::specific(vk, l)); } return; }
        if matches!(vk, 0x5B | 0x5C) { return; }   // Windows 키는 시작 메뉴가 열려서 쓰지 않음
        self.other.set(true);
        // 한/영 키는 입력기가 먼저 가져가서 "입력기 처리 키(E5)"로 올 수 있음 → 실제 키를 물어봄
        if vk == 0xE5 { let real = unsafe { windows::Win32::UI::Input::Ime::ImmGetVirtualKey(self.h()) } as i32; if real != 0 { vk = real; } }
        self.accept(if vk == 0x15 { HotKey::plain(vk) } else { HotKey::new(vk, held(0x11), held(0x12), held(0x10)) });
    }
    fn up(&self, vk: i32, l: isize) {
        if !matches!(vk, 0x10..=0x12) { return; }
        let s = Self::specific(vk, l);
        if !self.other.get() && self.pending.get() == s { self.accept(HotKey::plain(if s == 0xA5 { 0x15 } else { s })); }   // 오른쪽 Alt = 한/영 키
        else if (0x10..=0x12).all(|v| unsafe { GetKeyState(v) } >= 0) { self.pending.set(0); self.other.set(false); }
    }
    fn accept(&self, k: HotKey) {
        self.just_set.set(true);
        self.stop();
        if let Some(e) = (self.check)(k) { message(root(self.h()), &format!("[{k}] {e}"), "단축키 설정", MB_OK | MB_ICONINFORMATION); return; }
        self.key.set(k);
        self.refresh();
        (self.changed)(k);
    }

    fn msg(&self, h: HWND, m: u32, w: WPARAM) -> Option<LRESULT> {
        match m {
            WM_PAINT => return paint(h, self.back, |c| {
                let (cap, add, on) = (self.capturing.get(), self.key.get().is_none(), enabled(h));
                let fill = if cap { theme::soft() } else { self.back };
                let border = if cap || focused() == h && cues() { theme::blue() } else if add { theme::off() } else { fill };
                if border != self.back { c.round(c.r, self.face.height as f32 * 0.38, fill, border, add && !cap); }
                c.text(&self.text(), &self.face, c.r, if !on { theme::dim() } else if cap || add { theme::blue() } else { theme::ink() }, MID | DT_CENTER);
            }),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SETCURSOR => return hand(),
            WM_LBUTTONDOWN => focus(h),
            WM_LBUTTONUP => self.start(),
            WM_KEYUP => if !self.just_set.replace(false) && matches!(w.0, 0x20 | 0x0D) { self.start(); },   // Space·Enter 로도 시작 (키보드만 쓰는 경우)
            WM_SETFOCUS | WM_ENABLE => redraw(h),
            WM_KILLFOCUS => { self.stop(); redraw(h); }
            WM_DESTROY => if self.capturing.get() { self.capturing.set(false); let _gone = CAPTURE.take(); sys::CAPTURING.store(false, SeqCst); },
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// 한 기능의 단축키 목록: 등록된 키마다 [키 ×] 칸, 맨 끝에 [+ 키 추가] 칸. 키를 클릭하면 다른 키로 바꾸기, × 는 빼기
pub struct KeyList {
    h: OnceCell<HWND>, me: Weak<KeyList>, keys: RefCell<Vec<HotKey>>, kids: RefCell<Vec<(Rc<KeyCapture>, Option<Rc<Btn>>)>>, chips: RefCell<Vec<Rect>>,
    face: RefCell<Option<Rc<Face>>>, size: Cell<(i32, i32)>, busy: Cell<bool>,
    check: Box<dyn Fn(HotKey) -> Option<String>>, changed: Box<dyn Fn(Vec<HotKey>)>, resized: Box<dyn Fn()>,
}

impl KeyList {
    /// check: 쓸 수 없는 키면 안내 문구. resized: 크기가 바뀌었으니 다시 배치해 달라는 부름
    pub fn new(parent: HWND, check: Box<dyn Fn(HotKey) -> Option<String>>, changed: Box<dyn Fn(Vec<HotKey>)>, resized: Box<dyn Fn()>) -> Rc<KeyList> {
        let l = Rc::new_cyclic(|me| KeyList { h: OnceCell::new(), me: me.clone(), keys: RefCell::default(), kids: RefCell::default(), chips: RefCell::default(), face: RefCell::default(), size: Cell::default(), busy: Cell::default(), check, changed, resized });
        let me = l.clone();
        let _ = l.h.set(sys::window("", CHILD, WS_EX_CONTROLPARENT, Rect::default(), Some(parent), Rc::new(move |h, m, w, _| match m {
            WM_PAINT => paint(h, theme::bg(), |c| {
                let u = me.face.borrow().as_ref().map_or(16, |f| f.height);
                for r in me.chips.borrow().iter() { c.round(*r, u as f32 * 0.38, theme::key(), theme::line(), false); }
            }),
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_ENABLE => { for (k, x) in me.kids.borrow().iter() { let _ = unsafe { EnableWindow(k.h(), w.0 != 0) }; if let Some(x) = x { let _ = unsafe { EnableWindow(x.h(), w.0 != 0) }; } } None }
            _ => None,
        })));
        l
    }
    /// 이벤트 없이 값만 맞춤
    pub fn set(&self, keys: &[HotKey]) { *self.keys.borrow_mut() = keys.to_vec(); self.rebuild(); (self.resized)(); }

    fn rebuild(&self) {
        let Some(f) = self.face.borrow().clone() else { return };
        if self.busy.replace(true) { return; }
        let had = unsafe { IsChild(self.h(), focused()) }.as_bool();
        for (k, x) in std::mem::take(&mut *self.kids.borrow_mut()) { destroy(k.h()); if let Some(x) = x { destroy(x.h()); } }
        let keys = self.keys.borrow().clone();
        let mut kids = vec![];
        for (i, k) in keys.iter().enumerate() {
            let c = self.capture(Some(i), *k, &f);
            let x = Btn::new(self.h(), Look::Plain, "×", &format!("{k} 빼기"), theme::key(), &f);
            let me = self.me.clone();
            x.on_click(move || if let Some(l) = me.upgrade() { l.keys.borrow_mut().remove(i); l.fire(); });
            kids.push((c, Some(x)));
        }
        kids.push((self.capture(None, HotKey::NONE, &f), None));
        if !enabled(self.h()) { for (k, x) in &kids { let _ = unsafe { EnableWindow(k.h(), false) }; if let Some(x) = x { let _ = unsafe { EnableWindow(x.h(), false) }; } } }
        if had && let Some(k) = kids.last() { focus(k.0.h()); }
        *self.kids.borrow_mut() = kids;
        self.busy.set(false);
    }

    /// index: 바꾸는 칸 번호, 새로 추가하면 None
    fn capture(&self, index: Option<usize>, key: HotKey, f: &Rc<Face>) -> Rc<KeyCapture> {
        let (a, b, c) = (self.me.clone(), self.me.clone(), self.me.clone());
        let back = if index.is_some() { theme::key() } else { theme::bg() };
        let k = Rc::new_cyclic(|me| KeyCapture {
            h: OnceCell::new(), me: me.clone(), key: Cell::new(key), back, face: f.clone(), capturing: Cell::default(), other: Cell::default(), pending: Cell::default(), just_set: Cell::default(),
            check: Box::new(move |k| { let l = a.upgrade()?; if l.keys.borrow().iter().enumerate().any(|(i, o)| Some(i) != index && *o == k) { return Some("이미 등록된 키입니다.".into()); } (l.check)(k) }),
            changed: Box::new(move |k| if let Some(l) = b.upgrade() { { let mut v = l.keys.borrow_mut(); match index { Some(i) => v[i] = k, None => v.push(k) } } l.fire(); }),
            resized: Box::new(move || if let Some(l) = c.upgrade() && !l.busy.get() { (l.resized)(); }),
        });
        let me = k.clone();
        let _ = k.h.set(sys::window(&k.text(), CHILD | WS_TABSTOP, WINDOW_EX_STYLE(0), Rect::default(), Some(self.h()), Rc::new(move |h, m, w, _| me.msg(h, m, w))));
        describe(k.h(), Some(ROLE_BUTTON), "", None);
        k
    }

    fn fire(&self) {
        // 키 칸의 이벤트 안에서 그 칸을 지우면 안 되므로 다음 차례에 다시 그림
        let me = self.me.clone();
        sys::defer(move || if let Some(l) = me.upgrade() && !l.h().is_invalid() && unsafe { IsWindow(Some(l.h())) }.as_bool() {
            sys::per_monitor(|| { l.rebuild(); (l.resized)(); });
            let keys = l.keys.borrow().clone();
            (l.changed)(keys);
        });
    }
}
impl Part for KeyList {
    fn h(&self) -> HWND { self.h.get().copied().unwrap_or_default() }
    fn fit(&self, c: &Ctx) -> (i32, i32) {
        if self.busy.get() { return self.size.get(); }
        let f = c.f.base.clone();
        let same = self.face.borrow().as_ref().is_some_and(|o| Rc::ptr_eq(o, &f));
        if !same { *self.face.borrow_mut() = Some(f.clone()); self.rebuild(); }
        let (gap, mut x, mut y, mut line, mut chips) = (f.height / 3, 0, 0, 0, vec![]);
        for (k, del) in self.kids.borrow().iter() {
            let (kw, kh) = k.size();
            let dw = (f.height as f32 * 1.3) as i32;
            let (w, h) = if del.is_some() { (kw + dw + 4, kh + 4) } else { (kw, kh + 2) };
            if x > 0 && x + w > c.row_w { x = 0; y += line; line = 0; }
            if let Some(d) = del {
                place(k.h(), Rect::new(x + 2, y + 2, kw, kh));
                place(d.h(), Rect::new(x + 2 + kw, y + 2, dw, kh));
                chips.push(Rect::new(x, y, w, h));
            } else { place(k.h(), Rect::new(x, y + 2, kw, kh)); }
            x += w + gap;
            line = line.max(h + gap);
        }
        *self.chips.borrow_mut() = chips;
        self.size.set((c.row_w, y + line));
        redraw(self.h());
        self.size.get()
    }
}

// ───────────────────────── 큰 창과 파일 고르기 ─────────────────────────
pub const FORM: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 | WS_CLIPCHILDREN.0);

/// 안쪽 크기 → 테두리까지 더한 크기
pub fn frame(w: i32, h: i32, style: WINDOW_STYLE, k: f32) -> (i32, i32) {
    let mut r = RECT { right: w, bottom: h, ..Default::default() };
    let _ = unsafe { windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), (k * 96.0).round() as u32) };
    (r.right - r.left, r.bottom - r.top)
}

/// 새로 띄우는 창의 자리. top_left 가 없으면 작업 영역 가운데, 있으면 그 자리 그대로 (다시 만든 창).
/// 화면 밖으로 완전히 나가 버리지만 않게 제목 표시줄이 보일 만큼만 맞춤
pub fn position(wa: Rect, (w, h): (i32, i32), top_left: Option<(i32, i32)>) -> (i32, i32) {
    let Some((x, y)) = top_left else { return (wa.x + ((wa.w - w) / 2).max(0), wa.y + ((wa.h - h) / 2).max(0)) };
    let s = |i| unsafe { GetSystemMetrics(i) };
    let vs = Rect::new(s(SM_XVIRTUALSCREEN), s(SM_YVIRTUALSCREEN), s(SM_CXVIRTUALSCREEN), s(SM_CYVIRTUALSCREEN));
    let keep = w.min(120);
    (x.min(vs.right() - keep).max(vs.x - w + keep), y.min(vs.bottom() - 60).max(vs.y))
}

fn file_dialog(owner: HWND, save: bool, filter: &str, name: &str) -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let (f, ext) = (wide(&(filter.replace('|', "\0") + "\0")), wide("txt"));
    let mut path = vec![0u16; 32768];
    path[..name.encode_utf16().count()].copy_from_slice(&name.encode_utf16().collect::<Vec<_>>());
    let mut o = OPENFILENAMEW { lStructSize: size_of::<OPENFILENAMEW>() as u32, hwndOwner: owner, lpstrFilter: PCWSTR(f.as_ptr()), lpstrFile: PWSTR(path.as_mut_ptr()), nMaxFile: path.len() as u32, lpstrDefExt: PCWSTR(ext.as_ptr()),
                                Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_PATHMUSTEXIST | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST }, ..Default::default() };
    unsafe { if save { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) } }.as_bool().then(|| from_wide(&path).into())
}
pub fn save_dialog(owner: HWND, filter: &str, name: &str) -> Option<std::path::PathBuf> { file_dialog(owner, true, filter, name) }
pub fn open_dialog(owner: HWND, filter: &str) -> Option<std::path::PathBuf> { file_dialog(owner, false, filter, "") }
