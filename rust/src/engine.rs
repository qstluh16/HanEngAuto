//! 입력 처리 엔진: 키보드·마우스 후킹, 단어 기억, 변환과 되돌리기
//!
//! 후킹 안에서 다른 창에 물어보거나 키를 보내는 동안 다음 키가 먼저 들어올 수 있음(겹쳐 불림).
//! 그래서 상태는 모두 Cell/RefCell 에 두고, 빌린 채로 바깥 함수(Ime, Input::send, before_caret, emit)를 부르지 않음.
use crate::caret::{self, IN_PASSWORD};
use crate::core::*;
use crate::store::*;
use crate::sys::{self, CAPTURING, COMPOSING, Input, TEST_MODE, ime, key_down};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::*;

/// 설정·단어 목록·판정기 (화면 스레드에서만 씀)
pub struct Shared {
    pub s: RefCell<Settings>,
    pub det: RefCell<Detector>,
    pub ignore: RefCell<IgnoreStore>,
    pub force: RefCell<ForceStore>,
    pub undo: RefCell<UndoCounter>,
}

pub struct ConvRecord {
    pub d: Decision,
    /// 끝에 붙은 숫자/기호
    pub tail: String,
    /// 변환을 일으킨 키가 입력한 글자
    pub trigger: String,
    pub undoable: bool,
    pub undone: Cell<bool>,
    /// "지금 바로 변환" 단축키로 바뀜
    pub manual: bool,
    /// 바뀌기 전에 치던 단어 (되돌린 뒤 이어 칠 때). 조각을 합쳐 바꾼 말은 없음
    word: Option<PrevWord>,
}
impl ConvRecord {
    pub fn before(&self) -> String { format!("{}{}", self.d.original, self.tail) }
    pub fn after(&self) -> String { format!("{}{}", self.d.converted, self.tail) }
}

pub enum Event {
    Converted(Rc<ConvRecord>),
    Typed,
    MouseMoved,
    /// 입력 중 미리보기 (None 이면 숨김)
    Preview(Option<String>),
    /// "선택한 글 변환" 단축키 (true: 한/영 키로 불림 → 선택한 글이 없으면 한/영만 전환)
    Selection(bool),
    /// 한국어 입력기가 아닌 창
    ImeWarning,
    Clicked,
}

#[derive(Clone, Default)]
struct PrevWord {
    keys: Vec<Stroke>, tail: String, mode: i32, segs: Vec<usize>, flow: i32,
    /// 뒤에 붙은 문장부호 수
    punct: i32,
    /// 그 뒤에 아직 띄어쓰기를 안 침
    open: bool,
    after_digit: bool,
}
impl PrevWord {
    /// 화면에 찍힌 글자
    fn shown(&self, hangul_mode: bool) -> String {
        (if hangul_mode { hangul::join(&hangul::compose_segs(&self.keys, Some(&self.segs))) } else { english_text(&self.keys) }) + &self.tail
    }
}

const VK_BACK: i32 = 0x08;
const VK_TAB: i32 = 0x09;
const VK_RETURN: i32 = 0x0D;
const VK_SPACE: i32 = 0x20;
const VK_CAPITAL: i32 = 0x14;
const VK_HANGUL: i32 = 0x15;
/// 짧은 단어가 여러 개 이어질 수 있음 (sk sms tjdnfdp tkfdk → 나 는 서울에 살아)
const MAX_RECHECK: usize = 4;

pub struct Engine {
    pub sh: Rc<Shared>,
    emit: Box<dyn Fn(Event)>,
    /// 이 화면 좌표(실제 픽셀)가 이 프로그램의 알림·미리보기 위인지 — 그 클릭은 입력 상태를 지우지 않음
    own_popup_at: Box<dyn Fn(i32, i32) -> bool>,
    /// -1: 한국어 IME 아님, 0: 영문, 1: 한글
    pub cached_mode: Cell<i32>,
    /// 마지막 되돌리기의 학습 결과 설명
    pub last_learn: RefCell<Option<String>>,
    /// 끊긴 후킹을 다시 건 횟수, 화면 글자로 한/영을 바로잡은 횟수 (진단용)
    pub rehooks: Cell<u32>, pub mode_fixes: Cell<u32>,

    buffer: RefCell<Vec<Stroke>>,
    /// 한글 상태: 화면에서 서로 이어지지 않는 글자 조각의 시작 위치
    segs: RefCell<Vec<usize>>,
    tail: RefCell<String>,
    dirty: Cell<bool>,
    word_mode: Cell<i32>,
    /// 한글 상태: 조합 중인 글자가 없음 (Backspace 로 다 지움) → 다음 자모는 새 글자
    compose_closed: Cell<bool>,
    /// 미리보기의 X 를 눌러, 지금 치는 단어는 안 바꿈
    skip_word: Cell<bool>,
    last: RefCell<Option<Rc<ConvRecord>>>,
    swallow_up: Cell<i32>,
    verify_target: Cell<i32>, verify_at: Cell<Option<Instant>>,
    last_fg: Cell<isize>, last_focus: Cell<isize>,
    /// 사용자가 마지막으로 쓰던 한/영 상태
    last_mode: Cell<i32>,
    click_pending: Cell<bool>, click_at: Cell<Option<Instant>>, hangul_pressed: Cell<bool>,
    caps_was_on: Cell<bool>, caps_active_at: Cell<Instant>,
    /// 지금 눌려 있는 Shift/Ctrl/Alt (다른 키 없이 떼면 "탭")
    tap_vk: Cell<i32>,
    /// 띄어쓰기로 끝났지만 안 바뀐 바로 앞 단어들
    history: RefCell<Vec<PrevWord>>,
    /// history 바로 앞이 방금 한글로 바꾼 단어임 (띄어쓰기로 이어짐)
    korean_before: Cell<bool>,
    /// 문장 흐름: 같은 언어로 이어 친 단어 수 (영어 +, 한국어 -). Enter·클릭·창 전환·한/영 키로 처음부터
    flow: Cell<i32>,
    /// 방금 숫자를 침 / 지금 단어가 숫자 바로 뒤에 붙음 (29th)
    after_digit: Cell<bool>, word_after_digit: Cell<bool>,
    /// 지금 단어가 영문으로 친 '영어+숫자' 뒤에 붙음 (gpt4라고) → 조사나 한국어 낱말일 때만 바꿈
    after_code: Cell<bool>,
    /// 지금 단어의 앞 조각들 (시즌2의 에서 '시즌' + '2')
    glued: RefCell<Vec<PrevWord>>,
    /// ' 앞에 친 말 (don't 의 don). ' 뒤까지 쳐서 줄임말이면 합쳐서 바꿈. 뒤는 그 앞의 단어들
    apos: RefCell<Option<(PrevWord, Vec<PrevWord>)>>,
    /// 방금 띄어쓰기를 쳤음 ("지금 바로 변환" 으로 앞 단어를 바꿀 수 있음)
    just_spaced: Cell<bool>,
    preview: RefCell<Option<String>>,
    /// 이 창에서 한국어 입력기 지키기를 이미 했는지
    ime_guard_done: Cell<bool>,
    /// 지난 확인 이후 키보드/클릭 입력이 있었는지 (없으면 한/영 상태를 다시 묻지 않음)
    input_seen: Cell<bool>,
    idle_ticks: Cell<u32>,
    /// 지난 확인 이후 이 입력칸에서 글자 키를 쳤음
    letter_typed: Cell<bool>,
    /// 한/영 맞추기를 메시지로 못 해서 한/영 키를 보냈음 (비동기)
    keep_injected: Cell<bool>,
    /// 창을 옮긴 뒤 한/영을 계속 지켜보는 시간
    settle_until: Cell<Option<Instant>>,
    hangul_swallowing: Cell<bool>, hangul_last: Cell<Option<Instant>>,
    /// 한/영 키를 누른 때
    mode_key_at: Cell<Option<Instant>>,
    ignore_held: Cell<i32>,

    kb_hook: Cell<Option<HHOOK>>, ms_hook: Cell<Option<HHOOK>>,
    /// 후킹이 마지막으로 불린 때, 마지막으로 기록한 후킹 실패 번호 (같은 실패를 0.15초마다 적지 않게)
    hook_seen: Cell<u32>, hook_error: Cell<i32>,
}

thread_local! { static ENGINE: RefCell<Option<Rc<Engine>>> = const { RefCell::new(None) }; }

fn before(t: Option<Instant>) -> bool { t.is_some_and(|t| Instant::now() < t) }
fn matches(hk: &HotKey, vk: i32, ctrl: bool, alt: bool, shift: bool) -> bool {
    !hk.is_none() && !hk.is_modifier_only() && !hk.is_hangul() && *hk == HotKey::new(vk, ctrl, alt, shift)
}
/// 단축키가 이 "혼자 누른 키"(Shift/Ctrl/Alt, 한/영)에 해당하는지. 한/영 키는 오른쪽 Alt 로도 들어올 수 있음
fn tap_matches(hk: &HotKey, vk: i32) -> bool {
    if hk.is_hangul() { vk == 0xA5 || vk == VK_HANGUL } else { hk.is_modifier_only() && hk.vk == vk }
}

fn tail_char(vk: i32, shift: bool) -> Option<char> {
    match vk {
        0x30..=0x39 if !shift => Some(vk as u8 as char),
        0x60..=0x69 => Some((b'0' + (vk - 0x60) as u8) as char),
        0x36 if shift => Some('^'),
        0xC0 if shift => Some('~'),
        _ => None,
    }
}

impl Engine {
    pub fn new(sh: Rc<Shared>, emit: Box<dyn Fn(Event)>, own_popup_at: Box<dyn Fn(i32, i32) -> bool>) -> Rc<Engine> {
        let e = Rc::new(Engine {
            sh, emit, own_popup_at, cached_mode: Cell::new(-1), last_learn: RefCell::default(), rehooks: Cell::default(), mode_fixes: Cell::default(),
            buffer: RefCell::default(), segs: RefCell::new(vec![0]), tail: RefCell::default(), dirty: Cell::default(), word_mode: Cell::new(-1),
            compose_closed: Cell::default(), skip_word: Cell::default(), last: RefCell::default(), swallow_up: Cell::default(),
            verify_target: Cell::new(-1), verify_at: Cell::default(), last_fg: Cell::default(), last_focus: Cell::default(), last_mode: Cell::new(-1),
            click_pending: Cell::default(), click_at: Cell::default(), hangul_pressed: Cell::default(), caps_was_on: Cell::default(), caps_active_at: Cell::new(Instant::now()),
            tap_vk: Cell::default(), history: RefCell::default(), korean_before: Cell::default(), flow: Cell::default(), after_digit: Cell::default(),
            word_after_digit: Cell::default(), after_code: Cell::default(), glued: RefCell::default(), apos: RefCell::default(), just_spaced: Cell::default(),
            preview: RefCell::default(), ime_guard_done: Cell::default(), input_seen: Cell::default(), idle_ticks: Cell::default(), letter_typed: Cell::default(),
            keep_injected: Cell::default(), settle_until: Cell::default(), hangul_swallowing: Cell::default(), hangul_last: Cell::default(), mode_key_at: Cell::default(),
            ignore_held: Cell::default(), kb_hook: Cell::default(), ms_hook: Cell::default(), hook_seen: Cell::default(), hook_error: Cell::default(),
        });
        ENGINE.set(Some(e.clone()));
        e
    }

    fn emit(&self, e: Event) { (self.emit)(e) }
    pub fn active(&self) -> bool { self.kb_hook.get().is_some() }

    // ── 후킹 걸기 ──
    fn hook(&self) {
        unsafe {
            let m = Some(sys::module());
            let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), m, 0);
            let err = kb.as_ref().err().map_or(0, |e| e.code().0);
            self.kb_hook.set(kb.ok());
            if self.active() { self.ms_hook.set(SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), m, 0).ok()); }
            if self.hook_error.replace(err) != err && err != 0 { log(format!("키보드 후킹 실패: {err:X}")); }
        }
        self.hook_seen.set(sys::tick());
    }

    fn unhook(&self) { for h in [self.kb_hook.take(), self.ms_hook.take()].into_iter().flatten() { let _ = unsafe { UnhookWindowsHookEx(h) }; } }

    /// 후킹 처리가 0.3초 넘게 늦는 일이 쌓이면 Windows 는 알리지 않고 후킹을 끊음 (핸들은 그대로라 겉으로는 동작 중).
    /// 입력은 있었는데 후킹이 1초 넘게 안 불렸으면 다시 걺. 터치 입력이나 관리자 권한 창처럼 원래 후킹에 안 오는 입력일 수도 있지만, 다시 걸어도 해가 없음
    fn rehook_if_dropped(&self) {
        let mut li = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if !unsafe { GetLastInputInfo(&mut li) }.as_bool() || (li.dwTime.wrapping_sub(self.hook_seen.get()) as i32) < 1000 { return; }
        self.unhook();
        self.hook();
        self.rehooks.set(self.rehooks.get() + 1);
        self.reset();   // 끊긴 동안 친 글자를 모르므로 치던 단어는 버림
    }

    /// false 면 후킹을 완전히 해제 (자동 일시 정지/일시 정지)
    pub fn set_active(&self, on: bool) {
        if on == self.active() { return; }
        if on { self.hook(); } else {
            self.unhook();
            self.swallow_up.set(0);
            self.verify_target.set(-1);
            self.cached_mode.set(-1);
            self.last_mode.set(-1);
            self.click_pending.set(false);
            self.hangul_pressed.set(false);
        }
        self.caps_was_on.set(false);   // 다시 켜지면 Caps Lock 시간을 처음부터 셈 (게임 끝나자마자 꺼지지 않게)
        self.reset();
    }

    // ── 단어 상태 ──
    pub fn reset(&self) {
        self.clear_word();
        self.last.take();
        self.history.borrow_mut().clear();
        self.korean_before.set(false);
        self.just_spaced.set(false);
        self.flow.set(0);
        self.set_preview(None);
    }

    /// 지금 치던 단어만 비움
    fn clear_word(&self) {
        self.clear_keys();
        self.tail.borrow_mut().clear();
        self.dirty.set(false);
    }

    fn clear_keys(&self) {
        self.buffer.borrow_mut().clear();
        *self.segs.borrow_mut() = vec![0];
        self.apos.take();
        self.after_code.set(false);
        self.glued.borrow_mut().clear();
        self.compose_closed.set(false);
        self.skip_word.set(false);
        COMPOSING.store(false, SeqCst);
    }

    fn set_preview(&self, p: Option<String>) {
        if *self.preview.borrow() == p { return; }
        *self.preview.borrow_mut() = p.clone();
        self.emit(Event::Preview(p));
    }

    fn count(&self) -> usize { self.buffer.borrow().len() }
    fn has_tail(&self) -> bool { !self.tail.borrow().is_empty() }
    fn is_glued(&self) -> bool { !self.glued.borrow().is_empty() }

    /// 지금 치는 단어
    fn word(&self) -> PrevWord {
        PrevWord { keys: self.buffer.borrow().clone(), tail: self.tail.borrow().clone(), mode: self.word_mode.get(), segs: self.segs.borrow().clone(),
                   flow: self.flow.get(), after_digit: self.word_after_digit.get(), ..Default::default() }
    }

    fn remember(&self, w: PrevWord) {
        let mut h = self.history.borrow_mut();
        h.push(w);
        if h.len() > MAX_RECHECK { h.remove(0); }
    }

    /// 지금 단어까지 친 뒤의 문장 흐름
    fn flow_after_word(&self) -> i32 { Detector::next_flow(self.flow.get(), self.sh.det.borrow().language_of(&self.buffer.borrow(), self.word_mode.get() == 1)) }

    /// 지금 치는 말이 ' 앞부분과 합쳐서 영어 줄임말(don't)이면 그 결과
    fn short_form(&self) -> Option<Decision> {
        let a = self.apos.borrow();
        let (head, _) = a.as_ref()?;
        self.sh.det.borrow().contraction(&head.keys, Some(&head.segs), &self.buffer.borrow(), Some(&self.segs.borrow()))
    }

    /// 숫자 뒤에 글자가 이어짐. 영문으로 친 '영어+숫자'(gpt4) 뒤는 거기서부터 새 단어로 보고,
    /// 그 밖(시즌2의, 별5개, ㅁ4용지)은 앞부분을 조각으로 떼어 두었다가 단어가 끝날 때 같이 판단
    fn split_after_digit(&self) -> bool {
        if self.word_mode.get() < 0 || self.dirty.get() || self.skip_word.get() || self.after_code.get() { return false; }
        if self.word_mode.get() == 0 && !self.is_glued() && !self.sh.det.borrow().korean_head(&self.buffer.borrow()) {
            self.reset();
            self.after_code.set(true);
            return true;
        }
        if self.apos.borrow().is_some() || self.glued.borrow().len() >= 4 { return false; }
        let w = self.word();
        self.glued.borrow_mut().push(w);
        self.buffer.borrow_mut().clear();
        *self.segs.borrow_mut() = vec![0];
        self.compose_closed.set(false);
        self.tail.borrow_mut().clear();
        true
    }

    /// 떼어 둔 조각이 있는데 지금 조각을 다 지웠으면 앞 조각으로 돌아감 (시즌2의 → 시즌2)
    fn unglue(&self) {
        if self.count() > 0 || self.has_tail() { return; }
        let Some(p) = self.glued.borrow_mut().pop() else { return };
        self.resume(p);
    }

    /// 이미 찍힌 단어를 이어서 치는 상태로
    fn resume(&self, p: PrevWord) {
        *self.buffer.borrow_mut() = p.keys;
        *self.segs.borrow_mut() = p.segs;
        *self.tail.borrow_mut() = p.tail;
        self.word_mode.set(p.mode);
        self.word_after_digit.set(p.after_digit);
        self.compose_closed.set(true);
    }

    /// 안 바뀐 단어 뒤의 띄어쓰기를 지웠으면 그 단어로 돌아감. 잊으면 이어 친 뒷부분만 보고 바꿈 (ba 띄고 지우고 ck → ba차)
    fn unspace(&self) -> bool {
        if self.apos.borrow().is_some() || self.after_code.get() { return false; }
        let Some(p) = self.history.borrow_mut().pop_if(|p| p.punct == 0) else { return false };
        self.flow.set(p.flow);
        self.resume(p);
        true
    }

    fn decide_pieces(&self, hangul_mode: bool) -> Decision {
        let pieces: Vec<Piece> = self.glued.borrow().iter().cloned().chain([self.word()]).map(|p| Piece { keys: p.keys, segs: Some(p.segs), tail: p.tail }).collect();
        self.sh.det.borrow().decide_pieces(&pieces, hangul_mode)
    }

    /// 지금 치는 단어를 바로 앞(숫자, 띄어쓴 영문 단어)까지 보고 판단
    fn decide_word(&self, hangul_mode: bool) -> Decision {
        if self.after_code.get() { return if hangul_mode { Decision::none() } else { self.sh.det.borrow().decide_after_code(&self.buffer.borrow()) }; }
        if self.is_glued() { return self.decide_pieces(hangul_mode); }
        let d = {
            let (det, buf, segs, h) = (self.sh.det.borrow(), self.buffer.borrow(), self.segs.borrow(), self.history.borrow());
            let prev = h.last().filter(|p| !hangul_mode && p.mode == 0).map(|p| p.keys.as_slice());
            let d = det.decide_after(prev, self.word_after_digit.get(), &buf, hangul_mode, Some(&segs));
            if self.word_after_digit.get() { d } else { det.in_flow(d, &buf, hangul_mode, self.flow.get()) }
        };
        if d.is_none() && hangul_mode && self.tail.borrow().starts_with(|c: char| c.is_ascii_digit()) { self.decide_pieces(true) } else { d }   // ㅁ4 → a4
    }

    /// 지금 치는 단어를 Space 로 끝내면 어떻게 바뀔지 미리 계산
    fn update_preview(&self) {
        let ko = self.word_mode.get() == 1;
        COMPOSING.store(ko && self.count() > 0 && !self.compose_closed.get(), SeqCst);
        let on = { let s = self.sh.s.borrow(); s.preview != 0 && s.auto_convert };
        if !on || self.dirty.get() || self.skip_word.get() || self.count() == 0 || self.word_mode.get() < 0 { return self.set_preview(None); }
        let d = if ko { self.short_form() } else { None }.unwrap_or_else(|| self.decide_word(ko));
        // 한국어를 치는 중일 수 있으면(힘ㅇ = glad, 뭉 = and) 미리 띄우지 않음. 띄어쓰기로 단어가 끝나면 그때 바뀜. SNS(눈) 는 전부 Shift 로 쳤으니 한국어를 치는 중이 아님
        let maybe = (d.kind == Kind::ToEnglish || self.count() == 1) && !d.forced
            && Detector::maybe_typing_korean(&self.buffer.borrow(), Some(&self.segs.borrow())) && !Detector::all_shift(&self.buffer.borrow());
        let p = (!maybe && !d.is_none()).then(|| d.converted + &*self.tail.borrow());
        self.set_preview(p);
    }

    fn foreground_changed(&self, fg: HWND) {
        self.last_fg.set(fg.0 as isize);
        self.ime_guard_done.set(false);
        self.after_digit.set(false);
        self.sh.det.borrow_mut().terminal = Detector::is_terminal(&sys::class_name(fg));
        self.reset();
    }

    // ── 활성 상태일 때 150ms 마다 ──
    pub fn tick(&self) {
        if self.active() { self.rehook_if_dropped(); }

        // Caps Lock: 켜진 뒤(또는 마지막 대문자 입력 뒤) 정해진 시간이 지나면 자동으로 끔
        let caps = sys::caps_on();
        if caps && !self.caps_was_on.get() { self.caps_active_at.set(Instant::now()); }
        self.caps_was_on.set(caps);
        let (auto, sec, ime_guard) = { let s = self.sh.s.borrow(); (s.caps_auto && s.caps_timer, s.caps_sec as u64, s.ime_guard) };
        if auto && caps && self.caps_active_at.get().elapsed() >= Duration::from_secs(sec) {
            let mut i = Input::default();
            i.key(VK_CAPITAL);
            i.send();
            self.caps_was_on.set(false);
        }

        let fg = unsafe { GetForegroundWindow() };
        let changed = fg.0 as isize != self.last_fg.get();
        if changed { self.foreground_changed(fg); }

        // 최적화: 한/영 상태는 키·클릭·창 전환·변환으로만 바뀜 → 아무 입력도 없으면 다른 프로그램에 묻지 않음 (1초에 한 번만 확인)
        if !changed && !self.input_seen.get() && self.verify_target.get() < 0 && !self.click_pending.get() && !before(self.settle_until.get()) {
            self.idle_ticks.set(self.idle_ticks.get() + 1);
            if self.idle_ticks.get() < 7 { return; }
        }
        self.idle_ticks.set(0);
        self.input_seen.set(false);

        let (mut mode, focus) = ime::mode_and_focus();
        let target = self.verify_target.get();
        if target >= 0 && !before(self.verify_at.get()) {
            // 한/영 키 주입이 안 먹힌 프로그램이면 IME 메시지로 직접 전환
            if mode >= 0 && mode != target && ime::set_mode(target == 1) { mode = target; }
            self.verify_target.set(-1);
        }
        mode = self.keep_mode_across_fields(focus, mode);
        self.cached_mode.set(mode);

        // 한국어 입력기 지키기: 창마다 한 번만 (사용자가 일부러 바꾼 건 다시 건드리지 않음)
        if ime_guard > 0 && !self.ime_guard_done.get() && mode < 0 && !fg.is_invalid() && !ime::is_korean(unsafe { GetWindowThreadProcessId(fg, None) })
            && let Some(kor) = ime::korean_layout() {
            self.ime_guard_done.set(true);
            if ime_guard == 2 { let _ = unsafe { PostMessageW(Some(if focus.is_invalid() { fg } else { focus }), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(kor)) }; }
            else { self.emit(Event::ImeWarning); }
        }
    }

    /// Windows 는 입력칸마다 한/영 상태를 따로 기억해서, 다른 입력칸을 클릭하거나 창을 바꾸면
    /// 한/영이 바뀐 것처럼 보임. 켜져 있으면 사용자가 마지막으로 쓰던 상태로 맞춰 줌
    fn keep_mode_across_fields(&self, focus: HWND, mut mode: i32) -> i32 {
        self.keep_injected.set(false);
        if self.click_pending.get() && self.click_at.get().is_some_and(|t| t.elapsed() < Duration::from_millis(60)) { return mode; }   // 클릭 후 입력칸이 바뀔 시간을 잠깐 기다림

        let moved = focus.0 as isize != self.last_focus.get() || self.click_pending.get();
        if IN_PASSWORD.load(SeqCst) {
            // 비밀번호 칸은 브라우저 등이 영어로 고정하기도 함 → 건드리지 않고, 그 상태를 "마지막으로 쓰던 모드"로 기억하지도 않음
            self.last_focus.set(focus.0 as isize);
            self.click_pending.set(false);
            self.hangul_pressed.set(false);
            self.letter_typed.set(false);
            return mode;
        }
        let toggled = self.hangul_pressed.get() || self.verify_target.get() >= 0;
        if moved { self.settle_until.set(Some(Instant::now() + Duration::from_millis(mode_rule::SETTLE_MS))); }
        if toggled { self.settle_until.set(None); }   // 사용자가 직접 바꿨으면 그 뒤로는 되돌리지 않음
        // 옮긴 순간뿐 아니라 조금 뒤에 창이 스스로 영어로 되돌려도(브라우저·메신저 등) 마지막으로 쓰던 상태로 다시 맞춤
        let keep = self.sh.s.borrow().keep_mode;
        if mode_rule::should_restore(keep, moved, before(self.settle_until.get()), toggled, self.last_mode.get(), mode) {
            // 메시지가 아예 안 통했을 때만 한/영 키를 대신 누름. 메시지는 받았는데 그대로인 칸은 한/영 입력이 꺼진 곳(버튼 등)이라
            // 키를 보내면 안 됨 — 예전엔 여기서 클릭 중인 버튼에 한/영 키를 계속 보내 '추가'·'삭제' 클릭이 씹혔음
            if !ime::set_mode(self.last_mode.get() == 1) {
                let mut i = Input::default();
                i.key(VK_HANGUL);
                i.send();
                self.keep_injected.set(true);
            }
            mode = self.last_mode.get();
        }
        self.last_focus.set(focus.0 as isize);
        self.click_pending.set(false);
        self.hangul_pressed.set(false);
        // 실제로 글자를 쳤거나 한/영을 바꾼 곳에서만 '마지막으로 쓰던 상태'로 기억. 버튼·목록·웹 페이지 빈 곳은 늘 '영'으로 읽혀서
        // 거기 1.5초 넘게 머물면 '영'을 기억했다가 원래 한글이던 입력칸으로 돌아갈 때 영어로 바꿔 버렸음
        if mode_rule::should_learn(mode, self.letter_typed.get(), toggled, self.last_mode.get()) { self.last_mode.set(mode); }
        self.letter_typed.set(false);
        mode
    }

    /// 새 단어의 첫 글자를 누른 순간: 다른 입력칸으로 옮겼으면 한/영을 지금 바로 맞춤.
    /// 저수준 후킹은 키가 프로그램에 전달되기 전에 불리므로, 여기서 맞추면 첫 글자부터 맞는 모드로 입력됨.
    /// true 면 한/영 키를 보내서 맞췄음 → 호출한 쪽이 이 글자를 한/영 키 뒤에 다시 보내야 함
    fn keep_mode_now(&self) -> bool {
        if !self.sh.s.borrow().keep_mode || self.last_mode.get() < 0 { return false; }
        if !self.click_pending.get() && !before(self.settle_until.get()) && sys::focus_window().0 as isize == self.last_focus.get() { return false; }   // 같은 입력칸에서 계속 치는 중
        self.click_at.set(None);   // 이미 입력칸이 정해졌으니 기다리지 않음
        let (mode, focus) = ime::mode_and_focus();
        let mode = self.keep_mode_across_fields(focus, mode);
        self.cached_mode.set(mode);
        self.keep_injected.get()
    }

    /// 한/영 키를 누른 뒤 0.25초 동안 상태를 바로바로 읽음 — 표시가 0.15초 주기 확인을 기다리지 않게. 보이는 값만 바꾸고 한/영 유지 판단은 건드리지 않음
    pub fn refresh_mode_after_key(&self) {
        let Some(t) = self.mode_key_at.get() else { return };
        if t.elapsed() > Duration::from_millis(250) { self.mode_key_at.set(None); return; }
        let m = ime::mode();
        if m >= 0 { self.cached_mode.set(m); }
    }

    /// 선택한 글이 없어서 한/영 키를 원래대로 전환해 줌 → 사용자가 직접 바꾼 것으로 침 (한/영 유지 기능이 되돌리지 않게)
    pub fn user_toggled_mode(&self) { self.hangul_pressed.set(true); self.verify_target.set(-1); }

    // ── 후킹 ──
    /// true 면 이 키 신호를 삼킴
    fn on_key(&self, msg: u32, vk: i32) -> bool {
        self.input_seen.set(true);
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        if vk == VK_HANGUL || vk == 0xA5 { self.mode_key_at.set(Some(Instant::now())); }   // 한/영 키는 오른쪽 Alt 로도 들어옴
        if vk == VK_HANGUL && self.try_or_reset("hangul", || self.on_hangul_key(down)) { return true; }
        if !down {
            if self.swallow_up.get() == vk { self.swallow_up.set(0); return true; }
            if self.tap_vk.get() == vk {   // Shift/Ctrl/Alt 하나만 눌렀다 뗌 → 그 키로 지정된 단축키
                self.tap_vk.set(0);
                return self.try_or_reset("tap", || self.on_modifier_tap(vk));   // 단축키로 썼으면 안에서 직접 뗐음
            }
            return false;
        }
        if self.try_or_reset("key", || self.on_key_down(vk)) { self.swallow_up.set(vk); return true; }
        if self.swallow_up.get() == vk { self.swallow_up.set(0); }
        false
    }

    fn try_or_reset(&self, what: &str, f: impl FnOnce() -> bool) -> bool {
        sys::guard(what, f).unwrap_or_else(|| { self.ignore_held.set(0); self.reset(); false })
    }

    fn any(&self, which: usize, vk: i32, ctrl: bool, alt: bool, shift: bool) -> bool { self.sh.s.borrow().active(which).iter().any(|k| matches(k, vk, ctrl, alt, shift)) }
    fn tap_any(&self, which: usize, vk: i32) -> bool { self.sh.s.borrow().active(which).iter().any(|k| tap_matches(k, vk)) }
    fn can_undo(&self) -> bool { self.count() == 0 && !self.has_tail() && self.last.borrow().as_ref().is_some_and(|l| l.undoable) }

    fn request_selection(&self, toggle_if_empty: bool) {
        self.reset();
        self.emit(Event::Selection(toggle_if_empty));
    }

    /// 같은 키에 여러 기능이 지정돼 있을 수 있음 → 지금 할 수 있는 것 하나만: 되돌리기 → 지금 바로 변환 → 선택한 글 변환.
    /// 할 일이 없으면 false (키를 원래대로 통과시킴: 한/영 키면 그냥 한/영 전환).
    /// prefix: 동작 전에 먼저 보낼 키 (Shift/Ctrl/Alt 를 혼자 눌렀다 뗀 경우 그 키를 떼는 신호)
    fn run_tap_hotkeys(&self, vk: i32, prefix: Option<Input>) -> bool {
        let undo = self.tap_any(UNDO_KEY, vk) && self.can_undo();
        let conv = !undo && self.tap_any(CONVERT_KEY, vk) && self.manual_convert(true);
        let sel = !undo && !conv && self.tap_any(SEL_KEY, vk);
        if !undo && !conv && !sel { return false; }
        if let Some(p) = prefix { p.send(); }
        self.ignore_held.set(vk);   // 지금 떼는 중인 키는 "누르고 있는 키"로 치지 않음 (다시 눌러 놓으면 키가 눌린 채로 남음)
        if undo { self.undo(false); } else if conv { self.manual_convert(false); } else { self.request_selection(vk == VK_HANGUL || vk == 0xA5); }
        self.ignore_held.set(0);
        true
    }

    /// Shift/Ctrl/Alt 하나만 눌렀다 뗀 경우 (예: 오른쪽 Ctrl 을 단축키로 지정). true 면 뗀 키를 삼킴
    fn on_modifier_tap(&self, vk: i32) -> bool {
        if IN_PASSWORD.load(SeqCst) { return false; }
        let alt = vk == 0xA4 || vk == 0xA5;
        // 떼는 신호는 이 함수가 끝나야 프로그램에 전달됨 → 먼저 직접 떼지 않으면 뒤에 보내는 Backspace 가 Ctrl+Backspace 로 들어감
        let mut prefix = Input::default();
        if alt { prefix.key(0xE8); }   // Alt 를 혼자 눌렀다 떼면 프로그램 메뉴가 열려서 뒤에 보내는 키가 메뉴로 감 → 빈 키를 끼움
        prefix.up(vk);
        self.run_tap_hotkeys(vk, Some(prefix))
    }

    /// 한/영 키는 "뗌"이 제대로 오지 않음 (뗄 때도 "누름"으로 오거나 아예 안 옴) → 뗌을 기다리지 않고 시간으로 구분:
    /// 단축키로 쓴 누름 직후 0.35초 안에 오는 한/영 신호(뗌, 반복)는 같은 누름으로 보고 삼킴
    fn on_hangul_key(&self, down: bool) -> bool {
        let same = self.hangul_swallowing.get() && self.hangul_last.get().is_some_and(|t| t.elapsed() < Duration::from_millis(350));
        self.hangul_last.set(Some(Instant::now()));
        if same { return true; }
        self.hangul_swallowing.set(false);
        if !down || IN_PASSWORD.load(SeqCst) || [0x11, 0x10, 0x5B, 0x5C].into_iter().any(key_down) { return false; }
        let used = self.run_tap_hotkeys(VK_HANGUL, None);
        self.hangul_swallowing.set(used);
        used
    }

    /// true 면 이 키 입력을 삼킴
    fn on_key_down(&self, vk: i32) -> bool {
        // Shift/Ctrl/Alt 만 누른 순간에는 아무것도 지우지 않음 (Ctrl+Backspace 같은 조합을 위해)
        if (0xA0..=0xA5).contains(&vk) {   // 다른 것과 같이 누르면(Ctrl+Shift) 혼자 누른 것이 아님
            let alone = !(0xA0..=0xA5).chain([0x5B, 0x5C]).any(|k| k != vk && key_down(k));
            self.tap_vk.set(if alone { vk } else { 0 });
            return false;
        }
        if (0x10..=0x12).contains(&vk) { return false; }
        self.tap_vk.set(0);

        // 창을 바꾸자마자 치면 0.15초 뒤의 확인(tick)이 새 창의 첫 글자까지 지웠음 → 첫 키에서 바로 새 단어로 시작
        let fg = unsafe { GetForegroundWindow() };
        if fg.0 as isize != self.last_fg.get() { self.foreground_changed(fg); }

        let (ctrl, alt, win, shift) = (key_down(0x11), key_down(0x12), key_down(0x5B) || key_down(0x5C), key_down(0x10));

        if vk == VK_HANGUL {
            self.hangul_pressed.set(true);   // 사용자가 직접 한/영 전환 (단축키로 쓴 경우는 on_key 에서 이미 처리)
            self.verify_target.set(-1);      // 변환 직후 0.3초 안에 직접 한/영을 눌렀으면 "변환한 모드로 맞추기" 확인이 그걸 되돌리지 않게
        }

        // 비밀번호 칸: 친 글자를 기억하지도, 바꾸지도, 미리 보여 주지도 않음 (단축키도 원래 키로 통과)
        if IN_PASSWORD.load(SeqCst) { self.reset(); return false; }

        // 사용자가 지정한 단축키
        if !win {
            if self.any(UNDO_KEY, vk, ctrl, alt, shift) && self.can_undo() { self.undo(false); return true; }
            if self.any(CONVERT_KEY, vk, ctrl, alt, shift) && self.manual_convert(false) { return true; }
            if self.any(SEL_KEY, vk, ctrl, alt, shift) { self.request_selection(false); return true; }
            if self.count() > 0 && self.any(CANCEL_KEY, vk, ctrl, alt, shift) {
                // 자동 변환 취소: 지금 치는 단어는 친 그대로 둠. Esc 만 누른 경우는 원래 키도 프로그램에 전달 (창 닫기 등)
                self.skip_word();
                return !(vk == 0x1B && !ctrl && !alt && !shift);
            }
        }
        self.just_spaced.set(false);   // "띄어쓴 직후" 상태는 다른 키를 누르면 끝남

        if (ctrl || alt) && !win && let Some(t) = self.trigger_text(vk, ctrl, alt, shift) { return self.on_trigger(vk, &t); }   // Ctrl+Enter 처럼 조합으로 지정한 변환 키
        if ctrl || alt || win || vk == 0x5B || vk == 0x5C { self.after_digit.set(false); self.reset(); return false; }

        self.emit(Event::Typed);

        if (0x41..=0x5A).contains(&vk) { return self.on_letter(vk, shift); }

        let tc = tail_char(vk, shift);
        self.after_digit.set(tc.is_some_and(|c| c.is_ascii_digit()));

        if vk == VK_BACK {
            self.last.take();
            let was_tail = self.has_tail();
            if was_tail { self.tail.borrow_mut().pop(); }
            else if self.count() > 0 { self.backspace(); self.unglue(); }   // 숫자 뒤에 잘못 친 글자를 다 지우면 앞 조각으로 돌아감
            else if !self.unspace() {   // 띄어쓰기를 지움 → 앞 단어와 이어지지 않음
                self.history.borrow_mut().clear();
                self.korean_before.set(false);
                self.apos.take();
                self.after_code.set(false);
                self.flow.set(0);
            }
            self.update_preview();
            if was_tail { COMPOSING.store(false, SeqCst); self.compose_closed.set(true); }   // 숫자 앞의 글자는 이미 확정됨
            return false;
        }

        if let Some(t) = self.trigger_text(vk, false, false, shift) { return self.on_trigger(vk, &t); }

        if let Some(c) = tc && self.count() > 0 {
            self.tail.borrow_mut().push(c);
            self.last.take();
            self.update_preview();
            COMPOSING.store(false, SeqCst);   // 숫자를 치면 조합이 끝남
            return false;
        }

        if vk == 0xDE && !shift && self.count() > 0 && !self.dirty.get() {
            // 닫는 따옴표('안녕')나 it's 의 ' 앞에서 바로 바뀌는 말이면 문장부호처럼 바꿈
            let punct = { let s = self.sh.s.borrow(); s.auto_convert && !s.active(PUNCT_KEY).is_empty() };
            if punct && self.try_convert(vk, "'") { self.clear_keys(); self.tail.borrow_mut().clear(); return true; }

            // ' 도 단어 경계지만, 뒤까지 치면 줄임말(don't)일 수 있어서 앞부분을 기억해 둠
            if !self.has_tail() && !self.skip_word.get() && self.apos.borrow().is_none() {
                let head = self.word();
                let prev = if self.is_glued() { vec![] } else { self.history.borrow().clone() };   // 숫자 앞 조각이 사이에 있으면 앞 단어까지 같이 지울 수 없음
                let f = self.flow_after_word();
                self.reset();
                self.flow.set(f);
                *self.apos.borrow_mut() = Some((head, prev));
                return false;
            }
        }

        // 그 밖의 숫자, 기호, 방향키, 한/영 키 등은 단어 경계. 숫자·기호는 문장이 이어지므로 흐름은 남김
        let keep = if matches!(vk, 0x30..=0x39 | 0x60..=0x6F | 0xBA..=0xE2) { self.flow.get() } else { 0 };
        self.reset();
        self.flow.set(keep);
        false
    }

    fn on_letter(&self, vk: i32, shift: bool) -> bool {
        if self.has_tail() && !self.split_after_digit() {   // 더 나눌 수 없으면 변환하지 않음. 화면과 기억이 어긋나므로 앞 조각·앞 단어도 잊음
            self.dirty.set(true);
            self.glued.borrow_mut().clear();
            self.history.borrow_mut().clear();
        }
        let mut resend = false;
        if self.count() == 0 {
            if self.history.borrow().last().is_some_and(|p| p.open) { self.history.borrow_mut().clear(); }   // K.you 처럼 띄어쓰지 않고 이어 침
            self.word_after_digit.set(self.after_digit.get());
            resend = self.keep_mode_now();          // 다른 입력칸으로 옮겼으면 첫 글자가 전달되기 전에 한/영을 맞춤
            let m = if resend { self.cached_mode.get() } else { ime::mode() };
            self.word_mode.set(m);
            self.dirty.set(m < 0 || self.glued.borrow().first().is_some_and(|g| g.mode != m));   // 한 단어 안에서 한/영이 바뀌었으면 화면 글자를 모름
            if m >= 0 { self.cached_mode.set(m); }
        }
        let mut caps = sys::caps_on();
        // 한글 상태에서 Caps Lock 이 켜져 있으면 한글 대신 영어 대문자가 찍힘 → 이 글자를 보내기 전에 Caps Lock 을 끄고 다시 보냄
        let caps_off = caps && self.word_mode.get() == 1 && { let s = self.sh.s.borrow(); s.caps_auto && s.caps_hangul };
        if caps_off { caps = false; self.caps_was_on.set(false); }
        if caps && !shift { self.caps_active_at.set(Instant::now()); }   // 대문자를 치는 중이면 Caps Lock 자동 끄기 시간을 늦춤
        if self.word_mode.get() == 1 && self.compose_closed.replace(false) { let n = self.count(); self.segs.borrow_mut().push(n); }   // 확정된 글자 뒤의 새 글자
        self.buffer.borrow_mut().push(Stroke::new(b'a' + (vk - 0x41) as u8, shift, caps));
        self.after_digit.set(false);
        self.letter_typed.set(true);
        if self.count() > 100 { self.dirty.set(true); }
        self.last.take();
        self.update_preview();
        if !resend && !caps_off { return false; }
        // 한/영 키(또는 Caps Lock)를 보냈으므로 이 글자는 그 뒤에 다시 보내야 바뀐 상태로 입력됨
        let mut again = Input::default();
        if caps_off { again.key(VK_CAPITAL); }
        again.key(vk);
        again.send();
        true
    }

    /// 자동 변환 키(Space·Enter·문장부호 등)를 눌렀을 때. true 면 이 키를 삼킴(변환하면서 다시 보냄)
    fn on_trigger(&self, vk: i32, trig: &str) -> bool {
        let auto = self.sh.s.borrow().auto_convert;
        let converted = auto && self.count() > 0 && !self.dirty.get() && self.try_convert(vk, trig);
        if !converted {
            self.last.take();
            let whole = !self.is_glued() && !self.after_code.get();   // 숫자를 낀 말은 조각만 기억하면 엉뚱한 곳을 지우게 됨
            if trig == " " && whole && self.count() > 0 && !self.dirty.get() && !self.skip_word.get() && self.word_mode.get() >= 0 {
                // 안 바뀐 단어는 기억: 다음 단어가 바뀔 때 다시 검사하고, "지금 바로 변환" 으로도 바꿀 수 있음
                self.remember(self.word());
                self.just_spaced.set(true);
            } else if !self.keep_across_punct(trig) { self.history.borrow_mut().clear(); self.korean_before.set(false); }
            if self.count() > 0 && !self.dirty.get() { self.flow.set(self.flow_after_word()); }
        }
        if trig == "\r" || trig == "\t" { self.flow.set(0); }
        self.clear_word();
        self.set_preview(None);
        converted
    }

    /// 안 바뀐 단어 뒤의 . , ? ! 는 두 개까지 단어 끝에 붙은 것으로 기억 (ㅏ. ㅑ → K. I). 그 뒤에 띄어쓰기가 와야 앞 단어로 침.
    /// 세 개부터는 문서 프로그램이 … 한 글자로 바꾸기도 해서 지울 글자 수를 믿을 수 없음
    fn keep_across_punct(&self, trig: &str) -> bool {
        let punct = matches!(trig, "." | "," | "?" | "!");
        if self.count() > 0 {
            if !punct || self.dirty.get() || self.skip_word.get() || self.word_mode.get() < 0 || self.is_glued() || self.after_code.get() { return false; }
            let mut w = self.word();
            w.tail += trig;
            (w.punct, w.open) = (1, true);
            self.remember(w);
            self.korean_before.set(false);
            return true;
        }
        let mut h = self.history.borrow_mut();
        let Some(p) = h.last_mut().filter(|p| p.open) else { return false };
        if trig == " " { p.open = false; return true; }
        if !punct || p.punct >= 2 { return false; }
        p.tail += trig;
        p.punct += 1;
        true
    }

    /// 이 키가 자동 변환 키(또는 문장부호 변환 키)면 그 키가 입력하는 글자.
    /// 글자를 입력하지 않는 키(F2, Ctrl+Enter 등)는 "" → 변환한 뒤 그 키를 그대로 다시 보냄.
    /// Space·Enter·Tab 은 Shift 를 누른 채여도 같은 키로 침 (대문자를 치다가 띄어쓰는 경우)
    fn trigger_text(&self, vk: i32, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
        let s = self.sh.s.borrow();
        s.trigger_keys.iter().chain(s.active(PUNCT_KEY)).find(|hk| {
            let loose = !hk.ctrl && !hk.alt && matches!(hk.vk, VK_SPACE | VK_RETURN | VK_TAB);
            matches(hk, vk, ctrl, alt, if loose { hk.shift } else { shift })
        })?;
        Some(match vk {
            _ if ctrl || alt => String::new(),
            VK_SPACE => " ".into(),
            VK_RETURN => "\r".into(),
            VK_TAB => "\t".into(),
            _ => sys::key_char(vk, shift),
        })
    }

    /// 미리보기의 X: 지금 치는 단어는 Space 를 쳐도 안 바꿈 (앞 단어 다시 검사에도 안 씀)
    pub fn skip_word(&self) {
        if self.count() == 0 { return; }
        self.skip_word.set(true);
        self.set_preview(None);
    }

    /// 미리보기 본문 클릭: Space 를 기다리지 않고 지금 치는 단어를 미리보기대로 바로 바꿈
    pub fn convert_now(&self) -> bool {
        if self.count() == 0 || self.dirty.get() || self.skip_word.get() || !self.try_convert(0, "") { return false; }
        self.clear_word();
        self.just_spaced.set(false);
        true
    }

    /// 변환 알림의 되돌리기: 그 변환이 마지막 변환이고 그 뒤로 아무것도 안 쳤으면 되돌림
    pub fn undo_record(&self, r: &Rc<ConvRecord>) -> bool {
        if !self.last.borrow().as_ref().is_some_and(|l| Rc::ptr_eq(l, r)) || !self.can_undo() { return false; }
        self.undo(true);   // 알림에서 되돌릴 때는 띄어쓰기를 남김 (Backspace 로 되돌릴 때만 지움)
        true
    }

    /// Backspace 를 한글 입력기와 똑같이 따라감:
    ///  - 조합 중인 글자가 있으면 자모 하나만 지워짐 (안 → 아). 그 앞 글자들은 이때 확정됨
    ///  - 조합 중인 글자가 없으면 확정된 글자 하나가 통째로 지워짐
    ///  - 확정된 글자 뒤에 새로 치는 자모는 앞 글자와 합쳐지지 않음 (segs 로 경계를 기억)
    fn backspace(&self) {
        {
            let (mut buf, mut segs) = (self.buffer.borrow_mut(), self.segs.borrow_mut());
            if self.word_mode.get() == 0 { buf.pop(); if buf.is_empty() { self.skip_word.set(false); } return; }   // 다 지우면 새 단어
            let mut start = *segs.last().unwrap();
            let last = hangul::last_syllable_start(&buf[start..]);   // 마지막 글자가 시작되는 위치 (조각 안에서)
            if !self.compose_closed.get() {
                if last > 0 { start += last; segs.push(start); }       // 앞 글자들은 확정됨 → 조각을 나눔
                buf.pop();
                if buf.len() == start { if segs.len() > 1 { segs.pop(); } self.compose_closed.set(true); }   // 조합 중인 글자를 다 지움
            } else {
                buf.truncate(start + last);                            // 확정된 글자 하나 통째로
                if buf.len() == start && segs.len() > 1 { segs.pop(); }
            }
        }
        if self.count() == 0 {   // don'r 을 지우고 don't 로 다시 쳐도 되게 앞부분은 남김
            let (apos, code, glued) = (self.apos.take(), self.after_code.get(), self.glued.take());
            self.clear_keys();
            *self.apos.borrow_mut() = apos;
            self.after_code.set(code);
            *self.glued.borrow_mut() = glued;
            self.dirty.set(false);
        }
    }

    /// 지금 치는 단어가 실제로 찍힌 한/영. 화면 글자를 읽을 수 있으면 그것을 따르고, 못 읽으면 Windows 가 알려 준 값(처음과 지금이 다르면 -1).
    /// Windows 가 영문 상태를 한글이라고 알려 주면 dkssud 를 이미 안녕으로 친 줄 알고 아무것도 안 바꿨음 (다른 노트북에서 확인)
    fn word_mode_now(&self, mode: i32, short: Option<&Decision>) -> i32 {
        if mode < 0 { return -1; }
        let shown = |ko: bool| self.glued.borrow().iter().map(|p| p.shown(ko)).collect::<String>() + &self.word().shown(ko);
        let (eng, han) = match short { Some(d) => (format!("{}{}", d.converted, self.tail.borrow()), format!("{}{}", d.original, self.tail.borrow())), None => (shown(false), shown(true)) };
        let han_len = han.chars().count();
        let want = eng.chars().count().max(han_len) + self.history.borrow().iter().map(|p| p.keys.len() + p.tail.chars().count() + 1).sum::<usize>();
        let text = caret::before_caret(want);
        let seen = mode_rule::from_screen(text.as_deref(), &eng, &han);
        if seen >= 0 && seen != self.word_mode.get() {
            // 앞 단어들도 잘못 읽은 상태로 기억했을 수 있음 → 화면 글자로 하나씩 다시 확인하고, 모르는 단어부터 그 앞은 잊음
            self.mode_fixes.set(self.mode_fixes.get() + 1);
            let mut text = text.unwrap_or_default();
            if mode_rule::take_end(&mut text, &eng, &han) < 0 { for _ in 1..han_len { text.pop(); } }   // 조합 중인 마지막 글자가 빠진 경우
            let mut h = self.history.borrow_mut();
            for i in (0..h.len()).rev() {
                let m = screen_mode(&h[i], &mut text);
                if m < 0 { h.drain(..=i); break; }
                h[i].mode = m;
            }
        }
        if seen >= 0 { seen } else if mode == self.word_mode.get() { mode } else { -1 }
    }

    fn try_convert(&self, trigger_vk: i32, trig: &str) -> bool {
        if self.skip_word.get() { return false; }
        let mode = ime::mode();
        if mode < 0 { return false; }

        let short = self.short_form();
        let as_eng = self.decide_word(false);
        let as_han = short.clone().unwrap_or_else(|| self.decide_word(true));
        if as_eng.is_none() && as_han.is_none() { return false; }   // 어느 쪽이든 바꿀 것이 없으면 화면을 읽지 않음
        if short.is_some() { let h = self.apos.borrow().as_ref().map(|a| a.1.clone()).unwrap_or_default(); *self.history.borrow_mut() = h; }
        let mode = self.word_mode_now(mode, short.as_ref());
        if short.is_some() && mode != 1 { self.history.borrow_mut().clear(); }
        if mode < 0 { return false; }
        let mut d = if mode == 1 { as_han } else { as_eng };
        if d.is_none() { return false; }
        let t = self.tail.borrow().clone();
        let word = (short.is_none() && !self.is_glued() && !self.after_code.get()).then(|| PrevWord { mode, ..self.word() });

        // 앞 단어 다시 검사: 이 단어가 바뀌었으니 바로 앞의 안 바뀐 단어(최대 4개)도 기준을 낮춰서 다시 봄 (rk dkssud → 가 안녕)
        let (mut pre, mut post, mut extra) = (String::new(), String::new(), 0);
        if !d.mixed {   // 'ai가' 처럼 일부만 바꾼 단어는 앞 단어를 다시 보지 않음 (앞 단어 판단 기준이 안 맞음)
            let (h, det) = (self.history.borrow(), self.sh.det.borrow());
            let same = h.iter().rposition(|p| p.mode != mode).map_or(0, |i| i + 1);
            let keys: Vec<Vec<Stroke>> = h[same..].iter().map(|p| p.keys.clone()).collect();
            let flows: Vec<i32> = h[same..].iter().map(|p| p.flow).collect();
            let flips = det.context_count(&keys, d.kind, self.korean_before.get() && same == 0, Some(&flows));
            let mut picked = vec![];
            for p in h.iter().rev().take(flips) {
                if p.punct > 0 && det.ambiguous(&p.keys, mode == 1) { break; }   // 밥 해. Hello: 문장부호 앞의 말이 되는 단어는 그대로
                let Some(pd) = det.flip(&p.keys, mode == 1, Some(&p.segs)) else { break };
                picked.push((p, pd));
            }
            for (p, pd) in picked.iter().rev() {
                extra += pd.shown + p.tail.chars().count() + 1;
                pre += &format!("{}{} ", pd.original, p.tail);
                post += &format!("{}{} ", pd.converted, p.tail);
            }
        }

        let combo = trig.is_empty() && trigger_vk != 0;       // 글자를 입력하지 않는 변환 키 (F2, Ctrl+Enter 등)
        let shifts: Vec<i32> = [0xA0, 0xA1].into_iter().filter(|k| !combo && key_down(*k)).collect();

        let mut seq = Input::default();
        let held = if combo { self.release_modifiers(&mut seq) } else { vec![] };
        for k in &shifts { seq.up(*k); }                         // Shift 를 누른 채면 잠시 뗌 (Shift+Space 한/영 전환 방지)
        seq.key(VK_SPACE);                                       // 조합 중인 글자 확정
        seq.keys(VK_BACK, d.shown + t.chars().count() + 1 + extra);
        seq.text(&format!("{post}{}{t}", d.converted));
        if matches!(trig, " " | "\r" | "\t") { seq.key(trigger_vk); } else { seq.text(trig); }
        if !d.same_mode { seq.key(VK_HANGUL); }                  // 한/영 전환 (한글 상태에서 친 '먀가' → 'ai가' 는 계속 한글이라 안 바꿈)
        if combo { restore_modifiers(&mut seq, &held); seq.key(trigger_vk); }
        for k in &shifts { seq.down(*k); }
        seq.send();

        if extra > 0 { d.converted = post + &d.converted; d.original = pre + &d.original; }

        self.history.borrow_mut().clear();
        let ko = d.kind == Kind::ToHangul;
        self.korean_before.set(ko && trig == " ");
        self.flow.set(Detector::next_flow(self.flow.get(), if ko { -1 } else { 1 }));
        self.set_preview(None);
        self.converted(ConvRecord { d, tail: t, trigger: trig.into(), undoable: trig != "\r" && trig != "\t" && !combo, undone: Cell::new(false), manual: false, word });
        true
    }

    /// 바꾼 뒤 한/영이 그대로 됐는지 0.3초 뒤에 확인
    fn expect_mode(&self, m: i32) {
        self.verify_target.set(m);
        self.verify_at.set(Some(Instant::now() + Duration::from_millis(300)));
        self.cached_mode.set(m);
    }

    fn converted(&self, r: ConvRecord) {
        self.expect_mode((r.d.kind == Kind::ToHangul) as i32);
        let r = Rc::new(r);
        *self.last.borrow_mut() = Some(r.clone());
        self.emit(Event::Converted(r));
    }

    /// 단축키를 누르느라 Ctrl/Alt/Shift 를 누르고 있으면, 키 주입이 Ctrl+Backspace(단어 지우기)처럼
    /// 다르게 동작하므로 잠시 뗐다가 끝나고 다시 누른 상태로 돌려놓음
    pub fn release_modifiers(&self, seq: &mut Input) -> Vec<i32> {
        let held: Vec<i32> = (0xA0..=0xA5).filter(|m| *m != self.ignore_held.get() && key_down(*m)).collect();
        if held.contains(&0xA4) || held.contains(&0xA5) { seq.key(0xE8); }   // Alt 를 뗄 때 메뉴가 열리지 않게 빈 키를 끼움
        for m in &held { seq.up(*m); }
        held
    }

    /// "지금 바로 변환" 단축키: 판단 없이 지금 치던 단어(또는 방금 띄어쓴 단어)를 반대로 바꿈
    /// check: 바꿀 수 있는지만 알려 주고 아무것도 안 함
    fn manual_convert(&self, check: bool) -> bool {
        let mut mode = ime::mode();
        let (w, after) = if self.count() > 0 {
            if self.dirty.get() || self.is_glued() { return false; }
            mode = self.word_mode_now(mode, None);
            (self.word(), "")
        } else if self.just_spaced.get() && let Some(p) = { let h = self.history.borrow(); h.last().cloned() } {
            if mode < 0 { return false; }
            let mut text = caret::before_caret(p.keys.len() + p.tail.chars().count() + 1).unwrap_or_default();
            let seen = screen_mode(&p, &mut text);
            if seen >= 0 { mode = seen; } else if mode != p.mode { return false; }
            (p, " ")
        } else { return false };
        if mode < 0 { return false; }

        let Some(d) = self.sh.det.borrow().flip(&w.keys, mode == 1, Some(&w.segs)) else { return false };
        if check { return true; }

        let mut seq = Input::default();
        let held = self.release_modifiers(&mut seq);
        seq.key(VK_SPACE);                                                   // 조합 중인 글자 확정
        seq.keys(VK_BACK, d.shown + w.tail.chars().count() + after.len() + 1);
        seq.text(&format!("{}{}{after}", d.converted, w.tail));
        seq.key(VK_HANGUL);
        restore_modifiers(&mut seq, &held);
        seq.send();

        self.clear_word();
        self.history.borrow_mut().clear();
        self.korean_before.set(false);
        self.just_spaced.set(false);
        self.flow.set(if d.kind == Kind::ToHangul { -1 } else { 1 });
        self.set_preview(None);
        self.converted(ConvRecord { d, tail: w.tail.clone(), trigger: after.into(), undoable: true, undone: Cell::new(false), manual: true, word: Some(PrevWord { mode, ..w }) });
        true
    }

    /// 되돌린 단어 바로 뒤에 커서가 있으면 그 단어를 이어 치는 중으로 봄: 다시 바꾸지 않고, 이어 친 뒷부분만 따로 바꾸지도 않음 (th 를 되돌리고 en → th두)
    fn resume_undone(&self, r: &ConvRecord, keep_space: bool) {
        if !(r.trigger.is_empty() || r.trigger == " " && !keep_space) { return; }
        if let Some(w) = r.word.clone() { self.resume(w); self.skip_word.set(true); }
    }

    /// keep_space: 변환 뒤 띄어쓰기를 남김 (알림의 되돌리기). Backspace 로 되돌릴 땐 그 Backspace 가 띄어쓰기를 지운 셈이라 false
    fn undo(&self, keep_space: bool) {
        self.korean_before.set(false);
        self.flow.set(0);
        let Some(r) = self.last.take() else { return };

        let mut seq = Input::default();
        let held = self.release_modifiers(&mut seq);
        let len = |s: &str| s.chars().count();
        seq.keys(VK_BACK, len(&r.d.converted) + len(&r.tail) + len(&r.trigger));
        seq.text(&format!("{}{}{}", r.d.original, r.tail, if r.trigger == " " && !keep_space { "" } else { &r.trigger }));
        if !r.d.same_mode { seq.key(VK_HANGUL); }
        restore_modifiers(&mut seq, &held);
        seq.send();

        self.expect_mode((r.d.same_mode || r.d.kind != Kind::ToHangul) as i32);
        self.resume_undone(&r, keep_space);

        let (learn, limit) = { let s = self.sh.s.borrow(); (s.learn_undo, s.learn_count) };
        let text = (learn && !r.d.forced).then(|| {   // 직접 바꾼 것/항상 바꿀 단어는 학습하지 않음
            let mut det = self.sh.det.borrow_mut();
            let n = self.sh.undo.borrow_mut().increment(&r.d.keys);
            if n >= limit {
                self.sh.ignore.borrow_mut().add(&mut det, &r.d.keys);
                self.sh.undo.borrow_mut().remove(&r.d.keys);
                "예외 단어로 저장됨".to_string()
            } else {
                det.session_ignore.add(&r.d.keys);
                format!("이번 실행 동안 안 바꿈 ({n}/{limit})")
            }
        });
        *self.last_learn.borrow_mut() = text;

        r.undone.set(true);
        self.emit(Event::Converted(r));
    }
}

/// 띄어쓴 앞 단어가 실제로 찍힌 한/영 (text 끝에서 그 단어를 잘라 냄)
fn screen_mode(p: &PrevWord, text: &mut String) -> i32 { mode_rule::take_end(text, &(p.shown(false) + " "), &(p.shown(true) + " ")) }

pub fn restore_modifiers(seq: &mut Input, held: &[i32]) { for m in held { seq.down(*m); } }

unsafe extern "system" fn keyboard_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && let Some(e) = ENGINE.with_borrow(|e| e.clone()) {
        e.hook_seen.set(sys::tick());
        let k = unsafe { *(l.0 as *const KBDLLHOOKSTRUCT) };
        let injected = k.flags.contains(LLKHF_INJECTED) && !(*TEST_MODE && k.dwExtraInfo != sys::TAG);
        // 매크로·붙여넣기 도구 등이 넣은 글자는 기억에 없어서 지울 글자 수가 어긋남 → 치던 단어를 잊음 (Shift·Ctrl·Alt 와 F13~F24 는 글자가 아님)
        if injected && k.dwExtraInfo != sys::TAG && w.0 as u32 == WM_KEYDOWN && !matches!(k.vkCode, 0x10..=0x12 | 0x7C..=0x87 | 0xA0..=0xA5) { e.reset(); }
        if e.active() && !injected && !CAPTURING.load(SeqCst) && e.on_key(w.0 as u32, k.vkCode as i32) { return LRESULT(1); }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && let Some(e) = ENGINE.with_borrow(|e| e.clone()) {
        e.hook_seen.set(sys::tick());
        let p = unsafe { (*(l.0 as *const MSLLHOOKSTRUCT)).pt };
        let msg = w.0 as u32;
        if msg != WM_MOUSEMOVE { e.tap_vk.set(0); }   // Ctrl+클릭, Ctrl+휠은 Ctrl 만 누른 것이 아님
        sys::guard("mouse", || {
            if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) && !(e.own_popup_at)(p.x, p.y) {   // 클릭 = 커서 이동. 알림·미리보기 클릭은 입력 위치가 안 바뀜
                e.input_seen.set(true);
                e.after_digit.set(false);   // 숫자를 친 자리를 떠남
                e.reset();
                if !e.click_pending.replace(true) { e.click_at.set(Some(Instant::now())); }
                e.emit(Event::Clicked);
            }
            if matches!(msg, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL) { e.emit(Event::MouseMoved); }
        });
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 자동 변환을 끄면 on_trigger 가 다른 창에 묻지 않음
    fn engine() -> Rc<Engine> {
        let s = Settings { auto_convert: false, ..Default::default() };
        let sh = Shared { s: RefCell::new(s), det: RefCell::new(crate::words::new_detector()), ignore: RefCell::default(), force: RefCell::default(), undo: RefCell::default() };
        Engine::new(Rc::new(sh), Box::new(|_| ()), Box::new(|_, _| false))
    }
    fn put(e: &Engine, s: &str, mode: i32) {
        e.word_mode.set(mode);
        for k in strokes(s) {
            if mode == 1 && e.compose_closed.replace(false) { let n = e.count(); e.segs.borrow_mut().push(n); }
            e.buffer.borrow_mut().push(k);
        }
    }
    fn typed(e: &Engine) -> String { english_text(&e.buffer.borrow()) }

    #[test]
    fn deleting_the_space_resumes_the_word() {
        let e = engine();
        put(&e, "the", 0); e.on_trigger(VK_SPACE, " ");
        put(&e, "ba", 0); e.on_trigger(VK_SPACE, " ");
        assert!(e.unspace());
        put(&e, "ck", 0);
        assert_eq!((typed(&e).as_str(), e.history.borrow().len()), ("back", 1));
        assert!(e.decide_word(false).is_none());

        e.reset();
        put(&e, "dks", 1); e.on_trigger(VK_SPACE, " ");   // 안 + 녕: 확정된 글자라 따로 조합됨
        assert!(e.unspace());
        put(&e, "sud", 1);
        assert_eq!(e.word().shown(true), "안녕");

        e.reset();
        put(&e, "ba", 0); e.on_trigger(VK_SPACE, " "); e.on_trigger(VK_SPACE, " ");   // 두 번 띄었으면 하나 지워도 안 이어짐
        assert!(!e.unspace());
        put(&e, "K", 0); e.on_trigger(0xBE, "."); e.on_trigger(VK_SPACE, " ");
        assert!(!e.unspace());
    }

    #[test]
    fn typing_on_after_undo() {
        let e = engine();
        put(&e, "th", 0);
        let d = e.decide_word(false);
        let r = |trigger: &str, word| ConvRecord { d: d.clone(), tail: String::new(), trigger: trigger.into(), undoable: true, undone: Cell::new(false), manual: false, word };
        let w = e.word();
        e.reset();
        e.resume_undone(&r(" ", Some(w.clone())), false);
        put(&e, "en", 0);
        assert_eq!(typed(&e), "then");
        assert!(!e.try_convert(VK_SPACE, " "));
        for _ in 0..4 { e.backspace(); }
        assert!(!e.skip_word.get());   // 다 지우고 새로 치면 다시 바꿈
        for (x, keep) in [(r(" ", Some(w.clone())), true), (r(".", Some(w)), false), (r(" ", None), false)] {
            e.resume_undone(&x, keep);
            assert_eq!(e.count(), 0);
        }
    }

    /// 아무렇게나 치고 띄고 지워도 기억한 단어가 화면 끝의 글자와 같음 (화면은 한글 입력기를 따로 흉내 냄)
    #[test]
    fn memory_matches_the_screen() {
        let mut seed = 7u32;
        let mut rnd = |n: u32| { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed % n };
        let mut resumed = 0;
        let e = engine();
        for round in 0..4000 {
            let mode = round % 2;
            e.reset();
            let (mut screen, mut comp) = (String::new(), Vec::<Stroke>::new());   // 확정된 글자, 조합 중인 글자
            for _ in 0..40 {
                match rnd(10) {
                    0..=5 => {
                        let key = b"rkskdhlgmt"[rnd(10) as usize] as char;
                        put(&e, &key.to_string(), mode);
                        if mode == 0 { screen.push(key); continue; }
                        comp.extend(strokes(&key.to_string()));
                        let at = hangul::last_syllable_start(&comp);
                        screen += &hangul::join(&hangul::compose(&comp[..at]));
                        comp.drain(..at);
                    }
                    6 => { screen += &hangul::join(&hangul::compose(&comp)); comp.clear(); screen.push(' '); e.on_trigger(VK_SPACE, " "); }
                    _ => {
                        if comp.pop().is_none() { screen.pop(); }
                        if e.count() > 0 { e.backspace(); } else if e.unspace() { resumed += 1; } else { e.history.borrow_mut().clear(); }
                    }
                }
                let now = screen.clone() + &hangul::join(&hangul::compose(&comp));
                let (word, prev) = (e.word().shown(mode == 1), e.history.borrow().iter().map(|p| p.shown(mode == 1) + " ").collect::<String>());
                assert!(now.ends_with(&(prev.clone() + &word)), "화면 {now:?} / 기억 {prev:?} + {word:?}");
            }
        }
        assert!(resumed > 1000);
    }
}
