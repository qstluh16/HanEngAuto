//! 저장 파일(설정·단어 목록·되돌린 횟수)과 단축키 형식. C# 판과 같은 파일을 그대로 읽고 씀
use crate::core::{Detector, hangul};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const NAME: &str = "한영 자동 전환";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 깃허브에 올리지 않은 빌드는 끝에 b (올릴 때 "" 로)
pub const BETA: &str = "";
pub fn title() -> String { format!("{NAME} v{VERSION}{BETA}") }

// ───────────────────────── 파일 ─────────────────────────
pub fn dir() -> PathBuf { PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("HanEngAuto") }
/// 시작 프로그램용 사본과 업데이트 기록이 있는 곳
pub fn home() -> PathBuf { PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("HanEngAuto") }
pub fn ignore_path() -> PathBuf { dir().join("ignore.txt") }
pub fn undo_path() -> PathBuf { dir().join("undo_counts.txt") }
pub fn force_path() -> PathBuf { dir().join("force.txt") }
pub fn settings_path() -> PathBuf { dir().join("settings.ini") }

pub fn read_text(p: &Path) -> std::io::Result<String> {
    let b = fs::read(p)?;
    Ok(match b.as_slice() {
        [0xEF, 0xBB, 0xBF, r @ ..] => String::from_utf8_lossy(r).into_owned(),
        [0xFF, 0xFE, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        r => String::from_utf8_lossy(r).into_owned(),
    })
}

pub fn split_lines(t: &str) -> Vec<String> { t.replace("\r\n", "\n").replace('\r', "\n").lines().map(String::from).collect() }

/// 윈도우 메모장이 한글을 알아보게 BOM 을 붙임 (C# 판과 같음)
pub fn with_bom(text: &str) -> Vec<u8> { [b"\xEF\xBB\xBF", text.as_bytes()].concat() }

/// 다 쓴 새 파일로 바꿔 끼움 (쓰는 도중 컴퓨터가 꺼져도 설정·단어 파일이 비지 않게)
pub fn save_file(p: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = p.as_os_str().to_owned();
    tmp.push(".tmp");
    let _ = fs::create_dir_all(p.parent().unwrap_or(Path::new(".")));
    fs::write(&tmp, with_bom(text))?;
    fs::rename(&tmp, p).or_else(|_| {
        fs::write(p, with_bom(text))?;   // 바꿔 끼우기를 못 하는 드라이브
        let _ = fs::remove_file(&tmp);
        Ok(())
    })
}

pub fn log(msg: impl AsRef<str>) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir().join("log.txt")) {
        let _ = write!(f, "{} {}\r\n", crate::sys::now("%Y-%m-%d %H:%M:%S"), msg.as_ref());
    }
}

// ───────────────────────── 단축키 ─────────────────────────
/// 키 하나 + Ctrl/Alt/Shift 조합. vk 가 왼쪽/오른쪽 Shift·Ctrl·Alt 이면 "그 키만 눌렀다 떼기"
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct HotKey { pub vk: i32, pub ctrl: bool, pub alt: bool, pub shift: bool }

impl HotKey {
    pub const NONE: HotKey = HotKey::new(0, false, false, false);
    pub const fn new(vk: i32, ctrl: bool, alt: bool, shift: bool) -> Self { Self { vk, ctrl, alt, shift } }
    pub const fn plain(vk: i32) -> Self { Self::new(vk, false, false, false) }
    const fn shifted(vk: i32) -> Self { Self::new(vk, false, false, true) }

    pub fn is_none(&self) -> bool { self.vk == 0 }
    /// 한/영 키 (오른쪽 Alt 가 한/영 키인 자판에서는 오른쪽 Alt 로도 들어옴). 혼자 눌렀을 때 동작
    pub fn is_hangul(&self) -> bool { self.vk == 0x15 }
    pub fn is_modifier_only(&self) -> bool { (0xA0..=0xA5).contains(&self.vk) }

    pub fn serialize(&self) -> String {
        if self.is_none() { return String::new(); }
        format!("{:02X}:{}{}{}", self.vk, if self.ctrl { "c" } else { "" }, if self.alt { "a" } else { "" }, if self.shift { "s" } else { "" })
    }

    pub fn parse(s: &str) -> HotKey {
        let (a, m) = s.split_once(':').unwrap_or((s, ""));
        match i32::from_str_radix(a.trim(), 16) {
            Ok(0xA5 | 0x15) => HotKey::plain(0x15),   // 오른쪽 Alt = 한/영 키로 통일
            Ok(vk) if vk > 0 && vk <= 0xFE => HotKey::new(vk, m.contains('c'), m.contains('a'), m.contains('s')),
            _ => HotKey::NONE,
        }
    }

    /// 글자를 치는 데 쓰는 키인지 (Ctrl/Alt 없이 단축키로 쓰면 입력이 안 됨)
    pub fn is_typing_key(vk: i32) -> bool {
        matches!(vk, 0x30..=0x39 | 0x41..=0x5A | 0x20 | 0x0D | 0x09 | 0x60..=0x6F | 0xBA..=0xC0 | 0xDB..=0xDF)
    }
}

impl std::fmt::Display for HotKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_none() { return f.write_str("설정 안 됨"); }
        if self.shift && !self.ctrl && !self.alt && let Some(c) = shifted(self.vk) { return write!(f, "{c}"); }   // Shift + / → ?
        for (on, n) in [(self.ctrl, "Ctrl + "), (self.alt, "Alt + "), (self.shift, "Shift + ")] { if on { f.write_str(n)?; } }
        f.write_str(&key_name(self.vk))
    }
}

/// 한국어 자판에서 Shift 와 함께 누르면 나오는 기호
fn shifted(vk: i32) -> Option<char> {
    let (set, base) = match vk {
        0x30..=0x39 => (")!@#$%^&*(", 0x30),
        0xBA..=0xC0 => (":+<_>?~", 0xBA),
        0xDB..=0xDE => ("{|}\"", 0xDB),
        _ => return None,
    };
    set.chars().nth((vk - base) as usize)
}

pub fn key_name(vk: i32) -> String {
    let fixed = match vk {
        0x08 => "Backspace", 0x09 => "Tab", 0x0D => "Enter", 0x13 => "Pause", 0x14 => "Caps Lock",
        0x15 => "한/영 (오른쪽 Alt)", 0x19 => "한자", 0x1B => "Esc", 0x20 => "Space",
        0x21 => "Page Up", 0x22 => "Page Down", 0x23 => "End", 0x24 => "Home",
        0x25 => "←", 0x26 => "↑", 0x27 => "→", 0x28 => "↓",
        0x2C => "Print Screen", 0x2D => "Insert", 0x2E => "Delete", 0x5D => "메뉴 키",
        0x6A => "Num *", 0x6B => "Num +", 0x6D => "Num -", 0x6E => "Num .", 0x6F => "Num /",
        0x90 => "Num Lock", 0x91 => "Scroll Lock",
        0xA0 => "왼쪽 Shift", 0xA1 => "오른쪽 Shift", 0xA2 => "왼쪽 Ctrl", 0xA3 => "오른쪽 Ctrl", 0xA4 => "왼쪽 Alt", 0xA5 => "오른쪽 Alt",
        _ => "",
    };
    if !fixed.is_empty() { return fixed.into(); }
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => match char::from_u32(crate::sys::vk_to_char(vk)) {
            Some(c) if c as u32 > 32 => c.to_string(),
            _ => format!("키 {vk:02X}"),
        },
    }
}

pub fn join_keys(keys: &[HotKey]) -> String { keys.iter().map(HotKey::serialize).collect::<Vec<_>>().join(",") }

pub fn parse_keys(s: &str) -> Vec<HotKey> {
    let mut list = Vec::new();
    for k in s.split(',').map(|p| HotKey::parse(p.trim())) {
        if !k.is_none() && !list.contains(&k) { list.push(k); }
    }
    list
}

pub fn default_punct_keys() -> Vec<HotKey> {
    use HotKey as K;
    vec![K::plain(0xBE), K::plain(0xBC), K::shifted(0xBF),      // . , ?
         K::shifted(0x31), K::plain(0xBA), K::shifted(0xBA),    // ! ; :
         K::shifted(0x30), K::plain(0xDD), K::shifted(0xDD),    // ) ] }
         K::plain(0x09),                                        // Tab
         K::shifted(0xDE), K::plain(0xBD), K::plain(0xBF),      // " - /
         K::shifted(0x39)]                                      // (
}
const OLD_PUNCT_KEYS: &str = "BE:,BC:,BF:s,31:s,BA:,BA:s,30:s,DD:,DD:s,09:";   // v1.4.3 까지의 기본값

// ───────────────────────── 설정 ─────────────────────────
pub const UNDO_KEY: usize = 0;
pub const CONVERT_KEY: usize = 1;
pub const SEL_KEY: usize = 2;
pub const CANCEL_KEY: usize = 4;
pub const PUNCT_KEY: usize = 5;
/// 입력 위치 표시 모양 번호 (화면에 보이는 순서). 1·2 는 v1.5 까지의 기본·간소화를 잇는 모양이고, 3 은 옛 맥 스타일이라 비워 둠
pub const MARK_IDS: [i32; 7] = [0, 1, 4, 5, 6, 2, 7];

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub enabled: bool, pub auto_convert: bool, pub ac_guard: bool, pub fullscreen_guard: bool,
    /// Caps Lock 이 켜진 뒤 n초 동안 대문자 입력이 없으면 끄기
    pub caps_auto: bool, pub caps_sec: i32, pub caps_timer: bool, pub caps_hangul: bool,
    pub win_games: bool,
    /// 변환 알림 0: 끄기, 1~3: 모양
    pub notify: i32,
    pub undo_keys: Vec<HotKey>, pub convert_keys: Vec<HotKey>, pub sel_keys: Vec<HotKey>,
    pub trigger_keys: Vec<HotKey>, pub cancel_keys: Vec<HotKey>, pub punct_keys: Vec<HotKey>,
    /// 스위치로 끈 단축키 (비트 번호 = UNDO_KEY 등). 꺼도 등록한 키는 남음
    pub keys_off: i32,
    /// 판단 민감도 0: 신중, 1: 보통, 2: 적극
    pub level: i32,
    pub preview: i32,
    /// 한국어 입력기 지키기 0: 끄기, 1: 알려 주기, 2: 자동으로 되돌리기
    pub ime_guard: i32,
    pub caret_mark: i32,
    pub learn_undo: bool, pub learn_count: i32,
    pub hide_idle: bool, pub hide_idle_sec: i32, pub hide_typing: bool,
    pub keep_mode: bool, pub run_as_admin: bool,
    /// 설정 창 색 0: 윈도우 설정 따름, 1: 밝게, 2: 어둡게
    pub theme: i32,
    /// 설정 창 안쪽 크기 (배율 100% 기준)
    pub win_w: i32, pub win_h: i32,
    pub close_to_tray: bool,
    pub games: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true, auto_convert: true, ac_guard: true, fullscreen_guard: true,
            caps_auto: false, caps_sec: 5, caps_timer: true, caps_hangul: true, win_games: true, notify: 0,
            undo_keys: vec![HotKey::plain(8)], convert_keys: vec![], sel_keys: vec![],
            trigger_keys: vec![HotKey::plain(0x20), HotKey::plain(0x0D)], cancel_keys: vec![HotKey::plain(0x1B)], punct_keys: default_punct_keys(),
            keys_off: 0, level: 1, preview: 1, ime_guard: 1, caret_mark: 0, learn_undo: false, learn_count: 3,
            hide_idle: false, hide_idle_sec: 3, hide_typing: false, keep_mode: false, run_as_admin: false,
            theme: 0, win_w: 820, win_h: 620, close_to_tray: true, games: vec![],
        }
    }
}

/// 이름=값 한 줄씩. 읽기와 쓰기가 같은 표를 쓰므로 빠뜨릴 수 없음
enum Slot<'a> { Bool(&'a mut bool), Int(&'a mut i32, i32, i32), Keys(&'a mut Vec<HotKey>) }

impl Settings {
    fn slots(&mut self) -> Vec<(&'static str, Slot<'_>)> {
        use Slot::*;
        vec![
            ("enabled", Bool(&mut self.enabled)), ("autoconvert", Bool(&mut self.auto_convert)), ("capsauto", Bool(&mut self.caps_auto)),
            ("capssec", Int(&mut self.caps_sec, 1, 120)), ("capstimer", Bool(&mut self.caps_timer)), ("capshangul", Bool(&mut self.caps_hangul)),
            ("wingames", Bool(&mut self.win_games)), ("acguard", Bool(&mut self.ac_guard)), ("fullscreenguard", Bool(&mut self.fullscreen_guard)),
            ("notify", Int(&mut self.notify, 0, 3)),
            ("undokeys", Keys(&mut self.undo_keys)), ("convertkeys", Keys(&mut self.convert_keys)), ("selkeys", Keys(&mut self.sel_keys)),
            ("triggerkeys", Keys(&mut self.trigger_keys)), ("cancelkeys", Keys(&mut self.cancel_keys)), ("punctkeys", Keys(&mut self.punct_keys)),
            ("keysoff", Int(&mut self.keys_off, i32::MIN, i32::MAX)), ("level", Int(&mut self.level, 0, 2)), ("preview", Int(&mut self.preview, 0, 3)),
            ("imeguard", Int(&mut self.ime_guard, 0, 2)), ("caretmark", Int(&mut self.caret_mark, i32::MIN, i32::MAX)),
            ("learn", Bool(&mut self.learn_undo)), ("learncount", Int(&mut self.learn_count, 1, 10)),
            ("hideidle", Bool(&mut self.hide_idle)), ("hideidlesec", Int(&mut self.hide_idle_sec, 1, 60)), ("hidetyping", Bool(&mut self.hide_typing)),
            ("keepmode", Bool(&mut self.keep_mode)), ("runasadmin", Bool(&mut self.run_as_admin)), ("theme", Int(&mut self.theme, 0, 2)),
            ("closetotray", Bool(&mut self.close_to_tray)), ("winw", Int(&mut self.win_w, 660, 10000)), ("winh", Int(&mut self.win_h, 420, 10000)),
        ]
    }

    /// 지금 값 위에 파일 내용을 덮어씀 (파일에 없는 항목은 그대로)
    pub fn read(&mut self, text: &str) {
        let lines = split_lines(text);
        let has = |p: &str| lines.iter().any(|l| l.starts_with(p));
        let (saw_undo, saw_punct, punct2) = (has("undohotkey=") || has("undokeys="), has("punctkeys="), has("punct2="));
        for line in &lines {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let n: i32 = v.parse().unwrap_or(0);
            match k {
                "punct" => if v != "1" && !saw_punct { self.punct_keys.clear(); },   // v1.1 이하: 문장부호 변환 끔 → 목록 비움
                "undokey" => if !saw_undo {                                          // v1.4 이하 설정 → 새 단축키 형식으로 옮김
                    self.undo_keys = match n { 2 => vec![HotKey::new(8, true, false, false)], 0 => vec![], _ => vec![HotKey::plain(8)] };
                },
                "undohotkey" => self.undo_keys = parse_keys(v),
                "converthotkey" => self.convert_keys = parse_keys(v),
                "selhotkey" => self.sel_keys = parse_keys(v),
                // 기본값 그대로 쓰던 사람은 새 기본값으로 (한 번만: 그 뒤로는 punct2 줄이 있음)
                "punctkeys" if v == OLD_PUNCT_KEYS && !punct2 => self.punct_keys = default_punct_keys(),
                "caretmark" => self.caret_mark = if n == 3 { 1 } else if MARK_IDS.contains(&n) { n } else { 0 },
                "games" => {
                    self.games.clear();
                    for g in v.split(';').map(normalize_exe) { if !g.is_empty() && !self.games.contains(&g) { self.games.push(g); } }
                }
                _ => if let Some((_, slot)) = self.slots().into_iter().find(|(name, _)| *name == k) {
                    match slot {
                        Slot::Bool(b) => *b = v == "1",
                        Slot::Int(i, lo, hi) => *i = n.clamp(lo, hi),
                        Slot::Keys(list) => *list = parse_keys(v),
                    }
                },
            }
        }
    }

    pub fn write(&self) -> String {
        let mut s = String::new();
        for (k, slot) in self.clone().slots() {
            let v = match slot { Slot::Bool(b) => (*b as i32).to_string(), Slot::Int(i, ..) => i.to_string(), Slot::Keys(l) => join_keys(l) };
            s += &format!("{k}={v}\r\n");
            if k == "punctkeys" { s += "punct2=1\r\n"; }
        }
        s + &format!("games={}\r\n", self.games.join(";"))
    }

    pub fn load(&mut self) {
        if !settings_path().exists() { return; }
        match read_text(&settings_path()) { Ok(t) => self.read(&t), Err(e) => log(format!("settings: {e}")) }
    }

    pub fn save(&self) { if let Err(e) = save_file(&settings_path(), &self.write()) { log(format!("settings save: {e}")); } }

    pub fn key_on(&self, which: usize) -> bool { (self.keys_off >> which & 1) == 0 }
    pub fn set_key_on(&mut self, which: usize, on: bool) { if on { self.keys_off &= !(1 << which) } else { self.keys_off |= 1 << which } }

    /// 지금 동작하는 키 (스위치를 껐으면 없음)
    pub fn active(&self, which: usize) -> &[HotKey] {
        if !self.key_on(which) { return &[]; }
        match which { UNDO_KEY => &self.undo_keys, CONVERT_KEY => &self.convert_keys, SEL_KEY => &self.sel_keys, CANCEL_KEY => &self.cancel_keys, _ => &self.punct_keys }
    }

    /// 단축키를 모두 처음 상태로
    pub fn reset_keys(&mut self) {
        let d = Settings::default();
        *self = Settings { undo_keys: d.undo_keys, convert_keys: d.convert_keys, sel_keys: d.sel_keys, trigger_keys: d.trigger_keys,
                           cancel_keys: d.cancel_keys, punct_keys: d.punct_keys, keys_off: d.keys_off, ..self.clone() };
    }
}

/// 프로그램 이름: 소문자, .exe 제외
pub fn normalize_exe(name: &str) -> String {
    let n = name.trim().to_lowercase();
    n.strip_suffix(".exe").map(String::from).unwrap_or(n)
}

fn stamp_of(p: &Path) -> Option<SystemTime> { fs::metadata(p).and_then(|m| m.modified()).ok() }
/// # 로 시작하지 않는 줄들
fn words_in(text: &str) -> Vec<String> {
    split_lines(text).iter().map(|l| l.trim().to_string()).filter(|w| !w.is_empty() && !w.starts_with('#')).collect()
}

// ───────────────────────── 예외 단어 ─────────────────────────
/// 키 → 사용자가 적은 모습 (목록에 '딮기 ⥇ elvrl' 처럼 보이려고)
#[derive(Default)]
pub struct IgnoreStore { written: BTreeMap<String, String>, stamp: Option<SystemTime> }

impl IgnoreStore {
    /// 한글로 적었으면 자판 키로 바꿔서 저장 (안녕 → dkssud)
    pub fn normalize(w: &str) -> String { hangul::to_keys(w.trim()).to_lowercase() }

    pub fn reload_if_changed(&mut self, d: &mut Detector) -> bool {
        let p = ignore_path();
        if !p.exists() { self.save(); return true; }
        let t = stamp_of(&p);
        if t == self.stamp { return false; }
        match read_text(&p) {
            Ok(text) => {
                self.stamp = t;
                self.written = words_in(&text).into_iter().map(|w| (Self::normalize(&w), w)).collect();
                d.ignore.clear();
                for k in self.written.keys() { d.ignore.add(k); }
                true
            }
            Err(e) => { log(format!("ignore: {e}")); false }
        }
    }

    /// (키, 적은 모습), 키 순서
    pub fn list(&self) -> Vec<(String, String)> { self.written.iter().map(|(k, w)| (k.clone(), w.clone())).collect() }

    pub fn add(&mut self, d: &mut Detector, w: &str) {
        let k = Self::normalize(w);
        if k.is_empty() { return; }
        d.ignore.add(&k);
        self.written.insert(k, w.trim().into());
        self.save();
    }

    pub fn remove(&mut self, d: &mut Detector, k: &str) { d.ignore.remove(k); self.written.remove(k); self.save(); }

    fn save(&mut self) {
        let mut s = String::from("# 자동 변환하지 않을 단어 (한 줄에 하나). 한글로 적어도 됩니다. 예: rock, 안녕\r\n");
        for w in self.written.values() { s += w; s += "\r\n"; }   // 적은 모습 그대로 (읽을 때 키로 바꾸므로 동작은 같음)
        if let Err(e) = save_file(&ignore_path(), &s) { log(format!("ignore save: {e}")); }
        self.stamp = stamp_of(&ignore_path());
    }
}

// ───────────────────────── 항상 바꿀 단어 ─────────────────────────
/// 바뀐 뒤의 모습으로 저장. "해" → 영문 상태에서 go 를 치면 해로, "dot" → 한글 상태에서 앳을 치면 dot 으로
#[derive(Default)]
pub struct ForceStore { items: Vec<String>, stamp: Option<SystemTime> }

impl ForceStore {
    pub fn is_hangul_target(w: &str) -> bool { w.chars().any(hangul::is_hangul_char) }
    pub fn keys(w: &str) -> String { hangul::to_keys(w).to_lowercase() }

    pub fn reload_if_changed(&mut self, d: &mut Detector) -> bool {
        let p = force_path();
        let t = stamp_of(&p);
        if t.is_none() || t == self.stamp { return false; }
        match read_text(&p) {
            Ok(text) => {
                self.stamp = t;
                self.items.clear();
                for w in words_in(&text) { if !Self::keys(&w).is_empty() && !self.items.contains(&w) { self.items.push(w); } }
                self.apply(d);
                true
            }
            Err(e) => { log(format!("force: {e}")); false }
        }
    }

    fn apply(&self, d: &mut Detector) {
        d.force_hangul.clear();
        d.force_english.clear();
        for w in &self.items { if Self::is_hangul_target(w) { d.force_hangul.add(&Self::keys(w)); } else { d.force_english.add(&Self::keys(w)); } }
    }

    pub fn list(&self) -> Vec<String> { let mut l = self.items.clone(); l.sort(); l }

    pub fn add(&mut self, d: &mut Detector, w: &str) {
        let mut w = w.trim().to_string();
        if !Self::is_hangul_target(&w) { w = w.to_lowercase(); }
        if Self::keys(&w).is_empty() || self.items.contains(&w) { return; }
        self.items.push(w);
        self.save(d);
    }

    pub fn remove(&mut self, d: &mut Detector, w: &str) { self.items.retain(|i| i != w); self.save(d); }
    pub fn contains_keys(&self, keys: &str) -> bool { self.items.iter().any(|w| Self::keys(w) == keys) }
    pub fn remove_keys(&mut self, d: &mut Detector, keys: &str) {
        let n = self.items.len();
        self.items.retain(|w| Self::keys(w) != keys);
        if self.items.len() != n { self.save(d); }
    }

    fn save(&mut self, d: &mut Detector) {
        let mut s = String::from("# 항상 바꿀 단어 (바뀐 뒤의 모습으로 한 줄에 하나). 예: 해  → 영문 상태 go 를 해로 / dot → 한글 상태 앳을 dot 으로\r\n");
        for w in self.list() { s += &w; s += "\r\n"; }
        if let Err(e) = save_file(&force_path(), &s) { log(format!("force save: {e}")); }
        self.stamp = stamp_of(&force_path());
        self.apply(d);
    }
}

/// 단어별 되돌린 횟수 (자동 예외 추가용)
#[derive(Default)]
pub struct UndoCounter { counts: HashMap<String, i32> }

impl UndoCounter {
    pub fn load(&mut self) {
        self.counts.clear();
        for l in read_text(&undo_path()).map(|t| split_lines(&t)).unwrap_or_default() {
            if let [k, n] = l.split('\t').collect::<Vec<_>>()[..] && let Ok(n) = n.trim().parse() { self.counts.insert(k.to_lowercase(), n); }
        }
    }
    pub fn increment(&mut self, key: &str) -> i32 {
        let n = self.counts.entry(key.to_lowercase()).or_insert(0);
        *n += 1;
        let n = *n;
        self.save();
        n
    }
    pub fn remove(&mut self, key: &str) { if self.counts.remove(&key.to_lowercase()).is_some() { self.save(); } }
    fn save(&self) {
        let s: String = self.counts.iter().map(|(k, n)| format!("{k}\t{n}\r\n")).collect();
        let _ = save_file(&undo_path(), &s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let mut a = Settings { enabled: false, caps_sec: 77, notify: 2, games: vec!["lol".into(), "maple".into()], caret_mark: 7, keys_off: 5, ..Default::default() };
        a.sel_keys = vec![HotKey::new(0x15, false, false, false), HotKey::new(0x70, true, true, true)];
        let mut b = Settings::default();
        b.read(&a.write());
        assert_eq!(a, b);
        assert!(a.write().contains("selkeys=15:,70:cas\r\n"));
    }

    #[test]
    fn old_settings() {
        let read = |t: &str| { let mut s = Settings::default(); s.read(t); s };
        assert!(read("punct=0").punct_keys.is_empty());
        assert_eq!(read("punct=0\npunctkeys=BE:").punct_keys, [HotKey::plain(0xBE)]);
        assert_eq!(read(&format!("punctkeys={OLD_PUNCT_KEYS}")).punct_keys, default_punct_keys());
        assert_eq!(read(&format!("punctkeys={OLD_PUNCT_KEYS}\npunct2=1")).punct_keys.len(), 10);
        assert_eq!(read("undokey=2").undo_keys, [HotKey::new(8, true, false, false)]);
        assert!(read("undokey=0").undo_keys.is_empty());
        assert_eq!(read("undokey=0\nundokeys=08:").undo_keys, [HotKey::plain(8)]);
        assert_eq!((read("caretmark=3").caret_mark, read("caretmark=9").caret_mark, read("caretmark=6").caret_mark), (1, 0, 6));
        assert_eq!((read("capssec=999").caps_sec, read("winw=1").win_w, read("level=x").level), (120, 660, 0));
        assert_eq!(read("games=LoL.exe; lol ;;A").games, ["lol", "a"]);
    }

    #[test]
    fn hotkeys() {
        assert_eq!(HotKey::parse("A5:"), HotKey::plain(0x15));
        assert_eq!(parse_keys("08:,08:,zz,FF:,41:c"), [HotKey::plain(8), HotKey::new(0x41, true, false, false)]);
        assert_eq!(HotKey::shifted(0xBF).to_string(), "?");
        assert_eq!(HotKey::new(0x74, true, false, true).to_string(), "Ctrl + Shift + F5");
        assert_eq!(HotKey::plain(0xBE).to_string(), ".");
    }
}
