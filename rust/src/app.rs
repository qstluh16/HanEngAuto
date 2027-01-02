//! 트레이 앱: 엔진과 화면(알림·표시·설정 창)을 이음
use crate::caret;
use crate::clip;
use crate::core::Rect;
use crate::engine::{ConvRecord, Engine, Event, Shared, restore_modifiers};
use crate::form::MainForm;
use crate::gfx::{self, AppState, Box4};
use crate::guard::Guard;
use crate::help::HelpForm;
use crate::popup::{CaretMark, CursorHider, Pop, Popup, Toast, restore_cursors};
use crate::store::{self, *};
use crate::sys::{self, Input, TEST_MODE, Timer, ime, per_monitor, wide};
use crate::ui::{self, destroy, message, theme};
use crate::{startup, updater, words};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const WM_TRAY: u32 = WM_APP + 2;
type Job = Box<dyn FnOnce()>;

/// 두 번째 실행이 보내는 "창 띄워 줘" (C# 판과 같은 이름이라 서로 통함)
pub fn show_me_message() -> u32 { unsafe { RegisterWindowMessageW(w!("HanEngAuto_ShowWindow")) } }

#[derive(Default)]
struct Timers { tick: Timer, later: Timer, keep: Timer, caret: Timer }
/// 입력 위치 (팝업을 바꿀 단어 바로 아래에 띄우기 위함): 자리, 그때의 입력칸, 구한 때
type Anchor = (Option<Rect>, isize, Instant);

pub struct App {
    me: Weak<App>, pub sh: Rc<Shared>, engine: OnceCell<Rc<Engine>>, pub guard: RefCell<Guard>, pub guard_reason: RefCell<Option<String>>,
    pub recent: RefCell<VecDeque<Rc<ConvRecord>>>, pub recent_version: Cell<i32>, pub ignore_version: Cell<i32>,
    running: Cell<bool>, cursor: CursorHider, cursor_pending: Cell<bool>, sel_busy: Cell<bool>, ticks: Cell<u32>,
    /// 지난 확인 이후 키를 치거나 클릭함 (캐럿을 접근성 정보로 다시 찾을 때)
    caret_moved: Cell<bool>,
    h: Cell<HWND>, toast: Rc<Toast>, preview: Rc<Toast>, mark: Rc<CaretMark>, form: RefCell<Option<Rc<MainForm>>>, help: RefCell<Option<Rc<HelpForm>>>,
    icon: Cell<HICON>, icon_state: Cell<Option<AppState>>, tray_text: RefCell<String>,
    timers: Timers, later: RefCell<VecDeque<Job>>, pending_preview: RefCell<Option<String>>, preview_queued: Cell<bool>, shown_preview: RefCell<Option<String>>, anchor: Cell<Option<Anchor>>,
    /// 상태가 바뀐 기록 (진단 파일용, 메모리에만). 창 종류만 적고 제목·친 글자는 적지 않음
    status_log: RefCell<VecDeque<String>>, last_status: RefCell<String>,
    exiting: Cell<bool>, pub quit: Cell<bool>,
}

impl App {
    pub fn start(show_window: bool) -> Rc<App> {
        let _ = std::fs::create_dir_all(store::dir());
        startup::fix_path();
        let (mut s, mut det, mut ignore, mut force, mut undo) = (Settings::default(), words::new_detector(), IgnoreStore::default(), ForceStore::default(), UndoCounter::default());
        s.load();
        det.level = s.level;
        ignore.reload_if_changed(&mut det);
        force.reload_if_changed(&mut det);
        undo.load();
        caret::warm();
        let sh = Rc::new(Shared { s: RefCell::new(s), det: RefCell::new(det), ignore: RefCell::new(ignore), force: RefCell::new(force), undo: RefCell::new(undo) });
        let app = Rc::new_cyclic(|me: &Weak<App>| App {
            me: me.clone(), sh: sh.clone(), engine: OnceCell::new(), guard: RefCell::default(), guard_reason: RefCell::default(), recent: RefCell::default(), recent_version: Cell::default(), ignore_version: Cell::default(),
            running: Cell::default(), cursor: CursorHider::default(), cursor_pending: Cell::default(), sel_busy: Cell::default(), ticks: Cell::default(), caret_moved: Cell::default(),
            h: Cell::default(), toast: Toast::new("변환 알림"), preview: Toast::new("미리보기"), mark: CaretMark::new(), form: RefCell::default(), help: RefCell::default(),   // 제목은 화면에 안 보임 (자동 시험이 창을 찾는 데 씀)
            icon: Cell::default(), icon_state: Cell::default(), tray_text: RefCell::default(), timers: Timers::default(), later: RefCell::default(), pending_preview: RefCell::default(), preview_queued: Cell::default(),
            shown_preview: RefCell::default(), anchor: Cell::default(), status_log: RefCell::default(), last_status: RefCell::default(), exiting: Cell::default(), quit: Cell::default(),
        });
        let (a, b) = (app.me.clone(), app.me.clone());
        let _ = app.engine.set(Engine::new(sh, Box::new(move |e| if let Some(x) = a.upgrade() { x.event(e); }), Box::new(move |x, y| b.upgrade().is_some_and(|a| a.own_popup_at(x, y)))));
        app.make_tray();
        let t = app.me.clone();
        app.timers.tick.every(150, move || if let Some(a) = t.upgrade() { a.tick(); });
        app.tick();
        if show_window { app.show_window(); }
        app
    }
    pub fn engine(&self) -> &Rc<Engine> { self.engine.get().expect("엔진은 시작할 때 만듦") }
    fn rc(&self) -> Rc<App> { self.me.upgrade().expect("살아 있는 동안만 불림") }
    /// 나중에 부를 때도 이 앱이 살아 있으면 f 실행
    fn on(&self, f: impl Fn(&Rc<App>) + 'static) -> impl Fn() + 'static { let me = self.me.clone(); move || if let Some(a) = me.upgrade() { f(&a); } }

    // ── 엔진이 알려 온 일. 후킹 안에서 불리므로 무거운 일은 하지 않고 미룸 ──
    fn event(&self, e: Event) {
        match e {
            Event::Converted(r) => self.later(move |a| a.converted(&r)),
            Event::Preview(p) => {
                *self.pending_preview.borrow_mut() = p;
                if !self.preview_queued.replace(true) { self.later(|a| { a.preview_queued.set(false); let p = a.pending_preview.borrow().clone(); a.show_preview(p); }); }
            }
            Event::ImeWarning => self.later(|a| a.say("한국어 입력기가 아니에요", "Win + Space 로 '한국어'를 고르면 자동 변환이 동작합니다", 3500, None)),
            Event::Selection(toggle) => self.later(move |a| a.convert_selection(toggle)),
            Event::Clicked => {
                // 클릭하고 0.08초 뒤에 바로 한/영 맞추기 확인 (0.15초 주기 타이머를 기다리지 않음)
                self.timers.keep.after(80, self.on(|a| if a.running.get() { a.engine().tick(); }));
                self.caret_moved.set(true);
            }
            Event::Typed => {
                self.caret_moved.set(true);
                if self.running.get() && !self.cursor.is_hidden() && self.sh.s.borrow().hide_typing && !self.cursor_pending.replace(true) { sys::defer(self.on(|a| { a.cursor_pending.set(false); a.cursor.hide(); })); }
            }
            Event::MouseMoved => if self.cursor.is_hidden() && !self.cursor_pending.replace(true) { sys::defer(self.on(|a| { a.cursor_pending.set(false); a.cursor.moved(); })); },
        }
    }

    /// 타이머 메시지는 키 입력보다 늦게 처리되므로, 이 프로그램이 보낸 키 입력(변환)이 먼저 끝난 뒤에 알림 창이 뜸 (연습장처럼 이 프로그램 창에서 칠 때 중요)
    fn later(&self, f: impl FnOnce(&Rc<App>) + 'static) {
        let me = self.me.clone();
        self.later.borrow_mut().push_back(Box::new(move || if let Some(a) = me.upgrade() { f(&a); }));
        if !self.timers.later.is_on() {
            self.timers.later.after(15, self.on(|a| while let Some(f) = { let j = a.later.borrow_mut().pop_front(); j } { sys::guard("later", f); }));
        }
    }

    fn tick(&self) {
        let (reason, mark, enabled) = {
            let (s, mut d) = (self.sh.s.borrow(), self.sh.det.borrow_mut());
            d.level = s.level;
            (self.guard.borrow_mut().check(&s), s.caret_mark, s.enabled)
        };
        let run = enabled && reason.is_none();
        *self.guard_reason.borrow_mut() = reason;
        self.running.set(run);
        self.engine().set_active(run);
        if run && mark > 0 && !self.timers.caret.is_on() { self.timers.caret.every(15, self.on(|a| a.caret_tick())); }
        if run { self.engine().tick(); } else { self.preview.hide(); self.toast.hide(); }   // 멈춘 동안에는 되돌릴 수 없음
        self.cursor.tick(&self.sh.s.borrow(), run);
        caret::watch_passwords(run);
        self.update_icon();
        self.log_status();
        self.ticks.set(self.ticks.get().wrapping_add(1));
        if self.ticks.get() % 20 == 0 {
            let mut d = self.sh.det.borrow_mut();
            let (a, b) = (self.sh.ignore.borrow_mut().reload_if_changed(&mut d), self.sh.force.borrow_mut().reload_if_changed(&mut d));
            if a || b { self.bump(); }
        }
        let form = self.form.borrow().clone();
        if let Some(f) = form && ui::is_visible(f.h.get()) { f.refresh(); }
    }
    fn bump(&self) { self.ignore_version.set(self.ignore_version.get() + 1); }

    /// 입력 위치 표시는 빨리 따라가야 해서 0.015초마다 (기본 캐럿 읽기는 가벼움, 접근성 조회는 키를 칠 때만)
    fn caret_tick(&self) {
        let st = self.sh.s.borrow().caret_mark;
        if !self.running.get() || st == 0 { self.mark.hide(); self.timers.caret.stop(); return; }   // 다시 필요해지면 tick 이 켬
        let moved = self.caret_moved.replace(false);
        self.engine().refresh_mode_after_key();
        let avoid: Vec<Rect> = [self.toast.placed(), self.preview.placed()].into_iter().flatten().collect();
        self.mark.update(st, self.engine().cached_mode.get(), moved, &avoid);
    }

    // ── 상태 ──
    pub fn cursor_running(&self) -> bool { let s = self.sh.s.borrow(); self.running.get() && (s.hide_idle || s.hide_typing) }
    pub fn state(&self) -> AppState {
        if !self.sh.s.borrow().enabled { return AppState::Paused; }
        if self.guard_reason.borrow().is_some() { return AppState::Guarded; }
        if !self.engine().active() { return AppState::NotKorean; }   // 후킹이 막힘: 한/영을 알아도 아무것도 못 함
        match self.engine().cached_mode.get() { 1 => AppState::Hangul, 0 => AppState::English, _ => AppState::NotKorean }
    }
    /// 지금 동작하는지, 아니면 왜 안 하는지 (설정 창 위쪽·트레이·진단 파일이 같이 씀)
    pub fn status_text(&self) -> String {
        match self.state() {
            AppState::Paused => "일시 정지됨".into(),
            AppState::Guarded => format!("자동 일시 정지됨 · {}", self.guard_reason.borrow().as_deref().unwrap_or("")),
            _ if !self.engine().active() => "동작 못 함 · 보안 프로그램 등이 키보드 감시를 막고 있음".into(),
            AppState::Hangul => "동작 중 · 지금 한글 모드".into(),
            AppState::English => "동작 중 · 지금 영문 모드".into(),
            AppState::NotKorean => format!("대기 중 · {}", ime::why().unwrap_or("확인 중")),
        }
    }
    fn log_status(&self) {
        let s = format!("{}  [창 종류: {}]", self.status_text(), sys::class_name(unsafe { GetForegroundWindow() }));
        if *self.last_status.borrow() == s { return; }
        let mut l = self.status_log.borrow_mut();
        l.push_back(format!("{} {s}", sys::now("%H:%M:%S")));
        if l.len() > 60 { l.pop_front(); }
        *self.last_status.borrow_mut() = s;
    }

    fn diagnosis(&self) -> String {
        let build = sys::Key::open(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").and_then(|k| k.string("CurrentBuildNumber")).unwrap_or_default();
        let (s, e) = (self.sh.s.borrow(), self.engine());
        let on = |b| if b { "켜짐" } else { "꺼짐" };
        [format!("{} 문제 진단 {}", store::title(), sys::now("%Y-%m-%d %H:%M")),
         format!("Windows 빌드 {build}, 러스트판, 64비트, 관리자 권한: {}", if sys::is_admin() { "예" } else { "아니요" }),
         format!("설치된 키보드: {}", ime::layouts()),
         format!("키보드 감시: {}, 끊겨서 다시 연결한 횟수: {}", on(e.active()), e.rehooks.get()),
         format!("화면 글자로 한/영을 바로잡은 횟수: {}", e.mode_fixes.get()),
         format!("이번 실행에서 바꾼 단어 수: {}", self.recent_version.get()),
         format!("자동 변환: {}, 안티치트 멈춤: {}, 전체 화면 멈춤: {}, 게임 멈춤: {}", on(s.auto_convert), on(s.ac_guard), on(s.fullscreen_guard), on(s.win_games)),
         String::new(), "[상태 기록]".into()].into_iter().chain(self.status_log.borrow().iter().cloned()).map(|l| l + "\r\n").collect()
    }
    pub fn save_diagnosis(&self, owner: HWND) {
        let text = self.diagnosis();
        let Some(p) = ui::save_dialog(owner, "진단 파일 (*.txt)|*.txt", &format!("한영자동전환_진단_{}.txt", sys::now("%Y%m%d_%H%M"))) else { return };
        if let Err(e) = std::fs::write(p, with_bom(&text)) { message(owner, &format!("저장하지 못했습니다.\n{e}"), "문제 진단", MB_OK | MB_ICONWARNING); }
    }

    // ── 단어 목록 ──
    pub fn add_ignore(&self, w: &str) {
        let d = &mut self.sh.det.borrow_mut();
        self.sh.force.borrow_mut().remove_keys(d, &IgnoreStore::normalize(w));
        self.sh.ignore.borrow_mut().add(d, w);
        self.bump();
    }
    pub fn add_force(&self, w: &str) {
        let d = &mut self.sh.det.borrow_mut();
        self.sh.ignore.borrow_mut().remove(d, &ForceStore::keys(w));
        self.sh.force.borrow_mut().add(d, w);
        self.bump();
    }
    pub fn remove_word(&self, w: &str, force: bool) {
        let d = &mut self.sh.det.borrow_mut();
        if force { self.sh.force.borrow_mut().remove(d, w) } else { self.sh.ignore.borrow_mut().remove(d, w) }
        self.bump();
    }

    // ── 알림과 미리보기 ──
    /// 입력 위치를 구해서 done 호출. fresh 가 아니면 같은 입력칸에서 최근에 구한 위치를 다시 씀 (단어 시작 위치 유지)
    fn with_anchor(&self, fresh: bool, done: impl FnOnce(&Rc<App>, Option<Rect>) + 'static) {
        let focus = sys::focus_window().0 as isize;
        if !fresh && let Some((at, f, t)) = self.anchor.get() && f == focus && t.elapsed() < Duration::from_secs(8) { done(&self.rc(), at); return; }
        let me = self.me.clone();
        caret::find(false, move |r| if let Some(a) = me.upgrade() { a.anchor.set(Some((r, focus, Instant::now()))); done(&a, r); });
    }
    fn dark(&self) -> bool { theme::want_dark(self.sh.s.borrow().theme) }

    fn converted(&self, r: &Rc<ConvRecord>) {
        if r.undone.get() { self.bump(); } else {
            let mut l = self.recent.borrow_mut();
            l.push_front(r.clone());
            l.truncate(50);
        }
        self.recent_version.set(self.recent_version.get() + 1);
        self.show_preview(None);
        if self.sh.s.borrow().notify == 0 { return; }
        let undone = r.undone.get();
        let small = if undone { self.engine().last_learn.borrow().as_ref().map_or("되돌림".into(), |t| format!("되돌림 · {t}")) } else { r.before() };
        let r = r.clone();
        // 미리보기를 띄울 때 구한 위치(단어 시작) 바로 아래에 띄움
        self.with_anchor(false, move |a, at| {
            let look = a.sh.s.borrow().notify;
            if !a.running.get() || look == 0 { return; }   // 위치를 찾는 사이에 멈췄음
            let (me, r2) = (a.me.clone(), r.clone());
            let undo: Rc<dyn Fn()> = Rc::new(move || if let Some(a) = me.upgrade() && (!a.running.get() || !a.engine().undo_record(&r2)) { a.say("되돌릴 수 없어요", "그 뒤로 글자를 더 쳤거나 다른 곳을 눌렀어요", 2200, at); });
            let main = if undone { r.before() } else { r.after() };
            a.toast.popup(Popup { look, dark: a.dark(), kind: if undone { Pop::Undone } else { Pop::Done }, main: &main, small: Some(&small), ms: 1600, at, on_icon: (!undone).then_some(undo), on_body: None }, a.preview.placed());
        });
    }

    /// 안내 두 줄. 쓰고 있는 모양을 따름
    fn say(&self, main: &str, small: &str, ms: u32, at: Option<Rect>) {
        let look = { let s = self.sh.s.borrow(); if s.notify > 0 { s.notify } else { s.preview } };
        self.toast.popup(Popup { look, dark: self.dark(), kind: Pop::Message, main, small: Some(small), ms, at, on_icon: None, on_body: None }, self.preview.placed());
    }

    /// 엔진의 마우스 후킹용: 이 화면 좌표(실제 픽셀)가 떠 있는 알림·미리보기 위인지
    fn own_popup_at(&self, x: i32, y: i32) -> bool { [self.toast.placed(), self.preview.placed()].into_iter().flatten().any(|r| r.contains(x, y)) }

    fn show_preview(&self, p: Option<String>) {
        let p = p.filter(|_| self.running.get() && self.sh.s.borrow().preview != 0);
        let first = self.shown_preview.replace(p.clone()).is_none();   // 새 단어의 첫 미리보기면 입력 위치를 새로 구함
        if p.is_none() { self.preview.hide(); return; }
        self.with_anchor(first, move |a, at| {
            let Some(text) = a.shown_preview.borrow().clone() else { return };   // 위치를 찾는 사이에 단어가 끝났음
            let (look, key) = { let s = a.sh.s.borrow(); (s.preview, s.trigger_keys.first().map(|k| k.to_string())) };
            a.preview.popup(Popup { look, dark: a.dark(), kind: Pop::Preview, main: &text, small: key.as_deref(), ms: 0, at,
                on_icon: Some(Rc::new(a.on(|a| if a.running.get() { a.engine().skip_word(); }))),        // ×: 이 단어는 안 바꿈
                on_body: Some(Rc::new(a.on(|a| if a.running.get() { a.engine().convert_now(); }))) },   // 본문: 지금 바로 바꿈
                a.toast.placed());
        });
    }

    // ── 선택한 글 통째로 변환 (클립보드 이용, 끝나면 원래 클립보드로 되돌림) ──
    fn convert_selection(&self, toggle_if_empty: bool) {
        if !self.running.get() || self.sel_busy.replace(true) { return; }
        sys::guard("selection", || self.selection(toggle_if_empty));
        self.sel_busy.set(false);
    }
    fn restore_clip(&self, s: Option<clip::Saved>) { if let Some(s) = s && let Err(e) = clip::restore(self.h.get(), s) { log(format!("clipboard restore: {e}")); } }

    fn selection(&self, toggle_if_empty: bool) {
        let (h, engine) = (self.h.get(), self.engine());
        let (saved, seq0) = (clip::save(h), clip::sequence());
        let press = |vk: i32, hangul_key: bool| {
            let mut i = Input::default();
            let held = engine.release_modifiers(&mut i);
            i.down(0xA2); i.key(vk); i.up(0xA2);
            if hangul_key { i.key(0x15); }
            restore_modifiers(&mut i, &held);
            i.send();
        };
        press(0x43, false);   // Ctrl+C

        // 한/영 키로 부른 경우: 선택한 글이 없으면 빨리 한/영 전환으로 넘어가야 해서 짧게 기다림 (복사는 보통 0.1초 안에 끝남)
        let (start, limit, mut text) = (Instant::now(), Duration::from_millis(if toggle_if_empty { 250 } else { 800 }), None);
        while start.elapsed() < limit {
            ui::do_events();   // 이 프로그램 창(연습장)에서 복사하는 경우도 처리되도록
            std::thread::sleep(Duration::from_millis(15));
            if clip::sequence() != seq0 { std::thread::sleep(Duration::from_millis(30)); text = clip::text(h); break; }
        }
        if *TEST_MODE { log(format!("sel toggle={toggle_if_empty} text={text:?} changed={}", clip::sequence() != seq0)); }
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            self.restore_clip(saved);
            if toggle_if_empty {   // 한/영 키로 불렀는데 선택한 글이 없음 → 원래 한/영 키처럼 전환만
                engine.user_toggled_mode();
                let mut i = Input::default();
                i.key(0x15);
                i.send();
            } else { self.say("선택한 글이 없어요", "글을 드래그로 선택한 뒤 단축키를 누르세요", 2200, None); }
            return;
        };
        let (converted, to_hangul) = self.sh.det.borrow().convert_selection(&text);
        if converted == text { self.restore_clip(saved); return; }
        if let Err(e) = clip::set_text(h, &converted) { log(format!("clipboard: {e}")); self.restore_clip(saved); return; }
        let ours = clip::sequence();
        let mode = ime::mode();
        press(0x56, mode >= 0 && (mode == 1) != to_hangul);   // Ctrl+V, 그리고 바꾼 언어로 한/영 전환
        if saved.is_some() {
            // 붙여넣기가 끝날 시간을 준 뒤 원래 클립보드로 되돌림. 그 사이 사용자가 새로 복사했으면 그대로 둠
            let me = self.me.clone();
            sys::after(600, move || if let Some(a) = me.upgrade() && clip::sequence() == ours { a.restore_clip(saved); });
        }
        if self.sh.s.borrow().notify > 0 {
            let short = |s: &str| { let s = s.replace(['\r', '\n'], " "); if s.chars().count() > 24 { s.chars().take(24).collect::<String>() + "…" } else { s } };
            let (main, small) = (short(&converted), short(&text));
            self.with_anchor(true, move |a, at| { let look = a.sh.s.borrow().notify; a.toast.popup(Popup { look, dark: a.dark(), kind: Pop::Done, main: &main, small: Some(&small), ms: 1800, at, on_icon: None, on_body: None }, a.preview.placed()); });
        }
    }

    // ── 설정 백업 / 가져오기 ──
    pub fn export_settings(&self, owner: HWND) {
        self.sh.s.borrow().save();
        let Some(p) = ui::save_dialog(owner, "설정 백업 파일 (*.txt)|*.txt", &format!("한영자동전환_설정_{}.txt", sys::now("%Y%m%d"))) else { return };
        match std::fs::write(&p, with_bom(&backup_text())) {
            Ok(()) => message(owner, &format!("설정, 단어 목록, 단축키를 저장했습니다.\n{}", p.display()), "설정 백업", MB_OK | MB_ICONINFORMATION),
            Err(e) => message(owner, &format!("저장하지 못했습니다.\n{e}"), "설정 백업", MB_OK | MB_ICONWARNING),
        };
    }

    pub fn import_settings(&self, owner: HWND) {
        const T: &str = "설정 가져오기";
        let Some(p) = ui::open_dialog(owner, "설정 백업 파일 (*.txt)|*.txt|모든 파일 (*.*)|*.*") else { return };
        let fail = |e: std::io::Error, h| { log(format!("import: {e}")); message(h, &format!("설정을 가져오지 못했습니다.\n{e}"), T, MB_OK | MB_ICONWARNING); };
        let parts = match read_text(&p) { Ok(t) => parse_backup(&t), Err(e) => return fail(e, owner) };
        if !parts.iter().any(|x| x.0 == "settings") { message(owner, "이 프로그램의 설정 백업 파일이 아닙니다.", T, MB_OK | MB_ICONWARNING); return; }
        if !message(owner, "지금 설정과 단어 목록을 백업 파일 내용으로 바꿉니다. 계속할까요?", T, MB_YESNO | MB_ICONQUESTION) { return; }
        for (name, path) in backup_files() {
            if let Some((_, t)) = parts.iter().find(|x| x.0 == name) && let Err(e) = save_file(&path, t) { return fail(e, owner); }
        }
        {
            let d = &mut self.sh.det.borrow_mut();
            self.sh.s.borrow_mut().load();
            self.sh.ignore.borrow_mut().reload_if_changed(d);
            self.sh.force.borrow_mut().reload_if_changed(d);
            self.sh.undo.borrow_mut().load();
        }
        self.bump();
        self.tick();
        let old = self.form.take();   // 먼저 떼어 놓음: '창을 닫아도 계속 실행'이 꺼진 설정이면 창을 닫을 때 프로그램이 끝나 버렸음
        self.show_window();
        if let Some(o) = old { destroy(o.h.get()); }
        message(self.form_window().unwrap_or_default(), "설정을 가져왔습니다.", T, MB_OK | MB_ICONINFORMATION);
    }

    // ── 창 ──
    pub fn form_window(&self) -> Option<HWND> { self.form.borrow().as_ref().map(|f| f.h.get()) }
    pub fn show_window(&self) { self.show_form(0, None, None) }

    fn show_form(&self, page: usize, center: Option<(i32, i32)>, top_left: Option<(i32, i32)>) {
        let app = self.rc();
        let old = self.form.borrow().clone();
        let f = old.unwrap_or_else(|| { let f = MainForm::open(&app, page, center, top_left); *self.form.borrow_mut() = Some(f.clone()); f });
        bring(f.h.get());
        f.refresh();
        updater::auto_check(&app);
    }
    /// 설정 창이 닫힘
    pub fn form_closed(&self, h: HWND) {
        if self.form_window() != Some(h) { return; }   // 색을 바꿔 다시 만든 경우
        let _gone = self.form.take();
        if !self.sh.s.borrow().close_to_tray && !self.exiting.get() { self.exit(); }   // '창을 닫아도 계속 실행'을 끄면 종료
    }
    /// 화면 색이 바뀌었을 때: 그 색으로 다시 만듦 (같은 메뉴, 같은 자리)
    pub fn reopen_window(&self, page: usize) {
        let Some(old) = self.form.take() else { return };
        let h = old.h.get();
        let (max, r) = per_monitor(|| {
            let max = unsafe { IsZoomed(h) }.as_bool();
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            (max, if max && unsafe { GetWindowPlacement(h, &mut p) }.is_ok() { sys::rect(p.rcNormalPosition) } else { sys::window_rect(h).unwrap_or_default() })
        });
        self.show_form(page, Some((r.x + r.w / 2, r.y + r.h / 2)), Some((r.x, r.y)));
        if max && let Some(n) = self.form_window() { let _ = unsafe { ShowWindow(n, SW_MAXIMIZE) }; }
        destroy(h);
    }
    pub fn show_help(&self) {
        let old = self.help.borrow().clone();
        let f = old.unwrap_or_else(|| {
            let f = HelpForm::open(self.sh.s.borrow().theme, Rc::new(self.on(|a| { let _gone = a.help.take(); })));
            *self.help.borrow_mut() = Some(f.clone());
            f
        });
        bring(f.h.get());
    }
    pub fn set_enabled(&self, on: bool) {
        { let mut s = self.sh.s.borrow_mut(); s.enabled = on; s.save(); }
        self.tick();
    }

    // ── 트레이 ──
    fn make_tray(&self) {
        let (me, show, bar) = (self.me.clone(), show_me_message(), unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
        let h = sys::window("HanEngAuto_Msg", WS_OVERLAPPED, WINDOW_EX_STYLE(0), Rect::default(), None, Rc::new(move |_, m, w, l| {
            let a = me.upgrade()?;
            match m {
                _ if m == show => a.show_window(),
                _ if m == bar => { a.icon_state.set(None); a.tray_text.borrow_mut().clear(); a.update_icon(); }   // 탐색기가 다시 켜지면 아이콘도 다시
                WM_TRAY => match l.0 as u32 { WM_LBUTTONUP => a.show_window(), WM_RBUTTONUP => a.menu(), _ => {} },
                WM_ENDSESSION if w.0 != 0 => restore_cursors(),
                _ => return None,
            }
            Some(LRESULT(0))
        }));
        if sys::is_admin() { for m in [show, bar] { let _ = unsafe { ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None) }; } }   // 일반 권한으로 다시 실행한 쪽이 '창 띄워 줘'를 보낼 수 있게
        self.h.set(h);
    }
    fn notify(&self, what: NOTIFY_ICON_MESSAGE) -> bool {
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.h.get(), uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP, uCallbackMessage: WM_TRAY, hIcon: self.icon.get(), ..Default::default() };
        for (a, b) in d.szTip.iter_mut().take(127).zip(self.tray_text.borrow().encode_utf16()) { *a = b; }
        unsafe { Shell_NotifyIconW(what, &d) }.as_bool()
    }
    fn update_icon(&self) {
        let (text, st) = (format!("{} - {}", store::title(), self.status_text()), self.state());
        if *self.tray_text.borrow() == text && self.icon_state.get() == Some(st) { return; }
        *self.tray_text.borrow_mut() = text;
        let mut old = HICON::default();
        if self.icon_state.get() != Some(st) {
            let (w, h) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
            let img = gfx::Image::new(w, h);
            gfx::state_icon(&img.graphics(), Box4::new(0.0, 0.0, w as f32, h as f32), st);
            old = self.icon.replace(img.hicon());
        }
        // 로그인 직후처럼 작업 표시줄이 아직 준비 안 됐으면 다음 차례에 다시
        self.icon_state.set((self.notify(NIM_MODIFY) || self.notify(NIM_ADD)).then_some(st));
        if !old.is_invalid() { let _ = unsafe { DestroyIcon(old) }; }
    }
    fn menu(&self) {
        let h = self.h.get();
        let n = unsafe {
            let Ok(m) = CreatePopupMenu() else { return };
            let add = |id: usize, text: &str, how| { let _ = AppendMenuW(m, how, id, PCWSTR(wide(text).as_ptr())); };
            add(0, &store::title(), MF_STRING | MF_GRAYED);
            add(0, "", MF_SEPARATOR);
            add(1, "설정 열기", MF_STRING);
            add(2, "사용 설명서", MF_STRING);
            add(3, "일시 정지", if self.sh.s.borrow().enabled { MF_STRING } else { MF_STRING | MF_CHECKED });
            add(0, "", MF_SEPARATOR);
            add(4, "문제 진단 저장...", MF_STRING);
            add(5, "종료", MF_STRING);
            let _ = SetMenuDefaultItem(m, 1, 0);
            let (x, y) = sys::cursor_pos();
            let _ = SetForegroundWindow(h);   // 이게 없으면 다른 곳을 눌러도 메뉴가 안 닫힘
            let n = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN).0, x, y, h, None).0;
            let _ = PostMessageW(Some(h), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(m);
            n
        };
        match n {
            1 => self.show_window(),
            2 => self.show_help(),
            3 => { let on = self.sh.s.borrow().enabled; self.set_enabled(!on); }
            4 => self.save_diagnosis(HWND::default()),
            5 => self.exit(),
            _ => {}
        }
    }

    // ── 끝내기 ──
    /// 관리자 권한으로 다시 시작 (Windows 확인 창에서 '아니요'면 false, 그대로 계속 실행)
    pub fn restart_elevated(&self) -> bool { let ok = startup::relaunch_elevated("/restart"); if ok { self.exit(); } ok }

    pub fn exit(&self) {
        if self.exiting.replace(true) { return; }
        let t = &self.timers;
        for x in [&t.tick, &t.later, &t.keep, &t.caret] { x.stop(); }
        self.engine().set_active(false);
        restore_cursors();
        self.notify(NIM_DELETE);
        self.toast.hide();
        self.preview.hide();
        self.mark.hide();
        let (help, form) = (self.help.take(), self.form.take());
        for h in [help.map(|f| f.h.get()), form.map(|f| f.h.get())].into_iter().flatten() { destroy(h); }
        destroy(self.h.get());
        self.quit.set(true);
        sys::post(|| {});   // 메시지 고리를 깨움
    }
}

fn bring(h: HWND) { unsafe { let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW }); let _ = SetForegroundWindow(h); } }

fn backup_files() -> [(&'static str, std::path::PathBuf); 4] { [("settings", settings_path()), ("ignore", ignore_path()), ("force", force_path()), ("undo_counts", undo_path())] }

fn backup_text() -> String {
    let mut t = format!("# {} 설정 백업 {}\r\n", store::title(), sys::now("%Y-%m-%d %H:%M"));
    for (name, path) in backup_files() {
        t += &format!("[{name}]\r\n");
        for l in split_lines(&read_text(&path).unwrap_or_default()).iter().filter(|l| !l.starts_with('[')) { t += l; t += "\r\n"; }
    }
    t
}
fn parse_backup(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for l in split_lines(text) {
        if let Some(n) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) { out.push((n.into(), String::new())); }
        else if let Some(x) = out.last_mut() { x.1 += &l; x.1 += "\r\n"; }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn backup_sections() {
        let p = super::parse_backup("# 머리말\r\n[settings]\r\na=1\r\nb=2\r\n[ignore]\r\n[force]\r\n앳\r\n");
        assert_eq!(p, [("settings", "a=1\r\nb=2\r\n"), ("ignore", ""), ("force", "앳\r\n")].map(|(a, b)| (a.to_string(), b.to_string())));
    }
}
