//! 설정 창
use crate::app::App;
use crate::core::{Rect, force_target, hangul};
use crate::gfx::{self, Box4};
use crate::popup::TOAST_NAMES;
use crate::store::{self, *};
use crate::sys::{self, per_monitor};
use crate::ui::{self, *};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetActiveWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

const PAGES: [&str; 8] = ["홈", "변환", "단축키", "단어", "화면 표시", "키보드·마우스", "게임", "일반"];
const HOME: usize = 0;
const WORDS: usize = 3;
/// 왼쪽 메뉴의 너비
const SIDE: f32 = 176.0;

/// 설정을 화면에 옮기는 일 / 켜고 끔에 따라 딸린 줄을 흐리게 하는 조건
type Load = Box<dyn Fn(&Settings)>;
type Need = (Rc<Row>, Box<dyn Fn(&Settings) -> bool>);

struct Parts {
    nav: Rc<Panel>, navs: Vec<Rc<Btn>>, pages: Vec<Rc<Page>>, tips: Rc<Tips>,
    master: Rc<Btn>, state_card: Rc<Panel>, guard_card: Rc<Panel>,
    btn_recent: Rc<Btn>, lbl_recent: (Rc<Label>, Rc<Item>), lst_recent: (Rc<EntryList>, Rc<Item>),
    tabs: [Rc<Btn>; 2], lbl_words: Rc<Label>, txt_word: Rc<Field>, lbl_no_words: Rc<Item>, lst_words: (Rc<EntryList>, Rc<Item>),
    txt_game: Rc<Field>, lbl_no_games: Rc<Item>, lst_games: (Rc<EntryList>, Rc<Item>),
}

pub struct MainForm {
    pub h: Cell<HWND>, app: Rc<App>, fonts: RefCell<Rc<Fonts>>, dark: bool, pub page: Cell<usize>,
    p: OnceCell<Parts>, loads: RefCell<Vec<Load>>, needs: RefCell<Vec<Need>>,
    recent_open: Cell<bool>, force_tab: Cell<bool>,
    shown_recent: Cell<(i32, i32)>, shown_words: Cell<i32>, status: RefCell<String>, guard: RefCell<[String; 3]>,
    /// 크기를 끌기 시작할 때의 안쪽 크기와 배율
    before: Cell<(i32, i32, f32)>, reopening: Cell<bool>, last_focus: Cell<HWND>,
}

impl MainForm {
    /// page: 처음 보여줄 메뉴, center: 이 점이 있는 모니터 가운데에 띄움 (없으면 마우스가 있는 모니터), top_left: 있으면 창 왼쪽 위를 여기에
    pub fn open(app: &Rc<App>, page: usize, center: Option<(i32, i32)>, top_left: Option<(i32, i32)>) -> Rc<MainForm> {
        per_monitor(|| {
            let (theme_mode, win) = { let s = app.sh.s.borrow(); (s.theme, (s.win_w, s.win_h)) };
            let at = center.unwrap_or_else(sys::cursor_pos);
            let (wa, k) = (sys::work_area(at.0, at.1), sys::scale_at(at.0, at.1));
            theme::apply(theme_mode);
            let f = Rc::new(MainForm { h: Cell::default(), app: app.clone(), fonts: RefCell::new(Fonts::new(k)), dark: theme::dark(), page: Cell::new(page.min(PAGES.len() - 1)),
                p: OnceCell::new(), loads: RefCell::default(), needs: RefCell::default(), recent_open: Cell::default(), force_tab: Cell::default(),
                shown_recent: Cell::new((-1, -1)), shown_words: Cell::new(-1), status: RefCell::default(), guard: RefCell::default(), before: Cell::default(), reopening: Cell::default(), last_focus: Cell::default() });
            // 화면이 작으면(저해상도 노트북 등) 화면 안에 맞춤. 넘치는 내용은 페이지마다 스크롤
            let px = |v: i32| (v as f32 * k).round() as i32;
            let (w, h) = frame(px(win.0), px(win.1), FORM, k);
            let (min, size) = (f.min_size(wa), (w.min(wa.w), h.min(wa.h)));
            let size = (size.0.max(min.0), size.1.max(min.1));
            let (x, y) = position(wa, size, top_left);
            let me = f.clone();
            let h = sys::window(&store::title(), FORM, WS_EX_CONTROLPARENT, Rect::new(x, y, size.0, size.1), None, Rc::new(move |h, m, w, l| me.msg(h, m, w, l)));
            f.h.set(h);
            theme::title(h);
            add_form(h, None, None);
            f.build();
            f.load();
            f.arrange(true);
            f.select(f.page.get());
            f
        })
    }

    fn ctx(&self) -> Ctx {
        let f = self.fonts.borrow().clone();
        let s = |v: f32| (v * f.k).round_ties_even() as i32;
        // 아주 넓은 창에서는 줄이 너무 길어지지 않게 960 까지만
        let row_w = s(960.0).min(sys::client_rect(self.h.get()).w - s(SIDE) - s(26.0) * 2).max(50);
        Ctx { f, row_w }
    }
    /// 더 줄일 수 없는 창 크기
    fn min_size(&self, wa: Rect) -> (i32, i32) {
        let k = self.fonts.borrow().k;
        let (w, h) = frame((660.0 * k) as i32, (420.0 * k) as i32, FORM, k);
        (w.min(wa.w), h.min(wa.h))
    }
    fn parts(&self) -> &Parts { self.p.get().expect("창을 만드는 중") }

    /// 지금 창 크기와 배율에 맞춰 안의 크기를 다시 정함. 안 보이는 페이지는 열 때 맞춤
    fn arrange(&self, fonts_changed: bool) {
        let Some(p) = self.p.get() else { return };
        let (c, r) = (self.ctx(), sys::client_rect(self.h.get()));
        place(p.nav.h(), Rect::new(0, 0, c.s(SIDE), r.h));
        let (h, mut y) = (c.s(40.0), c.s(12.0));
        for (i, b) in p.navs.iter().enumerate() {
            if i == p.navs.len() - 1 { y = y.max(r.h - h - c.s(12.0)); }   // '일반'은 맨 아래
            place(b.h(), Rect::new(c.s(8.0), y, c.s(SIDE) - c.s(16.0), h));
            redraw(b.h());
            y += h + c.s(2.0);
        }
        if fonts_changed { p.tips.font(&c.f.small); self.nav_faces(); }
        for (i, g) in p.pages.iter().enumerate() {
            g.set_ctx(&c);
            place(g.h(), Rect::new(c.s(SIDE), 0, r.w - c.s(SIDE), r.h));
            if i == self.page.get() { g.layout(); }
        }
    }

    fn msg(self: &Rc<Self>, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let size = || { let r = sys::client_rect(h); (r.w, r.h, self.fonts.borrow().k) };
        match m {
            WM_ERASEBKGND => { let c = Canvas { dc: windows::Win32::Graphics::Gdi::HDC(w.0 as *mut _), r: sys::client_rect(h) }; c.fill(c.r, if self.dark { 0xFF1B1D22 } else { gfx::WHITE }); return Some(LRESULT(1)); }
            WM_SIZE if w.0 != SIZE_MINIMIZED as usize => self.arrange(false),
            WM_GETMINMAXINFO => {
                let r = sys::window_rect(h)?;
                let min = self.min_size(sys::work_area(r.x + r.w / 2, r.y + r.h / 2));
                unsafe { (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: min.0, y: min.1 } };
            }
            WM_ENTERSIZEMOVE => self.before.set(size()),
            WM_EXITSIZEMOVE => {
                // 끌어서 바꾼 크기를 기억함 (모니터를 옮겨서 배율만 바뀐 것은 빼고)
                let (a, b) = (self.before.get(), size());
                if unsafe { !IsZoomed(h).as_bool() && !IsIconic(h).as_bool() } && a.2 == b.2 && a != b {
                    let mut s = self.app.sh.s.borrow_mut();
                    (s.win_w, s.win_h) = ((b.0 as f32 / b.2).round() as i32, (b.1 as f32 / b.2).round() as i32);
                    s.save();
                }
            }
            WM_DPICHANGED => {
                // 배율이 다른 모니터로 옮김: 창은 그대로 두고 안의 크기만 바꿈
                let (k, old) = ((w.0 & 0xFFFF) as f32 / 96.0, self.fonts.borrow().k);
                let r = sys::rect(unsafe { *(l.0 as *const RECT) });
                let page = self.p.get().map(|p| p.pages[self.page.get()].clone());
                let scroll = page.as_ref().map_or(0, |p| p.scroll_pos());
                draw_once(h, || {
                    *self.fonts.borrow_mut() = Fonts::new(k);
                    let _ = unsafe { SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE) };
                    self.arrange(true);
                    if let Some(p) = page { p.scroll_to((scroll as f32 * k / old) as i32); }
                });
            }
            WM_MOUSEWHEEL => { send(self.p.get()?.pages[self.page.get()].h(), m, w.0, l.0); }
            WM_ACTIVATE => { if w.0 & 0xFFFF == 0 { self.last_focus.set(focused()); } else { self.check_theme(); } return None; }
            WM_SETFOCUS => { let f = self.last_focus.get(); focus(if unsafe { IsChild(h, f) }.as_bool() && is_visible(f) { f } else { self.p.get()?.navs[self.page.get()].h() }); }
            WM_SETTINGCHANGE => { if unsafe { GetActiveWindow() } == h { self.check_theme(); } return None; }
            WM_CLOSE => destroy(h),
            WM_DESTROY => { remove_form(h); self.app.form_closed(h); }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // 윈도우의 밝게/어둡게가 바뀌면 그 색으로 다시 만듦. 다른 창을 쓰는 중이면 이 창으로 돌아왔을 때 (창이 앞으로 튀어나오지 않게)
    fn check_theme(&self) {
        let want = theme::want_dark(self.app.sh.s.borrow().theme);
        if want == self.dark || unsafe { IsIconic(self.h.get()) }.as_bool() || self.reopening.replace(true) { return; }
        let (app, page) = (self.app.clone(), self.page.get());
        sys::defer(move || app.reopen_window(page));
    }

    /// 고른 메뉴만 굵게
    fn nav_faces(&self) {
        let f = self.fonts.borrow().clone();
        for (i, b) in self.parts().navs.iter().enumerate() { *b.face.borrow_mut() = if i == self.page.get() { f.bold.clone() } else { f.base.clone() }; redraw(b.h()); }
    }

    /// 설정을 모든 칸에 옮김
    pub fn load(&self) {
        let s = self.app.sh.s.borrow().clone();
        for f in self.loads.borrow().iter() { f(&s); }
        self.show_games();
        self.update_enabled();
    }
    fn update_enabled(&self) { let s = self.app.sh.s.borrow().clone(); for (r, f) in self.needs.borrow().iter() { r.enable(f(&s)); } }
    /// 설정을 바꾸고 저장
    fn change(&self, f: impl FnOnce(&mut Settings)) { { let mut s = self.app.sh.s.borrow_mut(); f(&mut s); s.save(); } self.update_enabled(); }

    fn select(&self, i: usize) {
        self.page.set(i);
        let p = self.parts();
        if p.pages[i].stale.get() { p.pages[i].layout(); }
        for (n, g) in p.pages.iter().enumerate() { show(g.h(), n == i); p.navs[n].select(n == i); }
        self.nav_faces();
        self.refresh();
    }

    fn build(self: &Rc<Self>) {
        let h = self.h.get();
        let (c, tips) = (self.ctx(), Tips::new(h));
        let nav = Panel::new(h, theme::side(), |_| {});
        let navs: Vec<_> = PAGES.iter().enumerate().map(|(i, t)| {
            let b = Btn::new(nav.h(), Look::Nav, t, t, theme::side(), &c.f.base);
            let me = Rc::downgrade(self);
            b.on_click(move || if let Some(f) = me.upgrade() { f.select(i); });
            b
        }).collect();
        let b = |i: usize| { let p = Page::new(h, &c); let b = Builder { f: self, p, c: &c, tips: &tips }; b.text(PAGES[i], |f| &f.title, theme::ink(), 18.0, 8.0); b };
        let pages: Vec<Builder> = (0..PAGES.len()).map(b).collect();

        let (master, state_card, btn_recent, lbl_recent, lst_recent) = self.build_home(&pages[0]);
        self.build_convert(&pages[1]);
        self.build_hotkeys(&pages[2]);
        let (tabs, lbl_words, txt_word, lbl_no_words, lst_words) = self.build_words(&pages[3]);
        self.build_display(&pages[4]);
        self.build_mouse(&pages[5]);
        let (guard_card, txt_game, lbl_no_games, lst_games) = self.build_game(&pages[6]);
        self.build_general(&pages[7]);
        let pages = pages.into_iter().map(|b| b.p).collect();
        let _ = self.p.set(Parts { nav, navs, pages, tips, master, state_card, guard_card, btn_recent, lbl_recent, lst_recent, tabs, lbl_words, txt_word, lbl_no_words, lst_words, txt_game, lbl_no_games, lst_games });
        self.select_words(false);
    }

    // ── 홈 ──
    #[allow(clippy::type_complexity)]
    fn build_home(self: &Rc<Self>, b: &Builder) -> (Rc<Btn>, Rc<Panel>, Rc<Btn>, (Rc<Label>, Rc<Item>), (Rc<EntryList>, Rc<Item>)) {
        let me = Rc::downgrade(self);
        let card = Panel::new(b.p.h(), theme::bg(), move |c| if let Some(f) = me.upgrade() { f.paint_state(c); });
        let master = Btn::new(card.h(), Look::Switch, "", "프로그램 켜기", theme::soft(), &b.c.f.base);
        master.fixed.set(Some((60.0, 34.0)));
        let (m, me) = (master.clone(), Rc::downgrade(self));
        card.on_fit(move |c| { let (w, h) = m.fit(c); place(m.h(), Rect::new(c.row_w - w - c.s(22.0), (c.s(96.0) - h) / 2, w, h)); (c.row_w, c.s(96.0)) });
        let m = Rc::downgrade(&master);
        master.on_click(move || if let (Some(f), Some(m)) = (me.upgrade(), m.upgrade()) { f.app.set_enabled(m.checked()); f.refresh(); });
        b.p.add(card.clone(), 0.0, 0.0);

        b.heading("연습장");
        b.text("영문 상태로 dkssud 를 치고 Space 를 눌러 보세요.", |f| &f.small, theme::sub(), 0.0, 6.0);
        b.p.add(Field::new(b.p.h(), "연습장", None, 4, None), 0.0, 0.0);

        // 최근 변환 기록은 버튼을 눌러야 보임 (창을 열 때마다 다시 숨겨짐)
        b.heading("최근 변환 기록");
        let btn = b.button("기록 보기", "기록 보기", |f| {
            f.recent_open.set(!f.recent_open.get());
            f.shown_recent.set((-1, -1));
            f.parts().btn_recent.set_text(if f.recent_open.get() { "기록 숨기기" } else { "기록 보기" });
            f.refresh();
        });
        btn.measure_as.set(Some("기록 숨기기"));
        b.p.add(btn.clone(), 4.0, 6.0);
        let lbl = b.text("", |f| &f.small, theme::sub(), 0.0, 0.0);
        let lst = b.list("최근 변환 기록", "앞으로 바꾸지 않기", 50, |f, tag| { f.app.add_ignore(tag); f.refresh(); });   // 남기려던 모습 그대로
        (master, card, btn, lbl, lst)
    }

    fn paint_state(&self, c: &Canvas) {
        let x = self.ctx();
        c.round(c.r, x.s(12.0) as f32, theme::soft(), theme::soft(), false);
        { let (g, s) = (c.g(), x.s(56.0) as f32); gfx::state_icon(&g, Box4::new(x.s(22.0) as f32, x.s(20.0) as f32, s, s), self.app.state()); }
        // "동작 중 · 지금 한글 모드" → 큰 글자 / 작은 글자
        let status = self.status.borrow();
        let (head, more) = status.split_once(" · ").unwrap_or((&status, "스위치를 켜면 다시 동작합니다"));
        let (left, top) = (x.s(96.0), x.f.state.height);
        let w = c.r.w - x.s(60.0) - x.s(22.0) - left - x.s(12.0);
        c.text(head, &x.f.state, Rect::new(left, x.s(16.0), w, top), theme::ink(), ONE);
        // 멈춘 이유가 길 수 있어서 두 줄까지
        c.text(more, &x.f.small, Rect::new(left, x.s(18.0) + top, w, x.f.small.height * 2), theme::ink(), WRAP);
    }

    // ── 변환 ──
    fn build_convert(self: &Rc<Self>, b: &Builder) {
        b.switch("자동 한/영 변환", "한/영을 잘못 두고 친 단어를 고칩니다.", Some("dkssud → 안녕, ㅗ디ㅣㅐ → hello"), false, |s| s.auto_convert, |s, v| s.auto_convert = v);
        b.choice("판단 민감도", "얼마나 확실할 때 바꿀지 정합니다.", Some("신중: 확실할 때만 바꿉니다. 보통: 기본입니다. 적극: 애매해도 바꿔서 잘못 바뀌는 일이 늘 수 있습니다."), &["신중", "보통", "적극"], |s| s.level, |s, v| s.level = v);
        b.switch("입력칸을 옮겨도 한/영 유지", "마지막에 쓰던 한/영 상태로 맞춥니다.", None, false, |s| s.keep_mode, |s, v| s.keep_mode = v);
        b.choice("한국어 입력기 지키기", "윈도우가 영어 자판으로 바꿨을 때 할 일입니다.", Some("영어(미국) 자판 등으로 바뀌면 알려 주거나 한국어로 되돌립니다."), &["끄기", "알려 주기", "자동으로 되돌리기"], |s| s.ime_guard, |s, v| s.ime_guard = v);
    }

    // ── 단축키 ──
    fn build_hotkeys(self: &Rc<Self>, b: &Builder) {
        b.keys(3, "자동 변환", "이 키를 치면 방금 친 단어를 검사합니다.", None, |s| &mut s.trigger_keys);
        b.keys(PUNCT_KEY, "문장부호·Tab 에서도 변환", "이 키를 칠 때도 방금 친 단어를 검사합니다.", None, |s| &mut s.punct_keys);
        b.keys(CANCEL_KEY, "이번 단어는 바꾸지 않기", "치는 중에 누르면 친 그대로 둡니다.", None, |s| &mut s.cancel_keys);
        b.keys(CONVERT_KEY, "지금 바로 바꾸기", "치던 단어를 판단 없이 반대로 바꿉니다.", Some("방금 띄어쓴 단어에도 됩니다."), |s| &mut s.convert_keys);
        b.keys(SEL_KEY, "선택한 글 바꾸기", "드래그로 선택한 글을 바꿉니다. 한글과 영문이 섞여 있으면 잘못 친 부분만.", None, |s| &mut s.sel_keys);
        b.keys(UNDO_KEY, "되돌리기", "바뀐 직후 누르면 원래대로 돌아갑니다.", None, |s| &mut s.undo_keys);
        b.row_button("기본값 복원", "이 화면의 단축키와 스위치를 모두 처음 상태로 되돌립니다.", None, "복원", |f| {
            if !message(f.h.get(), "직접 등록한 단축키가 모두 지워지고 처음 상태로 돌아갑니다.\n기본값으로 복원할까요?", "단축키 기본값 복원", MB_YESNO | MB_ICONQUESTION) { return; }
            f.change(|s| s.reset_keys());
            f.load();
        });
    }

    // ── 단어 ──
    #[allow(clippy::type_complexity)]
    fn build_words(self: &Rc<Self>, b: &Builder) -> ([Rc<Btn>; 2], Rc<Label>, Rc<Field>, Rc<Item>, (Rc<EntryList>, Rc<Item>)) {
        let u = Rc::new(Cell::new(8.0f32));
        let round = u.clone();
        let bar = Panel::new(b.p.h(), theme::bg(), move |c| c.round(c.r, round.get(), theme::key(), theme::key(), false));
        let tabs = ["바꾸지 않을 단어", "항상 바꿀 단어"].map(|t| Btn::new(bar.h(), Look::Tab, t, t, theme::key(), &b.c.f.base));
        for (i, t) in tabs.iter().enumerate() { let me = Rc::downgrade(self); t.on_click(move || if let Some(f) = me.upgrade() { f.select_words(i == 1); }); }
        let t = tabs.clone();
        bar.on_fit(move |c| {
            u.set(c.s(8.0) as f32);
            let (pad, a, b) = (c.s(3.0), t[0].fit(c), t[1].fit(c));
            place(t[0].h(), Rect::new(pad, pad, a.0, a.1));
            place(t[1].h(), Rect::new(pad + a.0, pad, b.0, b.1));
            (a.0 + b.0 + pad * 2, b.1 + pad * 2)
        });
        b.p.add(bar, 2.0, 10.0);
        let lbl = b.text("", |f| &f.small, theme::sub(), 0.0, 0.0).0;
        let txt = b.input("단어 입력", |f| f.add_word());
        let none = b.text("아직 없습니다. 위에 단어를 적고 추가를 누르세요.", |f| &f.small, theme::sub(), 6.0, 6.0).1;
        let lst = b.list("단어 목록", "빼기", 6, |f, tag| { f.app.remove_word(tag, f.force_tab.get()); f.refresh(); });
        b.heading("자동으로 배우기");
        b.switch("되돌린 단어를 자동으로 추가", "여러 번 되돌린 단어는 더 이상 바꾸지 않습니다.", Some("되돌린 단어는 이번 실행 동안 바꾸지 않고, 아래 횟수만큼 되돌리면 '바꾸지 않을 단어'에 저장합니다."), false, |s| s.learn_undo, |s, v| s.learn_undo = v);
        b.number("몇 번 되돌리면 추가할지", "1~10회", (1, 10), |s| s.learn_count, |s, v| s.learn_count = v, |s| s.learn_undo);
        (tabs, lbl, txt, none, lst)
    }

    fn select_words(&self, force: bool) {
        self.force_tab.set(force);
        let p = self.parts();
        p.tabs[0].select(!force);
        p.tabs[1].select(force);
        set_text(p.lbl_words.h(), if force { "원래 안 바뀌던 단어를 바뀌게 합니다. 치는 모습 그대로 적으세요. (dot → 앳)" } else { "영어와 한글 모두 됩니다. 남길 단어를 그대로 적으세요." });
        p.txt_word.clear();
        self.shown_words.set(-1);
        self.refresh();
    }

    /// 키로만 저장된 단어를 남기려던 모습으로 짐작: 한글 글자로 딱 맞게 조합되고 영어 단어가 아니면 한글 (elvrl → 딮기, rock → rock)
    fn guess_kept(&self, key: &str) -> String {
        let h = hangul::from_keys(key);
        if h.chars().any(|c| !('가'..='힣').contains(&c)) || self.app.sh.det.borrow().is_english_word(key) { key.into() } else { h }
    }

    fn add_word(&self) {
        let (txt, force) = (&self.parts().txt_word, self.force_tab.get());
        let mut w = txt.text().trim().to_string();
        if force { w = force_target(&w); }   // 적은 것은 치는 모습, 저장은 바뀐 뒤 모습
        if w.is_empty() || IgnoreStore::normalize(&w).is_empty() {
            message(self.h.get(), if force { "치는 모습 그대로(영문 또는 한글) 입력해 주세요." } else { "영문 또는 한글로 입력해 주세요." }, NAME, MB_OK);
            return;
        }
        if force { self.app.add_force(&w) } else { self.app.add_ignore(&w) }
        txt.clear();
        self.refresh();
    }

    // ── 화면 표시 ──
    fn build_display(self: &Rc<Self>, b: &Builder) {
        b.choice("입력 중 미리보기", "Space 를 누르면 어떻게 바뀔지 미리 보여 줍니다.", Some("누르면 바로 바뀌고, × 를 누르면 그 단어는 안 바뀝니다."), &TOAST_NAMES, |s| s.preview, |s, v| s.preview = v);
        b.choice("변환 알림", "바뀔 때 입력 위치 근처에 잠깐 보여 줍니다.", Some("되돌리기 화살표를 누르면 원래 글자로 돌아갑니다."), &TOAST_NAMES, |s| s.notify, |s, v| s.notify = v);
        b.choice("입력 위치에 한/영 표시", "커서 바로 아래에 지금 상태를 보여 줍니다.", Some("기본형은 한 또는 A 글자가 보이고, 간소화는 작은 도형만 보입니다. 한글은 모두 파란색입니다."), &gfx::marks::NAMES,
                 |s| MARK_IDS.iter().position(|i| *i == s.caret_mark).unwrap_or(0) as i32, |s, v| s.caret_mark = MARK_IDS[v as usize]);
    }

    // ── 키보드 · 마우스 ──
    fn build_mouse(self: &Rc<Self>, b: &Builder) {
        b.heading("Caps Lock");
        b.switch("Caps Lock 자동으로 끄기", "켜 둔 채 잊어버려도 꺼 줍니다.", None, false, |s| s.caps_auto, |s, v| s.caps_auto = v);
        let r = b.switch("한글을 치면 끄기", "바로 끄고 그 글자는 한글로 입력합니다.", None, true, |s| s.caps_hangul, |s, v| s.caps_hangul = v);
        b.need(r, |s| s.caps_auto);
        let r = b.switch("시간이 지나면 끄기", "대문자를 치지 않으면 끕니다.", Some("대문자를 칠 때마다 시간을 다시 셉니다."), true, |s| s.caps_timer, |s, v| s.caps_timer = v);
        b.need(r, |s| s.caps_auto);
        b.number("기다릴 시간 (초)", "1~120초", (1, 120), |s| s.caps_sec, |s, v| s.caps_sec = v, |s| s.caps_auto && s.caps_timer);
        b.heading("마우스 커서");
        b.switch("글자를 칠 때 숨기기", "마우스를 움직이면 다시 나타납니다.", Some("커서를 직접 그리는 게임이나 그림 프로그램에서는 숨겨지지 않을 수 있습니다. 일시 정지 중에는 숨기지 않습니다."), false, |s| s.hide_typing, |s, v| s.hide_typing = v);
        b.switch("마우스를 멈추면 숨기기", "정한 시간 동안 움직이지 않으면 숨깁니다.", None, false, |s| s.hide_idle, |s, v| s.hide_idle = v);
        b.number("기다릴 시간 (초)", "1~60초", (1, 60), |s| s.hide_idle_sec, |s, v| s.hide_idle_sec = v, |s| s.hide_idle);
    }

    // ── 게임 ──
    #[allow(clippy::type_complexity)]
    fn build_game(self: &Rc<Self>, b: &Builder) -> (Rc<Panel>, Rc<Field>, Rc<Item>, (Rc<EntryList>, Rc<Item>)) {
        let (me, test_w) = (Rc::downgrade(self), Rc::new(Cell::new(0)));
        let tw = test_w.clone();
        let card = Panel::new(b.p.h(), theme::bg(), move |c| {
            let Some(f) = me.upgrade() else { return };
            let (x, g) = (f.ctx(), f.guard.borrow());
            c.round(c.r, x.s(12.0) as f32, theme::soft(), theme::soft(), false);
            let (left, big, small) = (x.s(22.0), x.f.state.height, x.f.small.height);
            let w = c.r.w - tw.get() - x.s(22.0) - left - x.s(12.0);
            c.text(&g[0], &x.f.state, Rect::new(left, x.s(14.0), w, big), theme::ink(), ONE);
            c.text(&g[1], &x.f.small, Rect::new(left, x.s(18.0) + big, w, small), theme::ink(), ONE);
            c.text(&g[2], &x.f.small, Rect::new(left, x.s(20.0) + big + small, w, small), theme::sub(), ONE);
        });
        let test = Btn::new(card.h(), Look::Normal, "5초 시험", "5초 시험", theme::soft(), &b.c.f.base);
        let app = self.app.clone();
        test.on_click(move || app.guard.borrow_mut().test_until = Some(Instant::now() + Duration::from_secs(5)));
        card.on_fit(move |c| { let (w, h) = test.fit(c); test_w.set(w); place(test.h(), Rect::new(c.row_w - w - c.s(22.0), (c.s(104.0) - h) / 2, w, h)); (c.row_w, c.s(104.0)) });
        b.p.add(card.clone(), 0.0, 8.0);

        let ac = b.toggle("안티치트가 있으면 멈추기");
        b.row("안티치트가 있으면 멈추기", "권장. 키보드 감시를 완전히 끕니다.", Some("Vanguard, EasyAntiCheat, BattlEye, FACEIT, nProtect, BlackCipher, XIGNCODE 등이 실행 중이면 어떤 입력도 보지 않고 보내지도 않습니다."), ac.clone(), 0.0);
        let t = ac.clone();
        b.load(move |s| t.set(s.ac_guard));
        let (me, t) = (Rc::downgrade(self), Rc::downgrade(&ac));
        ac.on_click(move || if let (Some(f), Some(t)) = (me.upgrade(), t.upgrade()) {
            if !t.checked() && !message(f.h.get(), "안티치트가 실행 중일 때도 키보드 후킹과 키 입력 주입이 동작하게 됩니다.\n게임에 따라 매크로로 오인될 수 있습니다. 정말 끌까요?", "안티치트 감지 끄기", MB_YESNO | MB_ICONWARNING) { t.set(true); return; }
            f.change(|s| s.ac_guard = t.checked());
        });
        b.switch("전체 화면 프로그램에서 멈추기", "화면 전체를 덮는 창이 앞에 있으면 멈춥니다.", None, false, |s| s.fullscreen_guard, |s, v| s.fullscreen_guard = v);
        b.switch("윈도우가 아는 게임에서 멈추기", "윈도우 게임 바가 기억한 게임이면 멈춥니다.", None, false, |s| s.win_games, |s, v| s.win_games = v);

        b.heading("직접 지정한 프로그램");
        b.text("이 프로그램이 앞에 있으면 멈춥니다.", |f| &f.small, theme::sub(), 0.0, 0.0);
        let txt = b.input("실행 파일 이름 (예: MapleStory.exe)", |f| { let t = &f.parts().txt_game; if f.add_games(&[t.text()]) { t.clear(); } });
        let none = b.text("아직 없습니다.", |f| &f.small, theme::sub(), 6.0, 6.0).1;
        let lst = b.list("직접 지정한 프로그램", "빼기", 200, |f, tag| { f.change(|s| s.games.retain(|g| g != tag)); f.show_games(); });
        let pick = b.button("실행 중인 프로그램에서 고르기", "실행 중인 프로그램에서 고르기", |f| {
            let have = f.app.sh.s.borrow().games.clone();
            let picked = pick_programs(f.h.get(), &have);
            f.add_games(&picked);
        });
        b.p.add(pick, 12.0, 12.0);
        b.text("이 프로그램은 다른 프로그램(게임 포함)을 열거나 메모리를 읽고 쓰지 않으며, DLL 주입이나 드라이버를 쓰지 않습니다.", |f| &f.small, theme::sub(), 0.0, 0.0);
        (card, txt, none, lst)
    }

    fn show_games(&self) {
        let (p, mut games) = (self.parts(), self.app.sh.s.borrow().games.clone());
        games.sort();
        self.show_list(6, &p.lst_games, &p.lbl_no_games, games.iter().map(|g| Entry { text: format!("{g}.exe"), note: None, tag: g.clone() }).collect());
    }
    /// 목록을 채우고, 비었으면 안내 글을 대신 보여 줌
    fn show_list(&self, page: usize, l: &(Rc<EntryList>, Rc<Item>), none: &Item, list: Vec<Entry>) {
        show_item(&l.1, !list.is_empty());
        show_item(none, list.is_empty());
        l.0.fill(list);
        let p = &self.parts().pages[page];
        if self.page.get() == page { p.layout(); } else { p.stale.set(true); }
    }

    fn add_games(&self, names: &[String]) -> bool {
        let new: Vec<String> = names.iter().map(|s| normalize_exe(s.trim().trim_matches('"').rsplit('\\').next().unwrap_or(""))).filter(|n| !n.is_empty()).collect();
        if new.is_empty() { return false; }
        self.change(|s| for n in new { if !s.games.contains(&n) { s.games.push(n); } });
        self.show_games();
        true
    }

    // ── 일반 ──
    fn build_general(self: &Rc<Self>, b: &Builder) {
        let start = b.toggle("윈도우를 켤 때 실행");
        b.row("윈도우를 켤 때 실행", "트레이에서 조용히 시작합니다.", None, start.clone(), 0.0);
        let (t, t2) = (start.clone(), Rc::downgrade(&start));
        b.load(move |_| t.set(crate::startup::is_on()));
        // 파일 복사가 있어서 창·키보드 처리가 멈추지 않게 뒤에서
        start.on_click(move || if let Some(t) = t2.upgrade() { let on = t.checked(); sys::spawn(move || if let Err(e) = crate::startup::set(on) { store::log(format!("startup: {e}")); }); });
        b.switch("창을 닫아도 계속 실행", "끄면 창을 닫을 때 프로그램도 끝납니다.", None, false, |s| s.close_to_tray, |s, v| s.close_to_tray = v);

        let admin = b.toggle("관리자 권한으로 실행");
        b.row("관리자 권한으로 실행", "관리자 권한 창에서도 동작합니다.", Some("실행할 때마다 윈도우 확인 창이 뜹니다."), admin.clone(), 0.0);
        let t = admin.clone();
        b.load(move |s| t.set(s.run_as_admin));
        let (me, t) = (Rc::downgrade(self), Rc::downgrade(&admin));
        admin.on_click(move || if let (Some(f), Some(t)) = (me.upgrade(), t.upgrade()) {
            f.change(|s| s.run_as_admin = t.checked());
            let h = f.h.get();
            if t.checked() && !sys::is_admin() {
                if message(h, "지금 관리자 권한으로 다시 시작할까요?\n(Windows 확인 창이 뜹니다. '아니요'를 누르면 다음 실행부터 적용됩니다.)", NAME, MB_YESNO | MB_ICONQUESTION) && !f.app.restart_elevated() {
                    message(h, "Windows 확인 창에서 취소되어 지금은 일반 권한으로 계속 실행합니다.", NAME, MB_OK);
                }
            } else if !t.checked() && sys::is_admin() { message(h, "다음에 실행할 때부터 일반 권한으로 실행됩니다.", NAME, MB_OK); }
        });
        let theme = b.choice("화면 색", "설정 창을 밝게 또는 어둡게 보여 줍니다.", None, &["윈도우 설정 따름", "밝게", "어둡게"], |s| s.theme, |s, v| s.theme = v);
        let (me, first) = (Rc::downgrade(self), theme.changed.borrow().clone());
        *theme.changed.borrow_mut() = Some(Rc::new(move |v| { if let Some(f) = &first { f(v); } if let Some(f) = me.upgrade() { f.check_theme(); } }));

        let two = Panel::new(b.p.h(), theme::bg(), |_| {});
        let [save, open] = ["저장", "가져오기"].map(|t| Btn::new(two.h(), Look::Normal, t, &format!("백업과 복원: {t}"), theme::bg(), &b.c.f.base));
        let me = Rc::downgrade(self);
        save.on_click(move || if let Some(f) = me.upgrade() { f.app.export_settings(f.h.get()); });
        let me = Rc::downgrade(self);
        open.on_click(move || if let Some(f) = me.upgrade() { f.app.import_settings(f.h.get()); });
        two.on_fit(move |c| { let (a, b) = (save.fit(c), open.fit(c)); let x = a.0 + c.s(8.0); place(save.h(), Rect::new(0, 0, a.0, a.1)); place(open.h(), Rect::new(x, 0, b.0, b.1)); (x + b.0, a.1) });
        b.row("백업과 복원", "설정, 단어, 단축키를 파일 하나로 저장합니다.", None, two, 0.0);
        b.row_button("문제 진단", "안 될 때 상태를 파일로 저장합니다.", Some("안 되는 창에서 한두 단어를 친 뒤 누르세요. 친 글자는 들어가지 않습니다."), "저장", |f| f.app.save_diagnosis(f.h.get()));
        let update = Rc::new(RefCell::new(Weak::new()));
        let u = update.clone();
        *update.borrow_mut() = Rc::downgrade(&b.row_button("프로그램 버전", &format!("지금 v{VERSION}{BETA}"), Some("깃허브에 새 버전이 있으면 받아서 바꾸고 다시 켭니다."), "업데이트 확인",
            move |f| if let Some(b) = u.borrow().upgrade() { crate::updater::check(&f.app, &b); }));
        b.row_button("사용 설명서", "모든 기능을 자세히 설명합니다.", None, "열기", |f| f.app.show_help());
    }

    // ── 상태 갱신 (트레이 타이머에서 부름 → 모니터별 배율로 바꿔서) ──
    pub fn refresh(&self) { if self.p.get().is_some() { per_monitor(|| self.refresh_parts()) } }

    fn refresh_parts(&self) {
        let (p, app) = (self.parts(), &self.app);
        let status = app.status_text();
        if *self.status.borrow() != status {   // 상태 아이콘은 글이 바뀔 때만 바뀜
            *self.status.borrow_mut() = status;
            p.master.set(app.sh.s.borrow().enabled);
            redraw(p.state_card.h());
        }
        let g = {
            let (s, why) = (app.sh.s.borrow(), app.guard_reason.borrow().clone());
            let title = if why.is_some() { "멈춤" } else if !s.enabled { "일시 정지 중" } else { "감지된 게임 없음" };
            let text = why.unwrap_or_else(|| if !s.enabled { "홈의 스위치를 켜면 다시 동작합니다" } else { "게임이나 안티치트가 실행되면 자동으로 멈춥니다" }.into());
            // 실제 상태를 그대로 보여줌 (후킹 핸들이 있는지 직접 확인)
            let cursor = if app.cursor_running() { "동작 중" } else if s.hide_idle || s.hide_typing { "멈춤" } else { "꺼짐" };
            [title.to_string(), text, format!("키보드·마우스 감시 {} · 커서 숨기기 {cursor}", if app.engine().active() { "켜짐" } else { "꺼짐 (입력을 전혀 보지 않음)" })]
        };
        if *self.guard.borrow() != g { *self.guard.borrow_mut() = g; redraw(p.guard_card.h()); }

        let now = (app.recent_version.get(), app.ignore_version.get());
        if self.page.get() == HOME && self.shown_recent.replace(now) != now {
            let open = self.recent_open.get();
            let list = if open {
                let ignore = app.sh.ignore.borrow().list();
                app.recent.borrow().iter().map(|r| {
                    let key = IgnoreStore::normalize(&r.d.original);
                    Entry { text: format!("{} → {}{}", r.before(), r.after(), if r.undone.get() { "  (되돌림)" } else { "" }), tag: r.d.original.clone(), note: ignore.iter().any(|(k, _)| *k == key).then(|| "이제 바꾸지 않습니다".into()) }
                }).collect()
            } else { vec![] };
            set_text(p.lbl_recent.0.h(), if open { "아직 바꾼 단어가 없습니다." } else { "숨겨져 있습니다. 창을 다시 열면 항상 숨긴 상태로 시작합니다." });
            self.show_list(HOME, &p.lst_recent, &p.lbl_recent.1, list);
        }
        if self.page.get() == WORDS && self.shown_words.replace(now.1) != now.1 {
            let list = if self.force_tab.get() {
                app.sh.force.borrow().list().into_iter().map(|w| {
                    let keys = ForceStore::keys(&w);
                    Entry { text: format!("{} → {w}", if ForceStore::is_hangul_target(&w) { keys } else { hangul::from_keys(&keys) }), note: None, tag: w }   // 치는 모습 → 바뀐 뒤 모습
                }).collect()
            } else {   // 예전처럼 키로만 저장된 단어는 짐작
                app.sh.ignore.borrow().list().into_iter().map(|(key, kept)| Entry { text: if kept == key { self.guess_kept(&key) } else { kept }, note: None, tag: key }).collect()
            };
            self.show_list(WORDS, &p.lst_words, &p.lbl_no_words, list);
        }
    }
}

/// 쓸 수 없는 키면 안내 문구, 괜찮으면 None. which: 0 되돌리기, 1 지금 바로 변환, 2 선택한 글 변환, 3 자동 변환 키, 4 자동 변환 취소 키, 5 문장부호 변환 키
pub fn check_hotkey(k: HotKey, which: usize) -> Option<&'static str> {
    let plain = !k.ctrl && !k.alt;
    let (digit, letter) = ((0x30..=0x39).contains(&k.vk), (0x41..=0x5A).contains(&k.vk));
    if which >= 3 {
        if k.is_modifier_only() || k.is_hangul() { return Some("Shift·Ctrl·Alt 하나만, 또는 한/영 키는 이 기능의 키로 쓸 수 없습니다."); }
        if plain && k.vk == 0x08 { return Some("Backspace 만으로는 쓸 수 없습니다 (글자를 지울 수 없게 됩니다). Ctrl 이나 Alt 와 함께 지정해 주세요."); }
        if plain && !k.shift && (letter || digit) { return Some("글자·숫자 키는 Ctrl 이나 Alt 와 함께 지정해 주세요."); }
        if plain && letter { return Some("글자 키는 Ctrl 이나 Alt 와 함께 지정해 주세요."); }
        if which == 4 && plain && HotKey::is_typing_key(k.vk) { return Some("입력에 쓰는 키는 Ctrl 이나 Alt 와 함께 지정해 주세요 (그 글자를 칠 수 없게 됩니다)."); }
        return None;
    }
    if plain && HotKey::is_typing_key(k.vk) { return Some("글자·숫자·Space·Enter 처럼 입력에 쓰는 키는 Ctrl 이나 Alt 와 함께 지정해 주세요."); }
    if which != 0 && plain && k.vk == 0x08 { return Some("Backspace 만으로는 이 기능의 키로 쓸 수 없습니다 (글자를 지울 수 없게 됩니다). Ctrl 이나 Alt 와 함께 지정해 주세요."); }
    // 여러 기능에 같은 키를 지정해도 됨: 누르면 그때 할 수 있는 것 하나만 (되돌리기 → 지금 바로 변환 → 선택한 글 변환)
    None
}

// ───────────────────────── 페이지 만들기 도구 ─────────────────────────
struct Builder<'a> { f: &'a Rc<MainForm>, p: Rc<Page>, c: &'a Ctx, tips: &'a Rc<Tips> }

impl Builder<'_> {
    fn text(&self, s: &str, face: fn(&Fonts) -> &Rc<Face>, ink: gfx::Color, top: f32, bottom: f32) -> (Rc<Label>, Rc<Item>) {
        let l = Label::new(self.p.h(), s, face, ink);
        let i = self.p.add(l.clone(), top, bottom);
        (l, i)
    }
    fn heading(&self, s: &str) { self.text(s, |f| &f.bold, theme::sub(), 22.0, 2.0); }
    fn load(&self, f: impl Fn(&Settings) + 'static) { self.f.loads.borrow_mut().push(Box::new(f)); }
    fn need(&self, r: Rc<Row>, f: impl Fn(&Settings) -> bool + 'static) { self.f.needs.borrow_mut().push((r, Box::new(f))); }

    fn hint(&self, title: &str, text: Option<&str>) -> Option<Rc<Btn>> {
        let b = Btn::new(self.p.h(), Look::Hint, "?", &format!("{title} 설명"), theme::bg(), &self.c.f.small);
        let Some(t) = text else { destroy(b.h()); return None };
        self.tips.attach(&b, t);
        Some(b)
    }
    fn row(&self, title: &str, desc: &str, hint: Option<&str>, right: Rc<dyn Part>, indent: f32) -> Rc<Row> { self.p.add_row(Row::new(title, desc, self.hint(title, hint), Some(right), None, indent)) }
    fn toggle(&self, name: &str) -> Rc<Btn> { Btn::new(self.p.h(), Look::Switch, "", name, theme::bg(), &self.c.f.base) }

    fn switch(&self, title: &str, desc: &str, hint: Option<&str>, sub: bool, get: fn(&Settings) -> bool, set: fn(&mut Settings, bool)) -> Rc<Row> {
        let t = self.toggle(title);
        let r = self.row(title, desc, hint, t.clone(), if sub { 18.0 } else { 0.0 });
        let (me, w, t2) = (Rc::downgrade(self.f), Rc::downgrade(&t), t.clone());
        self.load(move |s| t2.set(get(s)));
        t.on_click(move || if let (Some(f), Some(t)) = (me.upgrade(), w.upgrade()) { f.change(|s| set(s, t.checked())); });
        r
    }
    fn choice(&self, title: &str, desc: &str, hint: Option<&str>, items: &'static [&'static str], get: fn(&Settings) -> i32, set: fn(&mut Settings, i32)) -> Rc<Picker> {
        let c = Picker::new(self.p.h(), title, items);
        self.row(title, desc, hint, c.clone(), 0.0);
        let (me, c2) = (Rc::downgrade(self.f), c.clone());
        self.load(move |s| c2.set(get(s)));
        *c.changed.borrow_mut() = Some(Rc::new(move |v| if let Some(f) = me.upgrade() { f.change(|s| set(s, v)); }));
        c
    }
    fn number(&self, title: &str, desc: &str, range: (i32, i32), get: fn(&Settings) -> i32, set: fn(&mut Settings, i32), need: fn(&Settings) -> bool) {
        let n = Field::new(self.p.h(), title, None, 1, Some(range));
        let r = self.row(title, desc, None, n.clone(), 18.0);
        self.need(r, need);
        let (me, n2) = (Rc::downgrade(self.f), n.clone());
        self.load(move |s| n2.set(get(s)));
        *n.changed.borrow_mut() = Some(Rc::new(move |v| if let Some(f) = me.upgrade() { f.change(|s| set(s, v)); }));
    }
    fn button(&self, text: &str, name: &str, click: impl Fn(&Rc<MainForm>) + 'static) -> Rc<Btn> {
        let b = Btn::new(self.p.h(), Look::Normal, text, name, theme::bg(), &self.c.f.base);
        let me = Rc::downgrade(self.f);
        b.on_click(move || if let Some(f) = me.upgrade() { click(&f); });
        b
    }
    fn row_button(&self, title: &str, desc: &str, hint: Option<&str>, text: &str, click: impl Fn(&Rc<MainForm>) + 'static) -> Rc<Btn> {
        let b = self.button(text, &format!("{title}: {text}"), click);
        self.row(title, desc, hint, b.clone(), 0.0);
        b
    }
    /// 글자 칸 + 추가 버튼
    fn input(&self, hint: &str, add: fn(&MainForm)) -> Rc<Field> {
        let both = Panel::new(self.p.h(), theme::bg(), |_| {});
        let t = Field::new(both.h(), hint, Some(hint), 1, None);
        let b = Btn::new(both.h(), Look::Primary, "추가", "추가", theme::bg(), &self.c.f.base);
        let (me, me2, w) = (Rc::downgrade(self.f), Rc::downgrade(self.f), Rc::downgrade(&t));
        b.on_click(move || if let (Some(f), Some(t)) = (me.upgrade(), w.upgrade()) { add(&f); t.focus(); });
        *t.enter.borrow_mut() = Some(Rc::new(move || if let Some(f) = me2.upgrade() { add(&f); }));
        let t2 = t.clone();
        both.on_fit(move |c| {
            let bw = b.fit(c).0;
            let w = c.row_w - bw - c.s(8.0);
            let h = t2.fit_to(&c.f.input, w);
            place(t2.h(), Rect::new(0, 0, w, h));
            place(b.h(), Rect::new(w + c.s(8.0), 0, bw, h));
            (c.row_w, h)
        });
        self.p.add(both, 10.0, 6.0);
        t
    }
    fn list(&self, name: &str, button: &'static str, max: usize, press: fn(&Rc<MainForm>, &str)) -> (Rc<EntryList>, Rc<Item>) {
        let me = Rc::downgrade(self.f);
        let l = EntryList::new(self.p.h(), name, button, max, Rc::new(move |t| if let Some(f) = me.upgrade() { press(&f, t); }));
        let i = self.p.add(l.clone(), 0.0, 0.0);
        show_item(&i, false);
        (l, i)
    }
    /// 단축키 한 줄. 자동 변환 키(3)는 늘 켜 둠 (끄려면 변환 메뉴의 자동 변환)
    fn keys(&self, which: usize, title: &str, desc: &str, hint: Option<&str>, get: fn(&mut Settings) -> &mut Vec<HotKey>) {
        let (me, page) = (Rc::downgrade(self.f), Rc::downgrade(&self.p));
        let l = KeyList::new(self.p.h(), Box::new(move |k| check_hotkey(k, which).map(String::from)),
            Box::new(move |v| if let Some(f) = me.upgrade() { f.change(|s| *get(s) = v); }),
            Box::new(move || if let Some(p) = page.upgrade() && is_visible(p.h()) { p.layout(); }));
        let l2 = l.clone();
        self.load(move |s| l2.set(get(&mut s.clone())));
        let t = (which != 3).then(|| {
            let t = self.toggle(title);
            let (t2, w, me) = (t.clone(), Rc::downgrade(&t), Rc::downgrade(self.f));
            self.load(move |s| t2.set(s.key_on(which)));
            t.on_click(move || if let (Some(f), Some(t)) = (me.upgrade(), w.upgrade()) { f.change(|s| s.set_key_on(which, t.checked())); });
            t as Rc<dyn Part>
        });
        let on = t.is_some();
        let r = self.p.add_row(Row::new(title, desc, self.hint(title, hint), t, Some(l), 0.0));
        if on { self.need(r, move |s| s.key_on(which)); }
    }
}

// ───────────────────────── 실행 중인 프로그램 고르기 ─────────────────────────
/// 창은 있지만 고를 이유가 없는 것 (윈도우 자체, 이 프로그램 등)
const SKIP: [&str; 12] = ["explorer", "applicationframehost", "textinputhost", "shellexperiencehost", "searchhost", "startmenuexperiencehost", "systemsettings", "lockapp", "dwm", "taskmgr", "rundll32", "dllhost"];

/// 실행 파일 이름 → 대표 창 제목. 보이는 맨 위 창만 (도구 창·숨겨진 앱 창 제외).
/// 프로그램 이름은 시스템 프로세스 목록(스냅샷)에서만 읽음: 다른 프로그램을 열지 않음 (자동 일시 정지와 같은 원칙)
fn running() -> std::collections::BTreeMap<String, String> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> windows::core::BOOL {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
    let (names, mut out) = (crate::guard::processes(), std::collections::BTreeMap::new());
    for h in all {
        let mut cloaked = 0u32;
        unsafe {
            if !IsWindowVisible(h).as_bool() || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 { continue; }
            use windows::Win32::Graphics::Dwm::*;
            if DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4).is_ok() && cloaked != 0 { continue; }   // 다른 가상 데스크톱·숨은 앱
        }
        let (title, pid) = (text_of(h).trim().to_string(), sys::pid_of(h));
        let Some(n) = names.iter().find(|x| x.0 == pid).map(|x| normalize_exe(&x.1)) else { continue };
        if title.is_empty() || pid == sys::own_pid() || n.is_empty() || SKIP.contains(&n.as_str()) { continue; }
        out.entry(n).or_insert_with(|| if title.chars().count() > 60 { title.chars().take(60).collect::<String>() + "…" } else { title });
    }
    out
}

/// 지금 창이 떠 있는 프로그램 목록에서 켠 것을 돌려줌
fn pick_programs(owner: HWND, have: &[String]) -> Vec<String> {
    per_monitor(|| {
        let o = sys::window_rect(owner).unwrap_or_default();
        let k = sys::scale_at(o.x + o.w / 2, o.y + o.h / 2);
        let f = Fonts::new(k);
        let s = |v: f32| (v * k) as i32;
        let (w, h) = (s(520.0), s(440.0));
        let c = Ctx { f: f.clone(), row_w: w - s(26.0) * 2 };
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let (fw, fh) = frame(w, h, style, k);
        let (done, ok) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        let d = done.clone();
        let form = sys::window("실행 중인 프로그램에서 고르기", style, WS_EX_CONTROLPARENT, Rect::new(o.x + (o.w - fw) / 2, o.y + (o.h - fh) / 2, fw, fh), Some(owner), Rc::new(move |h, m, w, _| match m {
            WM_ERASEBKGND => { let c = Canvas { dc: windows::Win32::Graphics::Gdi::HDC(w.0 as *mut _), r: sys::client_rect(h) }; c.fill(c.r, theme::bg()); Some(LRESULT(1)) }
            WM_CLOSE => { d.set(true); Some(LRESULT(0)) }
            WM_DESTROY => { d.set(true); None }   // 주인 창이 먼저 닫혀도 기다림이 끝나게
            _ => None,
        }));
        theme::title(form);
        let page = Page::new(form, &c);
        let label = |t: &str, top| page.add(Label::new(page.h(), t, |f| &f.small, theme::sub()), top, 8.0);
        label("자동 일시 정지할 프로그램을 켜세요.\n목록에 없으면 그 프로그램(게임)을 먼저 실행해 두고 다시 여세요.", 14.0);
        let list: Vec<(String, Rc<Btn>)> = running().into_iter().filter(|(n, _)| !have.contains(n)).map(|(n, title)| {
            let t = Btn::new(page.h(), Look::Switch, "", &format!("{n}.exe"), theme::bg(), &f.base);
            page.add_row(Row::new(&format!("{n}.exe"), &title, None, Some(t.clone()), None, 0.0));
            (n, t)
        }).collect();
        if list.is_empty() { label("(더할 수 있는 프로그램이 없습니다)", 8.0); }
        let finish = |yes: bool| { let (d, o) = (done.clone(), ok.clone()); Rc::new(move || { o.set(yes); d.set(true); }) as Act };
        let bottom = s(54.0);
        for (i, (look, text, yes)) in [(Look::Primary, "추가", true), (Look::Normal, "취소", false)].into_iter().enumerate() {
            let b = Btn::new(form, look, text, text, theme::bg(), &f.base);
            *b.click.borrow_mut() = Some(finish(yes));
            place(b.h(), Rect::new(w - s(26.0) - s(96.0) * (2 - i as i32) + s(8.0), h - bottom + s(11.0), s(88.0), s(32.0)));
        }
        place(page.h(), Rect::new(0, 0, w, h - bottom));
        show(page.h(), true);
        page.layout();
        add_form(form, Some(finish(true)), Some(finish(false)));
        let _ = unsafe { EnableWindow(owner, false) };
        unsafe { let _ = ShowWindow(form, SW_SHOW); }
        if let Some((_, t)) = list.first() { focus(t.h()); }
        ui::run(&done);
        let picked = if ok.get() { list.iter().filter(|(_, t)| t.checked()).map(|(n, _)| n.clone()).collect() } else { vec![] };
        let _ = unsafe { EnableWindow(owner, true) };
        remove_form(form);
        destroy(form);
        unsafe { let _ = SetForegroundWindow(owner); }
        picked
    })
}
