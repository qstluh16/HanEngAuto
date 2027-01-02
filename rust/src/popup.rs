//! 포커스를 절대 가져가지 않는 팝업들: 변환 알림·미리보기, 입력 위치 한/영 표시. 그리고 마우스 커서 숨기기
use crate::caret::{self, IN_PASSWORD};
use crate::core::{Rect, caret_math};
use crate::gfx::{self, Box4, Color, Font, G, Image, Shape, marks, rgb};
use crate::store::Settings;
use crate::sys::{self, COMPOSING, Timer, per_monitor};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;

/// 활성화 없이 뜨는 반투명 창
struct Layer { h: Cell<HWND>, shown: Cell<bool>, size: Cell<(i32, i32)>, at: Cell<(i32, i32)> }

impl Layer {
    fn new() -> Layer { Layer { h: Cell::default(), shown: Cell::default(), size: Cell::default(), at: Cell::default() } }

    fn create(&self, title: &str, click_through: bool, f: sys::Handler) {
        let ex = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | if click_through { WS_EX_TRANSPARENT } else { WINDOW_EX_STYLE(0) };
        // 모니터별 배율 창으로 만들어 실제 픽셀 좌표를 그대로 씀
        self.h.set(per_monitor(|| sys::window(title, WS_POPUP, ex, Rect::new(0, 0, 1, 1), None, f)));
    }

    /// 그림을 at 자리에 그대로 올림 (실제 픽셀)
    fn draw(&self, img: &Image, (w, h): (i32, i32), at: (i32, i32)) {
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let bmp = img.hbitmap();
            let old = SelectObject(dc, bmp.into());
            let (dst, src, size) = (POINT { x: at.0, y: at.1 }, POINT::default(), SIZE { cx: w, cy: h });
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(self.h.get(), Some(screen), Some(&dst), Some(&size), Some(dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
        }
        self.size.set((w, h));
        self.at.set(at);
    }

    /// 나중에 뜬 '항상 위' 창에 가려지지 않게 맨 위로 올리면서 띄움
    fn show(&self, (x, y): (i32, i32)) {
        let (w, h) = self.size.get();
        let _ = unsafe { SetWindowPos(self.h.get(), Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
        self.at.set((x, y));
        self.shown.set(true);
    }
    fn move_to(&self, (x, y): (i32, i32)) {
        if self.at.replace((x, y)) != (x, y) { let _ = unsafe { SetWindowPos(self.h.get(), None, x, y, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE) }; }
    }
    fn hide(&self) { if self.shown.replace(false) { let _ = unsafe { ShowWindow(self.h.get(), SW_HIDE) }; } }
}
impl Drop for Layer { fn drop(&mut self) { if !self.h.get().is_invalid() { let _ = unsafe { DestroyWindow(self.h.get()) }; } } }

// ───────────────────────── 알림 / 미리보기 ─────────────────────────
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pop { Preview, Done, Undone, Message }

/// 가로로 놓이는 조각 하나
#[derive(Clone, Copy, PartialEq)]
enum Part { Text, Key, Line, Close, Undo }
struct Piece { part: Part, text: String, small: Option<String>, bold: bool, small_below: bool, ink: Color, small_ink: Color, w: f32 }

struct Look { main: Font, bold: Font, small: Font, fill: Color, line: Color, soft: Color, k: f32, style: i32, tail: i32, tail_x: i32, tail_down: bool, body: Rect, icon: Box4, pieces: Vec<Piece> }

type Act = Rc<dyn Fn()>;

/// 변환 알림 / 입력 중 미리보기. 모양 1: 키 카드, 2: 작은 알약, 3: 말풍선. 아이콘 버튼(미리보기는 ×, 알림은 되돌리기 화살표)과 본문 클릭을 받음.
/// 클릭해도 입력 중인 창의 포커스는 그대로 (WS_EX_NOACTIVATE + MA_NOACTIVATE)
pub struct Toast {
    layer: Layer,
    look: RefCell<Option<Look>>,
    /// 마지막으로 띄운 자리 (실제 픽셀 좌표, 그림자 제외)
    placed: Cell<Rect>,
    hover_icon: Cell<bool>, hovering: Cell<bool>, pressed: Cell<bool>,
    on_icon: RefCell<Option<Act>>, on_body: RefCell<Option<Act>>,
    timer: Timer,
    /// 0 이면 계속 보임
    hide_ms: Cell<u32>,
}

pub const TOAST_NAMES: [&str; 4] = ["끄기", "키 카드", "작은 알약", "말풍선"];

/// 띄울 내용. small 은 미리보기: 누를 키, 알림: 원래 글자, 되돌림·안내: 덧붙일 말
pub struct Popup<'a> { pub look: i32, pub dark: bool, pub kind: Pop, pub main: &'a str, pub small: Option<&'a str>, pub ms: u32, pub at: Option<Rect>, pub on_icon: Option<Act>, pub on_body: Option<Act> }

fn px(v: f32) -> f32 { (v + 0.5).floor() }

impl Toast {
    pub fn new(title: &str) -> Rc<Toast> {
        let t = Rc::new(Toast { layer: Layer::new(), look: RefCell::default(), placed: Cell::default(), hover_icon: Cell::default(), hovering: Cell::default(), pressed: Cell::default(),
                                on_icon: RefCell::default(), on_body: RefCell::default(), timer: Timer::default(), hide_ms: Cell::default() });
        let me = Rc::downgrade(&t);
        t.layer.create(title, false, Rc::new(move |h, m, _, l| me.upgrade()?.msg(h, m, l)));
        t
    }

    pub fn is_showing(&self) -> bool { self.layer.shown.get() }
    pub fn placed(&self) -> Option<Rect> { self.is_showing().then(|| self.placed.get()) }

    pub fn hide(&self) {
        self.timer.stop();
        self.hovering.set(false);
        self.layer.hide();
    }

    fn hide_after(self: &Rc<Self>, ms: u32) {
        let me = Rc::downgrade(self);
        self.timer.after(ms, move || if let Some(t) = me.upgrade() { t.hide() });
    }

    /// avoid: 같이 떠 있는 다른 팝업 — 겹치면 그 아래(모자라면 위)로 비켜서 띄움
    pub fn popup(self: &Rc<Self>, p: Popup, avoid: Option<Rect>) {
        per_monitor(|| {
            let style = p.look.max(1);
            let anchor = caret::anchor(p.at);
            let k = sys::scale_at(anchor.x, anchor.y);
            // 17.5px 처럼 반 픽셀 크기면 획이 두 픽셀에 걸쳐 번짐 (배율 125% 모니터에서 흐리게 보이던 원인)
            let size = px(if style == 2 && p.kind != Pop::Message { 13.0 } else { 14.0 } * k);
            let font = |s, b| Font::new("Malgun Gothic", s, b);
            let mut look = Look { main: font(size, false), bold: font(size, true), small: font(px(11.0 * k), false), fill: 0, line: 0, soft: 0, k, style, tail: 0, tail_x: 0, tail_down: false, body: Rect::default(), icon: Box4::default(), pieces: vec![] };
            look.build(p.kind, p.dark, p.main, p.small, p.on_icon.is_some());
            let (bw, bh) = look.measure();
            look.tail = if style == 3 { (6.0 * k) as i32 } else { 0 };
            let (w, mut h) = (bw, bh + look.tail);
            let (mut x, mut y) = caret::place(w, h, k, anchor);
            look.tail_down = y < anchor.y;
            if let Some(o) = avoid && o.intersects(&Rect::new(x, y, w, h)) {
                if look.tail > 0 { look.tail = 0; h = bh; }   // 단어 바로 옆이 아니므로 꼬리는 없앰
                let (gap, wa) = ((4.0 * k) as i32, sys::work_area(o.x, o.y));
                if o.bottom() + gap + h <= wa.bottom() { y = o.bottom() + gap; }
                else if o.y - gap - h >= wa.y { y = o.y - gap - h; }
                else { x = if o.right() + gap <= wa.right() - w { o.right() + gap } else { wa.x.max(o.x - gap - w) }; }   // 위아래 다 모자라면 옆으로
            }
            let edge = (16.0 * k) as i32;
            look.tail_x = (anchor.x + (6.0 * k) as i32 - x).min(w - edge).max(edge);
            self.placed.set(Rect::new(x, y, w, h));
            let shade = (8.0 * k).ceil() as i32;
            look.body = Rect::new(shade, shade, w, h);
            *self.look.borrow_mut() = Some(look);
            *self.on_icon.borrow_mut() = p.on_icon;
            *self.on_body.borrow_mut() = p.on_body;
            self.hover_icon.set(false);
            self.pressed.set(false);
            self.render();
            self.layer.show((x - shade, y - shade));
            self.hide_ms.set(p.ms);
            self.timer.stop();
            if p.ms > 0 && !self.hovering.get() { self.hide_after(p.ms); }
        });
    }

    fn render(&self) {
        let mut look = self.look.borrow_mut();
        let Some(look) = look.as_mut() else { return };
        let (b, p) = (look.body, self.placed.get());
        let (w, h) = (b.right() + b.x, b.bottom() + b.y);
        let img = Image::new(w, h);
        look.paint(&img.graphics(), self.hover_icon.get());
        self.layer.draw(&img, (w, h), (p.x - b.x, p.y - b.y));
    }

    fn over_icon(&self, x: i32, y: i32) -> bool { self.on_icon.borrow().is_some() && self.look.borrow().as_ref().is_some_and(|l| l.icon.contains(x as f32, y as f32)) }
    fn hover(&self, on: bool) { if self.hover_icon.replace(on) != on && self.is_showing() { per_monitor(|| self.render()); } }

    fn msg(self: &Rc<Self>, h: HWND, m: u32, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),   // 눌러도 입력 중인 창의 포커스를 안 뺏음
            WM_MOUSEMOVE => {
                if !self.hovering.replace(true) {
                    self.timer.stop();   // 마우스를 올려 둔 동안은 사라지지 않음 (버튼을 누를 시간)
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = unsafe { TrackMouseEvent(&mut t) };
                }
                self.hover(self.over_icon(sys::lo(l), sys::hi(l)));
            }
            WM_MOUSELEAVE => {
                self.hovering.set(false);
                self.pressed.set(false);
                self.hover(false);
                if self.hide_ms.get() > 0 && self.is_showing() { self.hide_after(1200); }
            }
            WM_SETCURSOR => {
                let hand = self.hover_icon.get() || self.on_body.borrow().is_some();
                unsafe { SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok()) };
                return Some(LRESULT(1));
            }
            WM_LBUTTONDOWN => self.pressed.set(true),
            WM_LBUTTONUP if self.pressed.replace(false) => {
                let (x, y) = (sys::lo(l), sys::hi(l));
                if !self.look.borrow().as_ref().is_some_and(|k| k.body.contains(x, y)) { return None; }
                let act = if self.over_icon(x, y) { self.on_icon.borrow().clone() } else { self.on_body.borrow().clone() };
                if act.is_none() && self.on_icon.borrow().is_some() { return None; }   // 본문 클릭에 할 일이 없으면 그대로 둠
                self.hide();
                if let Some(a) = act { a(); }
            }
            _ => return None,
        }
        None
    }
}

impl Look {
    /// 모양과 종류에 맞는 조각들
    fn build(&mut self, kind: Pop, dark: bool, main: &str, small: Option<&str>, button: bool) {
        let c = |light, night| rgb(if dark { night } else { light });
        let (mut ink, mut muted, accent) = (c(0x15181E, 0xF3F5F8), c(0x5F6978, 0xA5ADBB), c(0x2563EB, 0x8DB4FF));
        (self.fill, self.line, self.soft) = (c(0xFFFFFF, 0x2B2E36), c(0xD3D9E3, 0x474C58), c(0xF2F4F8, 0x3A3E49));
        let mut icon_ink = muted;
        let part = |part, text: &str, bold, ink| Piece { part, text: text.into(), small: None, bold, small_below: false, ink, small_ink: 0, w: 0.0 };
        let own = small.map(String::from);
        let mut l = vec![];
        if kind == Pop::Message {
            l.push(Piece { small: own, small_ink: muted, small_below: true, ..part(Part::Text, main, true, ink) });
        } else if self.style == 1 {
            if let Some(s) = small && kind == Pop::Done { l.push(part(Part::Text, s, false, muted)); l.push(part(Part::Text, "→", true, accent)); }
            if let Some(s) = small && kind == Pop::Undone { l.push(part(Part::Text, s, false, muted)); }
            l.push(part(Part::Text, main, true, ink));
            if let Some(s) = small && kind == Pop::Preview { l.push(part(Part::Key, s, false, ink)); }
            if button { l.push(part(Part::Line, "", false, 0)); }
            if kind == Pop::Done { icon_ink = accent; }
        } else {
            let done = kind == Pop::Done;
            if done || self.style == 2 && kind == Pop::Undone {   // 색으로 꽉 채움
                self.fill = rgb(if done { 0x2563EB } else { 0x5B6677 });
                self.line = self.fill;
                self.soft = rgb(if done { 0x4B80F0 } else { 0x76808F });
                (ink, icon_ink, muted) = (gfx::WHITE, gfx::WHITE, rgb(0xE6EDFF));
            } else if self.style == 2 { self.line = accent; ink = accent; }
            l.push(Piece { small: own.filter(|_| self.style == 3), small_ink: muted, ..part(Part::Text, main, true, ink) });
            if self.style == 2 && kind == Pop::Undone && let Some((_, learn)) = small.and_then(|s| s.split_once(" · ")) { l.push(part(Part::Text, learn, false, muted)); }   // 알약은 '되돌림'은 빼고 학습 결과만
        }
        if button { l.push(part(if kind == Pop::Preview { Part::Close } else { Part::Undo }, "", false, icon_ink)); }
        self.pieces = l;
    }

    fn gap(&self) -> f32 { px(7.0 * self.k) }
    fn pad(&self) -> f32 { px(if self.style == 1 { 9.0 } else { 11.0 } * self.k) }

    /// 조각 너비를 재고 몸통 크기(꼬리 제외)를 구함
    fn measure(&mut self) -> (i32, i32) {
        let img = Image::new(1, 1);
        let g = img.graphics();
        let (mut w, mut h, k) = (0.0, 0, self.k);
        for p in &mut self.pieces {
            p.w = match p.part {
                Part::Line => 1.0,
                Part::Close | Part::Undo => 16.0 * k,
                Part::Key => g.text_width(&p.text, &self.small) + 12.0 * k,
                Part::Text => {
                    h = h.max(self.main.height + if p.small.is_some() { self.small.height } else { 0 });
                    g.text_width(&p.text, if p.bold { &self.bold } else { &self.main }).max(p.small.as_ref().map_or(0.0, |s| g.text_width(s, &self.small)))
                }
            };
            w += p.w.ceil();
        }
        w += (self.pieces.len() - 1) as f32 * self.gap() + self.pad() * 2.0;
        (w.ceil() as i32, (h as f32 + if self.style == 2 { 6.0 } else { 10.0 } * k).ceil() as i32)
    }

    fn paint(&mut self, g: &G, hover: bool) {
        let (k, b, tail) = (self.k, self.body, self.tail as f32);
        let r = Box4::new(b.x as f32, b.y as f32 + if self.tail_down { 0.0 } else { tail }, b.w as f32, b.h as f32 - tail);
        let pen = if self.style == 2 { px(1.5 * k) } else { k.floor() }.max(1.0);
        let round = match self.style { 2 => (r.h / 2.0 - pen).min(14.0 * k), 1 => 8.0 * k, _ => 10.0 * k };
        for i in (1..=6).rev() {   // 부드러운 그림자: 조금씩 작은 옅은 네모를 겹침
            let mut s = r.grow(i as f32 * k);
            s.y += 1.5 * k;
            g.fill(&Shape::round_rect(s, round + i as f32 * k), 0x070A_142D);
        }
        let path = self.outline(r.grow(-pen / 2.0), round);
        g.fill(&path, self.fill);
        g.stroke(&path, &gfx::pen(self.line, pen));

        let (mut x, mid) = (r.x + self.pad(), r.y + r.h / 2.0);
        for p in &self.pieces {
            let w = p.w.ceil();
            match p.part {
                Part::Line => g.rect(Box4::new(x, px(mid - 8.0 * k), (k as i32).max(1) as f32, px(16.0 * k)), self.line),
                Part::Key => self.key(g, p, Box4::new(x, px(mid - 9.0 * k), w, px(18.0 * k))),
                Part::Close | Part::Undo => {
                    self.icon = Box4::new(x - 3.0 * k, r.y, w + 3.0 * k + self.pad(), r.h);   // 누르기 쉽게 끝까지
                    icon(g, p, Box4::new(x, px(mid - w / 2.0), w, w), hover.then_some(self.soft), k);
                }
                Part::Text => {
                    let (mh, sh) = (self.main.height as f32, self.small.height as f32);
                    let y = px(mid - (mh + if p.small.is_some() { sh } else { 0.0 }) / 2.0);
                    let top = if p.small.is_some() && !p.small_below { y + sh } else { y };
                    g.text(&p.text, if p.bold { &self.bold } else { &self.main }, p.ink, x, top);
                    if let Some(s) = &p.small { g.text(s, &self.small, p.small_ink, x, if p.small_below { y + mh } else { y }); }
                }
            }
            x += w + self.gap();
        }
    }

    /// 둥근 네모, 말풍선이면 꼬리까지 한 줄로 이은 테두리
    fn outline(&self, r: Box4, round: f32) -> Shape {
        if self.tail == 0 { return Shape::round_rect(r, round); }
        let (s, d, half) = (Shape::new(), round * 2.0, self.tail as f32);
        let t = (self.body.x + self.tail_x) as f32;
        s.arc(r.x, r.y, d, 180.0, 90.0);
        if !self.tail_down { s.line(&[(t - half, r.y), (t, r.y - half + 1.0), (t + half, r.y)]); }
        s.arc(r.right() - d, r.y, d, 270.0, 90.0).arc(r.right() - d, r.bottom() - d, d, 0.0, 90.0);
        if self.tail_down { s.line(&[(t + half, r.bottom()), (t, r.bottom() + half - 1.0), (t - half, r.bottom())]); }
        s.arc(r.x, r.bottom() - d, d, 90.0, 90.0).close();
        s
    }

    fn key(&self, g: &G, p: &Piece, r: Box4) {
        let k = self.k;
        g.fill(&Shape::round_rect(r, 4.0 * k), self.line);
        let top = Box4::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 1.0 - px(2.0 * k));   // 아래쪽은 키 두께
        g.fill(&Shape::round_rect(top, 3.4 * k), self.soft);
        g.text(&p.text, &self.small, p.ink, px(r.x + 6.0 * k), px(top.y + (top.h - self.small.height as f32) / 2.0));
    }
}

/// × 와 되돌리기 화살표를 선으로 그림 (글자로 쓰면 글꼴에 따라 위아래로 치우침)
fn icon(g: &G, p: &Piece, r: Box4, hover: Option<Color>, k: f32) {
    if let Some(c) = hover { g.ellipse(r.grow(1.5 * k), c); }
    let pen = gfx::pen(p.ink, 1.6).round_ends();
    g.scoped((r.x, r.y), (r.w / 16.0, r.w / 16.0), || {
        if p.part == Part::Close { g.lines(&pen, &[(4.2, 4.2), (11.8, 11.8)]); g.lines(&pen, &[(11.8, 4.2), (4.2, 11.8)]); return; }
        g.lines(&pen, &[(6.0, 3.0), (3.0, 6.0), (6.0, 9.0)]);
        let s = Shape::new();
        s.line(&[(3.4, 6.0), (9.5, 6.0)]).arc(6.0, 6.0, 7.0, 270.0, 180.0).line(&[(9.5, 13.0), (7.0, 13.0)]);
        g.stroke(&s, &pen);
    });
}

// ───────────────────────── 입력 위치 한/영 표시 ─────────────────────────
/// 글자 입력 위치(캐럿) 바로 아래에 붙는 작은 한/영 표시. 클릭이 통과하고 포커스를 안 가져감. 0.015초마다 캐럿을 따라감.
/// 캐럿 위치는 기본 캐럿 → 접근성 정보(MSAA/UIA) 순으로 찾고, 못 찾는 앱에서는 숨김
pub struct CaretMark {
    layer: Layer,
    style: Cell<i32>, mode: Cell<i32>, scale: Cell<f32>,
    /// 접근성 정보로 캐럿을 찾는 중 (겹쳐서 묻지 않음), 마지막으로 물어본 번호 (늦게 온 옛 답은 버림)
    finding: Cell<bool>, find_id: Cell<u32>,
    /// 키를 치거나 칸이 바뀌어서 다시 찾아야 함 (찾는 중에 친 키도 잊지 않게)
    want: Cell<bool>,
    /// caret 이 기본 캐럿에서 온 값
    from_sys: Cell<bool>,
    asked: Cell<Option<Instant>>,
    /// 마지막으로 키를 치거나 칸을 옮긴 때. 그 뒤 1초 동안 자주 다시 확인
    touched: Cell<Option<Instant>>,
    /// 그 창에서 포커스된 입력칸 영역 (Qt 캐럿 높이 계산용)
    field_focus: Cell<isize>, field: Cell<Option<Rect>>,
    /// 캐럿 폭이 홀수 픽셀 (표시 폭의 짝·홀을 맞춰야 정확히 가운데)
    odd: Cell<bool>,
    /// 캐럿 위에 놓임 (꼬리가 아래를 가리켜야 함)
    above: Cell<bool>,
    caret: Cell<Option<Rect>>, caret_focus: Cell<isize>,
    /// 끌려가듯 따라가기: 지금 그려진 자리(소수점까지)와 가야 할 자리
    cur: Cell<(f32, f32)>, target: Cell<(i32, i32)>, last_t: Cell<Option<Instant>>,
    anim: Timer,
    logged: Cell<Option<Instant>>,
}
/// 남은 거리가 0.02초마다 37% 로 줄어듦 → 0.06초면 거의 도착
const TAU: f64 = 0.02;

impl CaretMark {
    pub fn new() -> Rc<CaretMark> {
        let m = Rc::new(CaretMark { layer: Layer::new(), style: Cell::new(-1), mode: Cell::new(-1), scale: Cell::default(), finding: Cell::default(), find_id: Cell::default(), want: Cell::default(),
            from_sys: Cell::default(), asked: Cell::default(), touched: Cell::default(), field_focus: Cell::default(), field: Cell::default(), odd: Cell::default(), above: Cell::default(),
            caret: Cell::default(), caret_focus: Cell::default(), cur: Cell::default(), target: Cell::default(), last_t: Cell::default(), anim: Timer::default(), logged: Cell::default() });
        m.layer.create("한영 표시", true, Rc::new(|_, m, _, _| (m == WM_MOUSEACTIVATE).then_some(LRESULT(MA_NOACTIVATE as isize))));
        m
    }

    pub fn hide(&self) { self.anim.stop(); self.layer.hide(); }

    /// 프레임 간격이 들쭉날쭉해도 같은 속도로 이동
    fn glide(&self) {
        if !self.layer.shown.get() { self.anim.stop(); return; }
        let now = Instant::now();
        let dt = self.last_t.replace(Some(now)).map_or(0.0, |t| (now - t).as_secs_f64()).min(0.05);   // 잠깐 멈췄다 와도 한 번에 순간이동하지 않게
        let (to, c) = (self.target.get(), self.cur.get());
        let to = (to.0 as f32, to.1 as f32);
        let mut c = (caret_math::ease(c.0, to.0, dt, TAU), caret_math::ease(c.1, to.1, dt, TAU));
        if (c.0 - to.0).abs() < 0.5 && (c.1 - to.1).abs() < 0.5 { c = to; self.anim.stop(); }
        self.cur.set(c);
        per_monitor(|| self.layer.move_to((c.0.round_ties_even() as i32, c.1.round_ties_even() as i32)));
    }

    /// typed: 지난 확인 이후 키를 치거나 클릭함. avoid: 겹치면 안 되는 다른 팝업 자리 (알림·미리보기, 실제 픽셀)
    pub fn update(self: &Rc<Self>, st: i32, md: i32, typed: bool, avoid: &[Rect]) {
        if st == 0 || md < 0 || IN_PASSWORD.load(SeqCst) { self.hide(); self.caret.set(None); return; }
        let focus = sys::focus_window().0 as isize;
        let new_field = self.caret_focus.replace(focus) != focus;
        if new_field { self.caret.set(None); }
        let now = Instant::now();
        if typed || new_field { self.want.set(true); self.touched.set(Some(now)); }
        let since = self.asked.get().map_or(Duration::MAX, |t| now - t);
        let ms = Duration::from_millis;
        // 클릭 직후엔 앱이 캐럿을 아직 안 옮겼을 수 있어서 1초 동안 0.1초마다 다시 확인
        // 키를 친 순간엔 앱이 아직 글자를 안 그려서 옛 자리를 받음 → 처음 0.2초는 더 자주 (0.1초 주기면 브라우저 등에서 그만큼 늦게 따라감)
        if !self.from_sys.get() && let Some(t) = self.touched.get() && now - t < ms(1000) && since > ms(if now - t < ms(200) { 35 } else { 100 }) { self.want.set(true); }
        // 접근성 정보로 찾은 캐럿은 키 없이 사라질 수 있어서 떠 있는 동안 0.5초마다 다시 확인
        if self.caret.get().is_some() && !self.from_sys.get() && since > ms(500) { self.want.set(true); }

        let sys_caret = per_monitor(|| caret::system_caret(true));   // 기본 캐럿(보이는 것만): 바로 읽힘 (메모장·워드 등)
        if let Some(mut c) = sys_caret {
            if c.h < 6 { c = self.qt_caret(c, focus, typed); }
            // 한글 조합 중에는 캐럿이 글자를 덮는 네모가 됨 → 글자 오른쪽 끝(다음 글자를 칠 자리)을 캐럿으로 봄
            if COMPOSING.load(SeqCst) && c.w > c.h / 4 { c = Rect::new(c.right(), c.y, 1, c.h); }
            self.caret.set(Some(c));
            self.from_sys.set(true);
        } else {
            if self.from_sys.replace(false) { self.caret.set(None); }   // 기본 캐럿이 사라졌으면 옛 위치에 남기지 않음
            if since > ms(700) { self.finding.set(false); }             // 창이 닫히거나 멈춰서 답이 안 오면 버리고 다시 물음
            if self.want.get() && !self.finding.get() {
                // 기본 캐럿이 없는 앱(브라우저 등)은 접근성 정보로 찾음 — 느리고 상대 앱을 무겁게 할 수 있어서 키를 치거나 칸이 바뀔 때만
                self.want.set(false);
                self.finding.set(true);
                self.asked.set(Some(now));
                let id = self.find_id.get() + 1;
                self.find_id.set(id);
                let me = Rc::downgrade(self);
                caret::find(true, move |r| {
                    let Some(m) = me.upgrade().filter(|m| m.find_id.get() == id) else { return };
                    m.finding.set(false);
                    if sys::focus_window().0 as isize == m.caret_focus.get() && !m.from_sys.get() { m.caret.set(r); }
                });
            }
        }
        if *sys::TEST_MODE && self.logged.get().is_none_or(|t| now - t > ms(500)) {
            self.logged.set(Some(now));
            crate::store::log(format!("caretmark st={st} md={md} sys={} caret={:?} finding={}", sys_caret.is_some(), self.caret.get(), self.finding.get()));
        }
        match self.caret.get() { Some(c) => per_monitor(|| self.put(st, md, c, new_field, avoid)), None => self.hide() }
    }

    /// Qt: 보이는 기본 캐럿을 2×2 로, 그것도 폭 10 논리px '캐럿 상자'의 왼쪽 끝으로 알려 줌 (윗끝은 맞음).
    /// 측정(배율 1.75): 실제 캐럿 선 가운데 = 알려 준 x + 9~10px(약 5.2 논리px).
    /// 높이: 한 줄 입력칸은 글자 줄을 세로 가운데에 두므로 아래 끝 = 칸 위 + 칸 아래 - 캐럿 윗끝
    fn qt_caret(self: &Rc<Self>, c: Rect, focus: isize, typed: bool) -> Rect {
        let k = per_monitor(|| sys::scale_at(c.x, c.y));
        let r = |v: f32| (v * k).round_ties_even() as i32;
        if focus != self.field_focus.get() || typed {   // Qt 는 창 하나에 칸이 여럿이라 클릭·입력 때도 다시 물음
            if self.field_focus.replace(focus) != focus { self.field.set(None); }
            let me = Rc::downgrade(self);
            caret::focus_bounds(move |b| if let Some(m) = me.upgrade() && m.field_focus.get() == focus { m.field.set(b); });
        }
        let mut h = self.field.get().map_or(0, |f| f.y + f.bottom() - 2 * c.y + r(2.0));   // Qt 는 글자 줄을 칸 가운데보다 약 1논리px 아래에 둠
        if (h as f32) < 10.0 * k || h as f32 > 60.0 * k { h = r(17.0); }                   // 칸을 모르거나 여러 줄 칸이면 9pt 글자 한 줄 높이로
        Rect::new(c.x + r(5.2), c.y, 1, h)
    }

    fn put(self: &Rc<Self>, st: i32, md: i32, c: Rect, new_field: bool, avoid: &[Rect]) {
        let k = sys::scale_at(c.x, c.y);
        let odd = c.w & 1 == 1;
        if (st, md, odd) != (self.style.get(), self.mode.get(), self.odd.get()) || (k - self.scale.get()).abs() > 0.01 {
            self.style.set(st);
            self.mode.set(md);
            self.odd.set(odd);
            self.scale.set(k);
            self.draw();
        }
        let wa = sys::work_area(c.x, c.y);
        let (w, h) = self.layer.size.get();
        let gap = (3.0 * k) as i32;
        let hits = |x, y| avoid.iter().any(|a| a.intersects(&Rect::new(x, y, w, h)));
        // 캐럿 정중앙 바로 아래: 창 폭의 짝·홀을 캐럿 폭과 맞춰서 딱 나눠떨어짐. 좌우로는 밀지 않음 (화면 끝에서 조금 잘리더라도)
        let (x, mut y) = (c.x + (c.w - w) / 2, c.bottom() + gap);
        if y + h > wa.bottom() || hits(x, y) { y = c.y - h - gap; }   // 화면 아래 끝이거나 알림·미리보기와 겹치면 캐럿 위로
        let up = y < c.y;
        if self.above.replace(up) != up { self.draw(); }
        if hits(x, y) { self.hide(); return; }   // 위도 겹치면 잠깐 숨김
        let p = (x, y.max(wa.y));
        // 줄이 바뀌거나 멀리 옮기면 화면을 가로질러 미끄러지지 않고 바로 감
        let t = self.target.get();
        let far = (p.1 - t.1).abs() as f32 > (h as f32 / 2.0).floor().max(5.0 * k) || (p.0 - t.0).abs() as f32 > 160.0 * k;
        if !self.layer.shown.get() || new_field || far {
            self.anim.stop();
            self.cur.set((p.0 as f32, p.1 as f32));
            self.target.set(p);
            self.layer.show(p);
        } else if p != t {   // 타자를 치는 동안은 끌려가듯 따라감
            self.target.set(p);
            if !self.anim.is_on() {
                self.last_t.set(Some(Instant::now()));
                let me = Rc::downgrade(self);
                self.anim.every(10, move || if let Some(m) = me.upgrade() { m.glide() });
            }
        }
    }

    fn draw(&self) {
        let ((bw, bh), k) = (marks::size(self.style.get()), self.scale.get());
        let (w, h) = ((bw * k).round_ties_even() as i32, (bh * k).round_ties_even() as i32);
        // 캐럿 폭과 짝·홀이 다르면 한 칸 넓힌 창에 반 픽셀 옮겨 그림 → 크기는 늘 같고 정확히 가운데
        let pad = ((w & 1 == 1) != self.odd.get()) as i32;
        let img = Image::new(w + pad, h);
        let g = img.graphics();
        if pad == 1 { g.shift(0.5); }
        marks::paint(&g, self.style.get(), self.mode.get() == 1, w as f32, k, self.above.get());
        drop(g);
        self.layer.draw(&img, (w + pad, h), self.layer.at.get());
    }
}

// ───────────────────────── 마우스 커서 숨기기 ─────────────────────────
pub struct CursorHider { hidden: Cell<bool>, last_pos: Cell<(i32, i32)>, last_move: Cell<Instant> }
const CURSOR_IDS: [u32; 16] = [32512, 32513, 32514, 32515, 32516, 32642, 32643, 32644, 32645, 32646, 32648, 32649, 32650, 32651, 32671, 32672];

impl Default for CursorHider { fn default() -> Self { CursorHider { hidden: Cell::default(), last_pos: Cell::default(), last_move: Cell::new(Instant::now()) } } }

impl CursorHider {
    pub fn is_hidden(&self) -> bool { self.hidden.get() }

    pub fn tick(&self, s: &Settings, allowed: bool) {
        // 일시 정지 중이거나 기능이 꺼져 있으면 커서를 되살리고 아무것도 하지 않음
        if !allowed || !s.hide_idle && !s.hide_typing { self.show(); return; }
        let p = sys::cursor_pos();
        if self.last_pos.replace(p) != p { self.moved(); }
        if s.hide_idle && self.last_move.get().elapsed() >= Duration::from_secs(s.hide_idle_sec as u64) { self.hide(); }
    }

    pub fn moved(&self) { self.last_move.set(Instant::now()); self.show(); }

    pub fn hide(&self) {
        if self.hidden.replace(true) { return; }
        unsafe {
            let (w, h) = (GetSystemMetrics(SM_CXCURSOR), GetSystemMetrics(SM_CYCURSOR));
            let n = ((w + 15) / 16 * 2 * h) as usize;
            let (and, xor) = (vec![0xFFu8; n], vec![0u8; n]);   // 완전 투명
            for id in CURSOR_IDS {   // SetSystemCursor 가 핸들을 가져가므로 매번 새로 만듦
                if let Ok(c) = CreateCursor(Some(sys::module()), 0, 0, w, h, and.as_ptr().cast(), xor.as_ptr().cast()) && SetSystemCursor(c, SYSTEM_CURSOR_ID(id)).is_err() { let _ = DestroyCursor(c); }
            }
        }
    }

    pub fn show(&self) { if self.hidden.replace(false) { restore_cursors(); } }
}

/// 사용자의 원래 커서 테마로 되돌림
pub fn restore_cursors() { let _ = unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }; }
