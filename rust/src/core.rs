//! 핵심 로직 (화면·후킹과 무관, 테스트 가능). 원본 src/Core.cs 와 판단이 똑같아야 함
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

// ── 네모 ──
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self { Self { x, y, w, h } }
    pub const fn ltrb(l: i32, t: i32, r: i32, b: i32) -> Self { Self { x: l, y: t, w: r - l, h: b - t } }
    pub const fn right(&self) -> i32 { self.x + self.w }
    pub const fn bottom(&self) -> i32 { self.y + self.h }
    pub fn contains(&self, x: i32, y: i32) -> bool { x >= self.x && x < self.right() && y >= self.y && y < self.bottom() }
    pub fn intersects(&self, o: &Rect) -> bool { o.x < self.right() && self.x < o.right() && o.y < self.bottom() && self.y < o.bottom() }
    pub fn inflate(&self, dx: i32, dy: i32) -> Rect { Rect::new(self.x - dx, self.y - dy, self.w + dx * 2, self.h + dy * 2) }
}

/// 입력 위치 표시의 계산
pub mod caret_math {
    use super::Rect;

    /// 캐럿 주변 픽셀(w*h, 위아래 above 만큼 여유)에서 캐럿 세로선을 찾음 → (시작, 폭). x 근처(-1 ~ +2)에서 시작하고 폭 1~4, 캐럿 높이만큼만 이어진 한 가지 색.
    /// 글자 획(l, ㅣ)은 캐럿보다 짧고, 입력칸 테두리는 위아래로 더 길어서 걸러짐.
    pub fn find_line(px: &[i32], w: usize, h: usize, above: usize, x: usize) -> Option<(usize, usize)> {
        let len = h - above * 2;
        let (y0, y1) = (above + len * 15 / 100, above + len * 85 / 100);
        let mid = (y0 + y1) / 2;
        let (mut best, mut found) = (usize::MAX, None);
        for s in x - 1..=x + 2 {
            let c = px[mid * w + s];
            let mut e = s;
            while e < w - 1 && e - s < 5 && (y0..y1).all(|y| diff(px[y * w + e], c) <= 40) { e += 1; }
            if e == s || e - s > 4 { continue; }
            let left = (y0..y1).filter(|y| far(px[y * w + s - 1], c)).count();
            let right = (y0..y1).filter(|y| far(px[y * w + e], c)).count();
            if left * 10 < (y1 - y0) * 6 || right * 10 < (y1 - y0) * 6 { continue; }   // 양옆과 색이 달라야 선
            if !far(px[s], c) || !far(px[(h - 1) * w + s], c) { continue; }                // 캐럿보다 길면 테두리
            let d = s.abs_diff(x);
            if d < best { best = d; found = Some((s, e - s)); }
        }
        found
    }

    fn far(a: i32, b: i32) -> bool { diff(a, b) > 90 }
    fn diff(a: i32, b: i32) -> i32 { [16, 8, 0].iter().map(|s| ((a >> s & 255) - (b >> s & 255)).abs()).sum() }

    /// 글자 영역 높이가 배율(k)을 곱하지 않은 값인지: 한 줄 높이 line(배율 100%)과 line*k 중 어느 쪽에 가까운가
    pub fn unscaled(height: f64, line: f64, k: f64) -> bool { height < line * k.sqrt() }

    /// 창 안 캐럿 좌표(그 창이 아는 배율 기준) → 실제 화면 픽셀. k: Windows 가 창을 늘려(줄여) 그리는 비율
    pub fn stretch(c: Rect, origin: (i32, i32), k: f64) -> Rect {
        let lo = |o: i32, v: i32| o + (v as f64 * k).floor() as i32;
        let hi = |o: i32, v: i32| o + (v as f64 * k).ceil() as i32;
        let (l, t) = (lo(origin.0, c.x), lo(origin.1, c.y));
        Rect::ltrb(l, t, (l + 1).max(hi(origin.0, c.right())), (t + 1).max(hi(origin.1, c.bottom())))
    }

    /// 글자 범위의 네모에서 캐럿 x: 글자가 있으면 그 오른쪽 끝, 없으면(빈 칸·줄 맨 앞) 네모 자체가 캐럿이라 왼쪽 끝.
    /// 빈 네모의 폭은 배율에 따라 다름 (크롬 계열 주소창 실측: 125% 2px, 175% 3px) → 폭만으로 구분하면 오른쪽으로 치우침.
    pub fn range_x(left: f64, right: f64, empty: bool) -> i32 { (if empty || right - left <= 1.5 { left } else { right }) as i32 }

    /// 시간 기반 지수 감속: 프레임 간격이 달라도 같은 빠르기로 목표에 다가감
    pub fn ease(from: f32, to: f32, dt: f64, tau: f64) -> f32 { from + (to - from) * (1.0 - (-dt / tau).exp()) as f32 }

    /// 크롬 계열은 한글처럼 폭이 소수점인 글자 뒤에서 MSAA·UIA 캐럿 x 가 1px 씩 엇갈림. 둘 다 소수점을 버린 값이라 왼쪽으로만 틀림 → 같은 자리(2px 안, 같은 줄)면 큰 쪽
    pub fn refine(a: Rect, b: Option<Rect>) -> Rect {
        match b {
            Some(u) if (u.x - a.x).abs() <= 2 && u.bottom() > a.y && u.y < a.bottom() => Rect { x: u.x.max(a.x), ..a },
            _ => a,
        }
    }
}

/// 물리 키 한 번의 입력 (영문 알파벳 키 기준)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    /// b'a'..=b'z'
    pub key: u8,
    pub shift: bool,
    pub caps: bool,
    /// 판단용: 쌍자음 뒤 Shift 를 덜 뗀 ㅒ/ㅖ 를 ㅐ/ㅔ 로 읽어 봄 (화면 글자는 바꾸지 않음)
    shift_slip: bool,
}

impl Stroke {
    pub fn new(key: u8, shift: bool, caps: bool) -> Self { Self { key, shift, caps, shift_slip: false } }

    /// 대문자는 Shift 로 친 것으로 봄. 영문 글자만 들어와야 함
    pub fn from_char(c: char) -> Self { Self::new(c.to_ascii_lowercase() as u8, c.is_ascii_uppercase(), false) }

    /// 바로 앞 글자가 Shift 로 친 쌍자음(Q W E R T)이고, 이 글자가 Shift 를 덜 뗀 ㅐ/ㅔ(O, P)인지
    pub fn is_shift_slip(prev: Stroke, key: u8, shift: bool) -> bool {
        shift && (key == b'o' || key == b'p') && prev.shift && !prev.caps && b"qwert".contains(&prev.key)
    }

    pub fn english_char(&self) -> char { (if self.shift ^ self.caps { self.key.to_ascii_uppercase() } else { self.key }) as char }
}

pub fn strokes(s: &str) -> Vec<Stroke> { s.chars().map(Stroke::from_char).collect() }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Syllable {
    pub ch: char,
    /// 초성+중성을 갖춘 완성형 글자인지
    pub complete: bool,
}

/// '항상 바꿀 단어'에 적는 것은 '치는 모습', 저장은 '바뀐 뒤 모습': dot → 앳, 해 → go. 바꿀 수 없으면 ""
pub fn force_target(typed: &str) -> String {
    let t = typed.trim();
    if t.is_empty() { return String::new(); }
    if t.chars().any(hangul::is_hangul_char) { return hangul::to_keys(t); }
    let keys = t.to_lowercase();
    if !keys.bytes().all(|c| c.is_ascii_lowercase()) { return String::new(); }
    let h = hangul::from_keys(&keys);
    if hangul::to_keys(&h) == keys { h } else { String::new() }
}

/// 두벌식 자판 오토마타 (MS 한글 IME 동작에 맞춤)
pub mod hangul {
    use super::{Stroke, Syllable};
    use std::sync::LazyLock;

    const KEYS: &[u8] = b"qwertyuiopasdfghjklzxcvbnm";
    const JAMO: [char; 26] = ['ㅂ', 'ㅈ', 'ㄷ', 'ㄱ', 'ㅅ', 'ㅛ', 'ㅕ', 'ㅑ', 'ㅐ', 'ㅔ', 'ㅁ', 'ㄴ', 'ㅇ', 'ㄹ', 'ㅎ', 'ㅗ', 'ㅓ', 'ㅏ', 'ㅣ', 'ㅋ', 'ㅌ', 'ㅊ', 'ㅍ', 'ㅠ', 'ㅜ', 'ㅡ'];
    const SHIFT_KEYS: &[u8] = b"qwertop";
    const SHIFT_JAMO: [char; 7] = ['ㅃ', 'ㅉ', 'ㄸ', 'ㄲ', 'ㅆ', 'ㅒ', 'ㅖ'];

    const CHO: [char; 19] = ['ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];
    const JUNG: [char; 21] = ['ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ', 'ㅟ', 'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ'];
    const JONG: [char; 28] = [' ', 'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ', 'ㅁ', 'ㅂ', 'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];

    const VOWEL_COMB: [(char, char, char); 7] =
        [('ㅗ', 'ㅏ', 'ㅘ'), ('ㅗ', 'ㅐ', 'ㅙ'), ('ㅗ', 'ㅣ', 'ㅚ'), ('ㅜ', 'ㅓ', 'ㅝ'), ('ㅜ', 'ㅔ', 'ㅞ'), ('ㅜ', 'ㅣ', 'ㅟ'), ('ㅡ', 'ㅣ', 'ㅢ')];
    const CONS_COMB: [(char, char, char); 11] = [
        ('ㄱ', 'ㅅ', 'ㄳ'), ('ㄴ', 'ㅈ', 'ㄵ'), ('ㄴ', 'ㅎ', 'ㄶ'), ('ㄹ', 'ㄱ', 'ㄺ'), ('ㄹ', 'ㅁ', 'ㄻ'), ('ㄹ', 'ㅂ', 'ㄼ'),
        ('ㄹ', 'ㅅ', 'ㄽ'), ('ㄹ', 'ㅌ', 'ㄾ'), ('ㄹ', 'ㅍ', 'ㄿ'), ('ㄹ', 'ㅎ', 'ㅀ'), ('ㅂ', 'ㅅ', 'ㅄ'),
    ];

    fn combine(table: &[(char, char, char)], a: char, b: char) -> Option<char> { table.iter().find(|t| t.0 == a && t.1 == b).map(|t| t.2) }
    fn split(table: &[(char, char, char)], c: char) -> Option<(char, char)> { table.iter().find(|t| t.2 == c).map(|t| (t.0, t.1)) }
    fn index(table: &[char], c: char) -> Option<usize> { table.iter().position(|&x| x == c) }

    /// KS X 1001 완성형 2350자 (자주 쓰는 글자) 여부
    static COMMON: LazyLock<Vec<bool>> = LazyLock::new(|| {
        (0..11172u16).map(|i| {
            let mut b = [0u8; 4];
            let n = unsafe { windows::Win32::Globalization::WideCharToMultiByte(949, 0, &[0xAC00 + i], Some(&mut b), windows::core::PCSTR::null(), None) };
            n == 2 && (0xB0..=0xC8).contains(&b[0]) && b[1] >= 0xA1   // 둘째 바이트가 A1 보다 작으면 KS X 1001 에 없는 확장 글자
        }).collect()
    });

    pub fn is_vowel(c: char) -> bool { JUNG.contains(&c) }

    pub fn to_jamo(s: Stroke) -> char {
        if s.shift && !s.shift_slip && let Some(i) = SHIFT_KEYS.iter().position(|&k| k == s.key) { return SHIFT_JAMO[i]; }
        JAMO[KEYS.iter().position(|&k| k == s.key).expect("a~z 키만 들어옴")]
    }

    fn syllable_index(c: char) -> Option<usize> { ('가'..='힣').contains(&c).then(|| c as usize - 0xAC00) }

    pub fn is_common_syllable(c: char) -> bool { syllable_index(c).is_some_and(|i| COMMON[i]) }

    pub fn join(list: &[Syllable]) -> String { list.iter().map(|s| s.ch).collect() }

    /// 한글/영문 문자열을 두벌식 자판에서 누르는 키 문자열로 바꿈 (안녕 → dkssud)
    pub fn to_keys(s: &str) -> String {
        let mut out = String::new();
        for ch in s.chars() {
            if syllable_index(ch).is_some() { append_syllable(&mut out, ch, false); }
            else if ch.is_ascii_alphabetic() { out.push(ch.to_ascii_lowercase()); }
            else { append_jamo(&mut out, ch, false); }
        }
        out
    }

    fn append_syllable(out: &mut String, ch: char, upper: bool) {
        let i = ch as usize - 0xAC00;
        append_jamo(out, CHO[i / 588], upper);
        append_jamo(out, JUNG[i % 588 / 28], upper);
        if i % 28 > 0 { append_jamo(out, JONG[i % 28], upper); }
    }

    fn append_jamo(out: &mut String, j: char, shift_upper: bool) {
        if let Some((a, b)) = split(&VOWEL_COMB, j).or_else(|| split(&CONS_COMB, j)) {
            append_jamo(out, a, shift_upper);
            append_jamo(out, b, shift_upper);
        } else if let Some(k) = index(&SHIFT_JAMO, j) {
            out.push(if shift_upper { SHIFT_KEYS[k].to_ascii_uppercase() } else { SHIFT_KEYS[k] } as char);
        } else if let Some(k) = index(&JAMO, j) {
            out.push(KEYS[k] as char);
        }
    }

    pub fn is_hangul_char(c: char) -> bool { ('가'..='힣').contains(&c) || ('\u{3131}'..='\u{318E}').contains(&c) }

    /// 선택한 글 통째로 변환 → (결과, 한글로 바꿨는지). 한글이 들어 있으면 한글 → 영문 자판, 없으면 영문 → 한글.
    /// 숫자·기호·띄어쓰기·줄바꿈은 그대로 두고, 쌍자음(ㅃ)은 대문자(Q)로 / 대문자(Q)는 쌍자음(ㅃ)으로 바꿈.
    pub fn convert_text(s: &str) -> (String, bool) {
        let mut out = String::with_capacity(s.len() * 2);
        if s.chars().any(is_hangul_char) {
            for ch in s.chars() {
                if syllable_index(ch).is_some() { append_syllable(&mut out, ch, true); }
                else if is_hangul_char(ch) { append_jamo(&mut out, ch, true); }
                else { out.push(ch); }
            }
            return (out, false);
        }
        let mut run = Vec::new();
        for ch in s.chars() {
            if ch.is_ascii_alphabetic() { run.push(Stroke::from_char(ch)); continue; }
            out.push_str(&join(&compose(&run)));
            run.clear();
            out.push(ch);
        }
        out.push_str(&join(&compose(&run)));
        (out, true)
    }

    /// 키 문자열을 한글로 조합해서 보여줌 (dkssud → 안녕)
    pub fn from_keys(keys: &str) -> String {
        let l: Vec<Stroke> = keys.bytes().filter(u8::is_ascii_alphabetic).map(|c| Stroke::new(c.to_ascii_lowercase(), false, false)).collect();
        join(&compose(&l))
    }

    pub fn compose(strokes: &[Stroke]) -> Vec<Syllable> {
        let mut c = Composer::default();
        for s in strokes { c.add(to_jamo(*s)); }
        c.commit();
        c.out
    }

    /// 화면에 보이는 그대로 조합: segs 는 서로 이어지지 않는 조각들의 시작 위치.
    /// (한글 상태에서 Backspace 로 확정된 글자가 생기면, 그 뒤에 치는 자모는 앞 글자와 합쳐지지 않음)
    pub fn compose_segs(strokes: &[Stroke], segs: Option<&[usize]>) -> Vec<Syllable> {
        match segs {
            Some(segs) if segs.len() > 1 => (0..segs.len())
                .flat_map(|i| {
                    let to = segs.get(i + 1).copied().unwrap_or(strokes.len()).min(strokes.len());
                    compose(&strokes[segs[i].min(to)..to])
                })
                .collect(),
            _ => compose(strokes),
        }
    }

    /// 마지막 글자가 시작되는 키 위치 (rksk = 가나 → 2: "나"는 s,k 로 이루어짐)
    pub fn last_syllable_start(strokes: &[Stroke]) -> usize {
        let full = compose(strokes);
        if full.len() <= 1 { return 0; }
        (1..strokes.len()).rev().find(|&i| {
            let p = compose(&strokes[..i]);
            p.len() == full.len() - 1 && p.iter().zip(&full).all(|(a, b)| a.ch == b.ch)
        }).unwrap_or(0)
    }

    /// KS X 1001 에는 없지만 채팅에서 흔히 쓰는 글자 (됬 같은 흔한 맞춤법 실수 포함)
    const EXTRA_COMMON: &str = "됬됫햏뷁똠쀍꺆쨔뀨쀼잌앜핰킄낰헠쿸숰욬엌잇챱깄";

    pub fn is_common_or_chat(c: char) -> bool { is_common_syllable(c) || EXTRA_COMMON.contains(c) }

    /// clus: 모음 없이 겹자음(ㄳ 등)일 때 두번째 자음
    #[derive(Default)]
    struct Composer { out: Vec<Syllable>, cho: Option<char>, clus: Option<char>, jung: Option<char>, jong: Option<char> }

    impl Composer {
        fn commit(&mut self) {
            let (cho, clus, jung, jong) = (self.cho.take(), self.clus.take(), self.jung.take(), self.jong.take());
            let (ch, complete) = match (cho, jung, clus) {
                (Some(c), Some(v), _) => {
                    let code = (index(&CHO, c).unwrap() * 21 + index(&JUNG, v).unwrap()) * 28 + jong.map_or(0, |j| index(&JONG, j).unwrap());
                    (char::from_u32(0xAC00 + code as u32).unwrap(), true)
                }
                (Some(c), None, Some(d)) => (combine(&CONS_COMB, c, d).unwrap(), false),
                (Some(c), None, None) => (c, false),
                (None, Some(v), _) => (v, false),
                (None, None, _) => return,
            };
            self.out.push(Syllable { ch, complete });
        }

        fn add(&mut self, j: char) { if is_vowel(j) { self.add_vowel(j) } else { self.add_consonant(j) } }

        fn add_consonant(&mut self, c: char) {
            if let Some(cho) = self.cho {
                if self.jung.is_none() {
                    if self.clus.is_none() && combine(&CONS_COMB, cho, c).is_some() { self.clus = Some(c); return; }
                } else if let Some(jong) = self.jong {
                    if let Some(comb) = combine(&CONS_COMB, jong, c) { self.jong = Some(comb); return; }
                } else if JONG.contains(&c) { self.jong = Some(c); return; }
            }
            self.commit();
            self.cho = Some(c);
        }

        fn add_vowel(&mut self, v: char) {
            if let (Some(_), Some(second)) = (self.cho, self.clus) {
                self.clus = None;
                self.commit();
                self.cho = Some(second);
                self.jung = Some(v);
                return;
            }
            let Some(jung) = self.jung else { self.jung = Some(v); return; };
            if let Some(jong) = self.jong {
                let next = match split(&CONS_COMB, jong) {
                    Some((a, b)) => { self.jong = Some(a); b }
                    None => { self.jong = None; jong }
                };
                self.commit();
                self.cho = Some(next);
                self.jung = Some(v);
                return;
            }
            // 모음만 있거나 초성+중성 상태
            if let Some(comb) = combine(&VOWEL_COMB, jung, v) { self.jung = Some(comb); return; }
            self.commit();
            self.jung = Some(v);
        }
    }
}

/// "창/입력칸을 옮겨도 한/영 유지" 판단
pub mod mode_rule {
    /// 창을 옮긴 뒤 이 시간 동안은, 한/영 키를 누르지 않았는데 바뀐 한/영을 창이 스스로 되돌린 것으로 봄
    pub const SETTLE_MS: u64 = 1500;

    /// moved: 방금 다른 창·입력칸으로 옮겼음. settling: 옮긴 지 SETTLE_MS 가 안 지났음 (그 창의 한/영을 조금 늦게 되돌리는 경우가 있음).
    /// user_toggled: 사용자가 한/영 키를 눌렀거나 이 프로그램이 변환하면서 바꿨음
    pub fn should_restore(keep: bool, moved: bool, settling: bool, user_toggled: bool, last_mode: i32, mode: i32) -> bool {
        keep && (moved || settling) && !user_toggled && last_mode >= 0 && mode >= 0 && mode != last_mode
    }

    /// 지금 상태를 '마지막으로 쓰던 한/영'으로 기억할지: 글자를 쳤거나 한/영을 바꾼 곳에서만 (처음 한 번은 그냥).
    /// 버튼·목록처럼 한/영 입력이 꺼진 곳은 늘 '영'으로 읽혀서, 거기 머물기만 해도 '영'을 기억하면 안 됨.
    pub fn should_learn(mode: i32, typed: bool, user_toggled: bool, last_mode: i32) -> bool { mode >= 0 && (typed || user_toggled || last_mode < 0) }

    /// text 끝이 영문·한글 표기 중 무엇인지 보고 그만큼 잘라 냄 (앞 단어들을 뒤에서부터 확인할 때). 0: 영문, 1: 한글, -1: 모름
    pub fn take_end(text: &mut String, english: &str, hangul: &str) -> i32 {
        for (mode, form) in [(0, english), (1, hangul)] {
            if !text.is_empty() && text.ends_with(form) { text.truncate(text.len() - form.len()); return mode; }
        }
        -1
    }

    /// 커서 앞에 실제로 찍힌 글자로 본 한/영. 0: 영문, 1: 한글, -1: 알 수 없음
    pub fn from_screen(before_caret: Option<&str>, english: &str, hangul: &str) -> i32 {
        let Some(t) = before_caret.filter(|t| !t.is_empty()) else { return -1 };
        if t.ends_with(english) { return 0; }
        if t.ends_with(hangul) { return 1; }
        // 조합 중인 마지막 글자는 아직 문서에 없는 앱이 많음 (실측: hello 를 한글로 치면 ㅗ디ㅣ 까지만 읽힘)
        let mut head = hangul.chars();
        head.next_back();
        if !head.as_str().is_empty() && t.ends_with(head.as_str()) { 1 } else { -1 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { None, ToHangul, ToEnglish }

#[derive(Clone, Debug)]
pub struct Decision {
    pub kind: Kind,
    /// 새로 입력할 글자
    pub converted: String,
    /// 화면에 있던 글자 (되돌리기용)
    pub original: String,
    /// 지워야 할 글자 수
    pub shown: usize,
    /// 예외 목록용 키 문자열 (소문자)
    pub keys: String,
    /// "항상 바꿀 단어" 목록 때문에 바뀜
    pub forced: bool,
    /// 영어 단어 + 조사 (ai가) — 앞 단어 다시 검사는 안 함
    pub mixed: bool,
    /// 바꾼 뒤에도 한/영 상태 그대로 (한글 상태에서 친 '먀가' → 'ai가' 처럼 계속 한글)
    pub same_mode: bool,
}

impl Decision {
    pub fn none() -> Self { Self::new(Kind::None, "", "", 0, "") }
    fn new(kind: Kind, converted: &str, original: &str, shown: usize, keys: &str) -> Self {
        Self { kind, converted: converted.into(), original: original.into(), shown, keys: keys.into(), forced: false, mixed: false, same_mode: false }
    }
    pub fn is_none(&self) -> bool { self.kind == Kind::None }

    /// 한국어 문장 속의 짧은 영어(C, OO): 글자만 영어로 바꾸고 한글 상태는 그대로 ('ai가' 와 같은 방식)
    fn keep_hangul(mut self) -> Self { self.kind = Kind::ToHangul; self.mixed = true; self.same_mode = true; self }
}

/// 대소문자를 가리지 않는 영문 단어 모음
#[derive(Default, Clone)]
pub struct CiSet(HashSet<String>);

impl CiSet {
    fn of<S: AsRef<str>>(words: &[S]) -> Self { Self(words.iter().map(|w| w.as_ref().to_lowercase()).collect()) }
    pub fn contains(&self, w: &str) -> bool {
        if w.bytes().any(|c| c.is_ascii_uppercase()) { self.0.contains(&w.to_lowercase()) } else { self.0.contains(w) }
    }
    pub fn add(&mut self, w: &str) -> bool { self.0.insert(w.to_lowercase()) }
    pub fn remove(&mut self, w: &str) -> bool { self.0.remove(&w.to_lowercase()) }
    pub fn clear(&mut self) { self.0.clear() }
    pub fn iter(&self) -> impl Iterator<Item = &String> { self.0.iter() }
}

type Words = HashSet<&'static str>;
macro_rules! words {
    ($($(#[$doc:meta])* $name:ident = $text:expr;)*) => { $($(#[$doc])* static $name: LazyLock<Words> = LazyLock::new(|| $text.split(' ').collect());)* };
}

words! {
    /// 명령어 창(터미널)의 창 종류
    TERMINAL_WINDOWS = "ConsoleWindowClass CASCADIA_HOSTING_WINDOW_CLASS PseudoConsoleWindow mintty PuTTY KiTTY VirtualConsoleClass Alacritty org.wezfurlong.wezterm";
    /// 쌍자음·ㅒㅖ 키가 섞인 2글자 약자 중 영어로 볼 것 (TV = ㅆㅍ)
    SHIFT_ACRONYMS = "tv pc pt ot ok kt it qr hr qa pr ps pd ea pg ir vr ar er tf rt cd cs sf gs dc ev ex qc td";
    /// 한글로 읽히는 드문 영어 단어 (gown = 해주, spa = 넴). 영문 상태로 친 영어 단어 바로 뒤에서만 영어로 봄
    ENGLISH_AFTER_ENGLISH = "gown spa cot dork claus aha ahem sus goth sown dory chai wyrm goto wha ale dirk soto aka rot";
    /// 한국어를 치던 중에도 '영어 + 조사' 로 볼 두 글자 영어 (tv를). 나머지는 오타일 때가 더 많음 (ㅡㄱ는 그는 → mr는)
    TWO_LETTERS = "ai pc ui tv pt id it ip vr ar os js hr pr qa ms cd gm kb lg ok ux iq io hp py xi as";
    /// 자음만 친 채팅 말 (ㅇㅇ ㄴㄴ ㅇㅋ ㄱㅅ ㅈㅅ ㅎㅇ ㄹㅇ ㅇㅈ ㄴㅇㅂ ㄹㅇㅋㅋ ㅈㄱㄴ ㄱㅊ ㄷㄷ). 뒤 단어가 한글로 바뀔 때만 같이 바꿈
    CHAT_JAMO = "dd ddd ss sss dz rt wt gd fd dw sdq fdzz wrs rc ee";
    /// 영문 상태로 치면 멀쩡한 한글이 되는 명령어 (cls = 친, rm = 그). 명령어 창에서만 씀
    COMMANDS = "cls dir rm cp vi dism rmdir du su go sys goto sh dd visudo dnf flatpak cl gh fd cmd dns smtp vps wlan tls sns co sha";
    /// 한글 상태로 쳤을 때 한국어로 둘 말: 해ㅠ 내ㅜ 개ㅡ 처럼 한 글자 뒤의 ㅠ·ㅜ·ㅡ (gob, son, rom)와 표정·초성 ㅇㅁㅇ ㅜㅁㅜ ㅁㅊㄷ (dad, nan, ace). 뒤 단어가 영어면 그때 같이 바뀜
    HANGUL_KEEP = "roz gob sob son rob ron rom don dom ton tom won dib din dim fob fon dad ada nan gag rad af ace";
    /// 영어이기도 하지만 숫자 바로 뒤에서는 한국어인 말: 패 무 부 랭 에
    AFTER_DIGIT = "vo an qn fod dp";
    /// 숫자 바로 뒤의 단위·서수 (16gb = 16휴, 60fps = 60렌). 한국어로 더 많이 쓰는 dl(10이), cl(3치), wh(10조)는 뺌
    UNITS = "th st nd rd kb mb gb tb pb kib mib gib tib kbps mbps gbps km cm mm nm um kg mg ml hz khz mhz ghz fps rpm bpm dpi ppi px pt em rem kw kwh mw gw mah kv mv am pm sec min mins hr hrs ms ft lb lbs oz inch bit bits byte bytes cal kcal cc mp kpa mpa hpa psi db usd krw k m p d g x c v ti xl";
    /// 표준국어대사전의 격조사·보조사·접속조사 중 채팅에서 영어 낱말 뒤에 흔히 붙는 것만 (ai가, pc에서, app을, api는, usb예요)
    JOSA = "가 이 은 는 을 를 에 의 와 과 도 로 으로 만 에서 에게 한테 께 랑 이랑 까지 부터 처럼 보다 마다 밖에 조차 이나 나 이든 든 이라도 라도 야 이야 요 이요 예요 이에요 인 인데 이고 고 이라 라 이라고 라고 이랑은 이다 다 였다 입니다 입니까 이라는 라는 이란 인가 인가요 이었다 에선 에서는 에는 으로는 로는 한테는 이는 이가 에요";
    /// 키로 보면 영어 단어 끝에 거의 없는 조사 (Tom은 = Tomdms). 도(eh)·다(ek)·요(dy) 는 영어 끝과 헷갈려서 뺌 (Halteh, burek)
    CLEAR_JOSA = "은 는 이 가 을 를 의 에 와 과 에서 에게 한테 이랑 까지 부터 처럼 보다 입니다 입니까 이에요 이라는 라는 이라고 라고 에는 에서는";
    /// 받침 있는 한글 한 글자와 키가 겹치는 약어: 눈 맨 운 펜 센 롱 봉 폰 친 궁. 낫는(skt)·신는(tls)·든가(ems) 처럼 틀린 조사가 말이 되는 것은 뺌
    CLASHING = "sns aos dns vps tps fhd qhd vhs cls rnd";
    /// 앞부분이 한국어 단어이거나 한 글자라도 영어로 볼 묶음 (for문 = 랙문, sns계정 = 눈계정, x축, k팝)
    PAIRS = "for문 if문 while문 else문 switch문 case문 try문 catch문 throw문 return문 import문 print문 select문 insert문 update문 delete문 where문 sql문 qr코드 dna검사 dna정보 dna분석 sns계정 sns광고 sns마케팅 sns채널 sns게시물 sns게시글 sns인증 dns서버 dns주소 dns설정 x축 y축 z축 x좌표 y좌표 z좌표 x선 a팀 b팀 c팀 a급 b급 c급 s급 a형 b형 o형 a안 b안 e메일 k팝 t셔츠 u턴 c언어 s사이즈 m사이즈 l사이즈 xl사이즈 a급영화 b급영화 c급영화";
}

/// 줄임말에서 ' 뒤에 오는 말 → 앞에 올 수 있는 말. 's 는 John's 처럼 아무 영어 단어나 되므로 따로 봄
static SHORT_FORMS: LazyLock<HashMap<&str, Words>> = LazyLock::new(|| {
    [("t", "don doesn didn can couldn won wouldn shouldn isn aren wasn weren hasn haven hadn ain mustn needn mightn shan"),
     ("m", "i"),
     ("re", "i you we they who what where there how these those"),
     ("ve", "i you we they who could would should might must"),
     ("ll", "i you he she it we they that this there who what"),
     ("d", "i you he she it we they that there who what how where"),
     ("all", "y"), ("am", "ma"), ("clock", "o"), ("em", "let")]
        .into_iter().map(|(k, v)| (k, v.split(' ').collect())).collect()
});

/// 영어 뒤에 붙는 하다·되다·시키다 (commit했어, update되면, test시켜줘)와 JOSA 에 없는 조사 (api지만, github면)
static TAILS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let mut t: HashSet<String> = concat!(
        "하고 하고는 하고도 하면 께서 께서는 으로서 로서 으로써 로써 에도 에만 에까지 에서만 에서도 에서의 에서부터 까지도 까지는 까지만 부터는 부터도 만이 만은 만을 만의 만도 만으로 로만 으로만 로도 으로도 로부터 으로부터 와는 와도 과는 과도 와의 과의 보다는 보다도 처럼은 한테도 한테서 에게는 에게도 ",
        "란 이며 이자 이든지 든지 거나 이거나 마저 대로 만큼 만큼은 만큼이나 끼리 씩 째 짜리 이야말로 야말로 같은 같이 같아 같아요 같은데 말고 말고는 빼고 이니 이어서 여서 일 일까 일까요 인지 인거 인듯 인데요 인데도 이신 이었던 였던"
    ).split(' ').map(String::from).collect();
    for s in "지만 니까 네 네요 죠 라서 라면 면 라도 라니 었어 었어요 었는데 었습니다 었지 거든 거든요 잖아 잖아요 긴 기도 구나 군요".split(' ') {
        t.insert(format!("이{s}"));
        t.insert(s.strip_prefix('었').map_or(s.to_string(), |r| format!("였{r}")));
    }
    let after = [
        "다 고 고는 고도 고서 고요 고자 구 구요 는 는데 는데요 는지 는건 는게 는거 는걸 면 면서 면서도 니 니까 기 기만 기도 기로 기는 기가 기에 지 지만 지도 지는 지마 자 자고 자는 자마자 게 게끔 려고 려면 려는 러 거나 거든 든 든지 던 던데 네 네요 냐 냐고 나 나요 도록 신 시는 시면 시고 시죠 시나요 실 세요 며 므로 라 라고 라는 라면 다가 다보니 겠다 겠어 겠어요 겠네 겠네요 겠습니다 겠지 겠지만 겠는데 죠 지요",
        " 요 서 서는 도 도되 야 야지 야돼 야해 야함 야할 야겠다 야죠 야만 줘 줘요 줘서 주세요 주면 주고 주는 주니 주네 주지 줄 준 줬 줬어 줬는데 줌 드림 드려 드릴 드립니다 봐 봐요 봐야 보고 보자 보면 보니 보니까 본 볼 봤 봤어 봤는데 봤더니 놓고 놓은 놨어 둬 둔 두고 뒀어 버려 버렸 버렸어 버린 버림 라 라고",
        "다 다가 다고 다는 다면 다며 어 어요 어서 어도 어야 으면 으니 으니까 을 을때 음 는데 는데요 는지 네 네요 나 나요 냐 냐고 고 고요 지 지만 죠 지요 던 던데 습니다 습니까 거든 거든요 잖아 잖아요 구나 더니 더라 더라고 더라고요 더라구요 었던 었는데 었다",
        " 까 까요 게 게요 거 건 걸 께 께요 지 지도 때 때는 때도 때마다 수 수록 수가 수도 수는 래 래요 려고 텐데 뿐 만 만한 듯 뻔 거야 거예요 거고 거임 거니까",
        " 다 다고 다는 다면 다며 다음 뒤 뒤에 후 후에 지 채 거 건 것 걸 게 거야 테 번 듯 대 대요 데 데요 적 상태",
        " 이 을 은 과 으로 에",
        "니다 니다만 니까 시다",
    ];
    for stems in ["하 해 했 할 한 함 합", "되 돼 됐 될 된 됨 됩", "시키 시켜 시켰 시킬 시킨 시킴 시킵"] {
        for (stem, ends) in stems.split(' ').zip(after) {
            for a in ends.split(' ') { t.insert(format!("{stem}{a}")); }
        }
    }
    t
});

/// 영문 상태에서 친 말을 영어로 보고 그대로 둘 점수
const ENGLISH_KEEP: f64 = 6.0;
/// 한국어라면 누를 이유가 없는 Shift 가 있는 말(Ziri, GitHub)은 더 낮은 점수로도 영어로 봄
const CAPITAL_KEEP: f64 = 0.0;
const LAUGH_JAMO: &str = "ㅋㅎㅠㅜ";
/// 대문자 한 글자 뒤에 붙는 한 글자 낱말 (M창, B급, H씬, A형, T팀). 아무 글자나 받으면 Geo 가 G대, Neo 가 N대로 바뀜
const ONE_AFTER_LETTER: &str = "창급형씬팀반조존컵석관홀축선층열";
/// 영어 단어 뒤의 영문 상태에서도 한글로 바꿀 한 글자 낱말. 나머지(래 = fo, 소 = th, 곧 = rhe)는 of·the 의 오타일 때가 더 많아서, 뒤 단어가 한글로 바뀔 때 같이 바꿈
const TOP_SYLLABLES: &str = "그난내안수이네좀왜더다한잘할것게해넌날건전걸거돼저제못나아오때너응줄또널말마";
const COMMON_SYLLABLES: &str = "가어될자두몇뭐음와일큰야온예둘갈참씨곧꼭중된본번볼절순새적봐알돈니차밤올첫살후집딱문갖손세지늘존막총갔양데줘놈술눈애개주간분물서를옷입준단필년형별쓸의밥약잔군셋딸을칼샘맘달얘길짐열뭘";

/// 쌍자음·ㅒㅖ 가 되는 글쇠
fn changes_with_shift(key: u8) -> bool { b"qwertop".contains(&key) }
/// Shift 를 눌러도 한글이 그대로인 글쇠
fn plain_key(key: u8) -> bool { !changes_with_shift(key) }
/// 한 가지 글자로만 이루어졌는지
fn one_letter(s: &str) -> bool { s.chars().all(|c| s.starts_with(c)) }

pub fn english_text(keys: &[Stroke]) -> String { keys.iter().map(Stroke::english_char).collect() }
fn lower_text(keys: &[Stroke]) -> String { keys.iter().map(|k| k.key as char).collect() }

fn any_caps(keys: &[Stroke]) -> bool { keys.iter().any(|k| k.caps) }

/// ㅁㅊ ㅎㄷㄷ ㄹㅇ 처럼 자음만 친 초성 채팅인지
fn only_consonants(syl: &[Syllable]) -> bool { syl.iter().all(|s| !s.complete && !hangul::is_vowel(s.ch)) }

fn all_common(syl: &[Syllable]) -> bool { syl.iter().all(|s| s.complete && hangul::is_common_or_chat(s.ch)) }

fn has_vowel(w: &str) -> bool { w.contains(['a', 'e', 'i', 'o', 'u', 'y']) }

/// 왼손 자음 글쇠 (ㅂㅈㄷㄱㅅㅁㄴㅇㄹㅎㅋㅌㅊㅍ)가 있는지
fn has_consonant_key(w: &str) -> bool { w.bytes().any(|c| b"qwertasdfgzxcv".contains(&c)) }

/// 두벌식으로 자음 키만(ㅋㅋ ㅎㅇ) 쳤거나 같은 모음만 반복(ㅠㅠ ㅜㅜ ㅡㅡ) — 한글 자모 놀이
fn only_one_jamo_kind(w: &str) -> bool {
    let vowel = |c: u8| b"yuiophjklbnm".contains(&c);
    !w.bytes().any(vowel) || w.bytes().all(vowel) && one_letter(w)
}

fn looks_english(w: &str) -> bool {
    if !w.contains(['a', 'e', 'i', 'o', 'u']) { return false; }
    let b = w.as_bytes();
    let mut cons = 0;
    for i in 0..b.len() {
        if b"aeiouy".contains(&b[i]) { cons = 0; } else { cons += 1; }
        if cons >= 5 || i >= 2 && b[i] == b[i - 1] && b[i] == b[i - 2] { return false; }
    }
    true
}

/// 대문자가 중간에만 있음 (goTd = 했ㅇ): 영어가 아니라 쌍자음을 친 것
fn odd_case(eng: &str) -> bool { eng.bytes().any(|c| c.is_ascii_lowercase()) && eng.bytes().skip(1).any(|c| c.is_ascii_uppercase()) }

/// Shift 를 눌러도 한글이 그대로인 키(ㅁㄴㅇㄹㅎㅋㅌㅊㅍ ㅛㅕㅑㅗㅓㅏㅣㅠㅜㅡ)를 Shift 로 쳤는지 (So, GitHub, NASA) → 영어라는 단서.
/// Shift 를 이어서 누른 구간에 쌍자음·ㅒㅖ 키(Q W E R T O P)가 있으면 그 글자를 치다 묻은 것일 수 있어서 안 침 (EKfk = 따라, dKQk = 아빠, dO = 얘).
/// 단어 끝에만 묻은 것도 뒤의 ? ! 를 치려고 미리 누른 것일 수 있어서 안 침 (anjdI? = 뭐야?).
fn english_shift(keys: &[Stroke]) -> bool {
    if keys.len() < 2 { return false; }
    let mut i = 0;
    while i < keys.len() {
        let from = i;
        while i < keys.len() && keys[i].shift { i += 1; }
        let plain = keys[from..i].iter().all(|k| plain_key(k.key));
        if i > from && plain && (from == 0 || i < keys.len() && keys.len() >= 4) { return true; }   // 중간 대문자는 짧은 말이면 오타일 수 있음 (aNf = 물)
        i += 1;
    }
    false
}

/// 한 글자짜리 한글을 첫 글쇠만 Shift 로 침 (Sns = 눈, Xl = 티): Shift 를 눌러도 한글이 같은 글쇠라 한국어면 누를 이유가 없음. 두 글자부터는(Dkssud) 잘못 누른 한국어가 더 많다고 보고 그대로 바꿈
fn capital_one(keys: &[Stroke], syl: &[Syllable]) -> bool {
    keys.len() >= 2 && syl.len() == 1 && keys[0].shift && plain_key(keys[0].key) && !keys[1..].iter().any(|k| k.shift)
}

fn run_at_end(w: &str) -> usize {
    let last = w.as_bytes()[w.len() - 1];
    w.bytes().rev().take_while(|&c| c == last).count()
}

/// 한국어 채팅에서만 나오는 꾸밈을 떼어 낸 알맹이의 범위: 앞뒤에 붙은 ㅋㅋ ㅎㅎ ㅠㅠ ㅜㅜ (2번 이상), 끝에서 늘여 쓴 모음 (진짜ㅏㅏ).
/// 뗄 것이 없으면 None. 알맹이가 한글로 멀쩡한지는 안 봄
fn chat_core(keys: &[Stroke], lower: &str) -> Option<(usize, usize)> {
    let b = lower.as_bytes();
    let mut from = b.iter().take_while(|&&c| c == b[0]).count();
    if from < 2 || !b"zgbn".contains(&b[0]) { from = 0; }
    let mut to = b.len();
    if from == to { return None; }   // ㅋㅋㅋ 뿐
    let (run, last) = (run_at_end(lower), b[to - 1]);
    if run >= 2 && b"zgbn".contains(&last) || run >= 2 && last == b'm' && to - run > 2 {
        to -= run;
        if last == b'g' && hangul::compose(&keys[from..to + 1]).last().is_some_and(|s| s.ch == '좋') { to += 1; }   // 좋ㅎㅎ 의 받침 ㅎ
    } else if run >= 3 && b"yuiophjklm".contains(&last) { to -= run - 1; }   // 늘인 모음은 하나만 남김
    (to > from && (from > 0 || to < b.len())).then_some((from, to))
}

/// 한글 상태에서 친 ㅠㅠ모두, 좀ㅎㅎ, 진짜ㅏㅏㅏ 인지
fn korean_chat(keys: &[Stroke], lower: &str) -> bool { chat_core(keys, lower).is_some_and(|(from, to)| all_common(&hangul::compose(&keys[from..to]))) }

/// 단어 중간에 쌍자음·ㅒㅖ 키만 Shift 로 침 (wOrk = 쟤가, roT = 갰). 영어는 그 자리에 대문자를 쓰지 않음 → 한국어라는 단서
fn korean_shift(keys: &[Stroke]) -> bool {
    keys.iter().any(|k| k.shift) && keys.iter().enumerate().all(|(i, k)| !k.shift || i > 0 && changes_with_shift(k.key))
}

fn quote(s: &str) -> bool { let s = s.trim_start_matches('이'); s.starts_with("라고") || s.starts_with("라는") }

/// 글쇠가 영어 단어에 안 나오는 조사(라고 = fkrh, 에서 = dptj, 는 = sms)와 라고·라는 뒤에 이어 쓴 말(라고했어, 라는게)
fn strong_josa(s: &str) -> bool { s.chars().count() > 1 && CLEAR_JOSA.contains(s) || "은는을를의와과만".contains(s) || quote(s) }

/// 받침 번호 (없으면 0)
fn final_of(s: &Syllable) -> u32 { if s.complete { (s.ch as u32 - 0xAC00) % 28 } else { 0 } }

/// 받침 있는 글자 뒤에 올 수 없는 조사인지 (눈는, 눈를 → sns는, sns를)
fn wrong_josa(syl: &[Syllable], josa: &str) -> bool {
    let f = syl.last().map_or(0, final_of);
    f > 0 && ("는를가와".contains(josa) || josa == "로" && f != 8)
}

fn circles(eng: &str) -> bool { eng.len() > 1 && eng.bytes().all(|c| c == b'O') }

fn cat(a: &str, b: &str) -> String { [a, b].concat() }

/// 친 글자와 그것을 읽은 여러 모습
#[derive(Clone, Copy)]
struct Typed<'a> { keys: &'a [Stroke], hangul_mode: bool, eng: &'a str, lower: &'a str, han: &'a str, shown: usize }

impl Typed<'_> {
    /// 영어와 한글을 나눠 바꾼 결과
    fn split(&self, converted: &str) -> Decision {
        let original = if self.hangul_mode { self.han } else { self.eng };
        Decision { mixed: true, same_mode: self.hangul_mode, ..Decision::new(Kind::ToHangul, converted, original, self.shown, self.lower) }
    }
}

/// 숫자를 끼고 붙여 친 말의 한 조각 (시즌2의 = 시즌+2, 의)
#[derive(Clone, Debug, Default)]
pub struct Piece { pub keys: Vec<Stroke>, pub segs: Option<Vec<usize>>, pub tail: String }

pub struct Detector {
    pub english: CiSet,
    pub korean: HashSet<String>,
    /// 한글로 읽으면 멀쩡한 글자지만 말이 안 되는 영어 단어 (today = 생묘) → 한글 상태에서도 영어로 봄
    sure_english: CiSet,
    /// 자동으로 만든 영어 보강 목록 (english 에도 들어 있음). 덜 흔한 말이라 '영어 + 조사' 로 나눌 때는 안 씀 (리마는 → flak는)
    more_english: CiSet,
    /// 영구 예외
    pub ignore: CiSet,
    /// 이번 실행 동안만
    pub session_ignore: CiSet,
    /// 영문 상태에서 치면 항상 한글로 (키 문자열)
    pub force_hangul: CiSet,
    /// 한글 상태에서 치면 항상 영문으로 (키 문자열)
    pub force_english: CiSet,
    /// 대문자로 쳤을 때만 영어로 볼 약어 (목록에 대문자로 적은 것). 소문자는 초성 채팅(CSV = ㅊㄴㅍ)이나 오타(NFL = ㅜ리)와 헷갈림
    caps_acronyms: HashSet<String>,
    /// 약어 목록으로만 들어온 말: 뒤에 s·ed 를 붙여 보지 않음 (gsm + s = ㅎ는)
    no_suffix: CiSet,
    /// 한글로 바꾸면 아무도 안 쓰는 말이 되는 영어 (목록에 - 를 붙여 적은 것): gog = 햏, digi = 야햐. 영문 상태에서 그대로 두기만 하고 영어 단어로 치지는 않음
    not_korean: HashSet<String>,
    /// 한국어 문장에 섞어 쓰는 흔한 약어 (목록에 + 를 붙여 적은 것): cg = ㅊㅎ, tv = ㅅㅍ, gta = ㅎㅅㅁ. 뒤에 어떤 한국어가 붙어도 나눔 (sf영화, cg때문에)
    mixers: HashSet<String>,
    /// 영어 뒤에 붙여 쓰는 한국어 낱말 (파일, 계정, 버전)
    nouns: HashSet<String>,
    /// 앞에 있는 창이 명령어 창(터미널)임 → cls, rm 같은 명령어는 한글(친, 그)로 안 바꿈
    pub terminal: bool,
    /// 판단 민감도. 0: 신중(확실할 때만), 1: 보통, 2: 적극(애매해도 바꿈)
    pub level: i32,
    flow: [[f64; 27]; 27],
}

/// 글자 다음에 어떤 글자가 오는지의 로그 확률 (26 = 단어의 처음과 끝)
fn letter_flow<'a>(words: impl Iterator<Item = &'a str>) -> [[f64; 27]; 27] {
    let mut m = [[0.5f64; 27]; 27];   // 한 번도 안 나온 조합도 0 은 아니게
    for w in words {
        let mut prev = 26;
        for c in w.chars() {
            let c = c.to_ascii_lowercase();
            let c = if c.is_ascii_lowercase() { c as usize - 'a' as usize } else { 26 };
            m[prev][c] += 1.0;
            prev = c;
        }
        m[prev][26] += 1.0;
    }
    for row in &mut m {
        let sum: f64 = row.iter().sum();
        for v in row { *v = (*v / sum).ln(); }
    }
    m
}

impl Detector {
    pub fn new(english: &[String], korean: &[String], sure: &[&str], more: &[&str], acronyms: &[&str], nouns: &[&str]) -> Self {
        let english = CiSet::of(english);
        let korean: HashSet<String> = korean.iter().cloned().collect();
        let ko: Vec<String> = korean.iter().map(|w| hangul::to_keys(w)).collect();
        let mut flow = letter_flow(english.0.iter().map(String::as_str));
        let k = letter_flow(ko.iter().map(String::as_str));
        for i in 0..27 { for j in 0..27 { flow[i][j] -= k[i][j]; } }
        let mut d = Self {
            english, korean, flow, sure_english: CiSet::of(sure), more_english: CiSet::of(more),
            ignore: CiSet::default(), session_ignore: CiSet::default(), force_hangul: CiSet::default(), force_english: CiSet::default(),
            caps_acronyms: HashSet::new(), no_suffix: CiSet::default(), not_korean: HashSet::new(), mixers: HashSet::new(),
            nouns: nouns.iter().map(|s| s.to_string()).collect(), terminal: false, level: 1,
        };
        // 약어는 영어 철자 통계(flow)를 흐리지 않게 그 뒤에 넣음
        for line in acronyms {
            if let Some(w) = line.strip_prefix('-') { d.not_korean.insert(w.to_string()); continue; }
            let a = line.trim_start_matches('+');
            if a != *line { d.mixers.insert(a.to_string()); }
            if a.starts_with(|c: char| c.is_ascii_uppercase()) { d.caps_acronyms.insert(a.to_lowercase()); continue; }
            if d.english.add(a) { d.no_suffix.add(a); }
            d.sure_english.add(a);
        }
        d
    }

    pub fn is_terminal(window_class: &str) -> bool { TERMINAL_WINDOWS.contains(window_class) }

    /// 예외 단어인지 (영구 또는 이번 실행 동안)
    fn ignored(&self, w: &str) -> bool { self.ignore.contains(w) || self.session_ignore.contains(w) }

    /// 단어 목록에 없는 말이 영어 철자에 가까운지(+) 한국어를 친 키에 가까운지(-). snich = 4, 안녕ㅇ(dkssudd) = -5
    pub fn english_score(&self, lower: &str) -> f64 {
        let (mut s, mut prev) = (0.0, 26);
        for c in lower.bytes() { let c = (c - b'a') as usize; s += self.flow[prev][c]; prev = c; }
        s + self.flow[prev][26]
    }

    /// 한글 상태에서 ㄸ ㅉ ㅃ ㄲ ㅆ 를 치고 Shift 를 덜 뗀 채 ㅐ/ㅔ 를 쳐서 ㅒ/ㅖ 가 된 단어인지 (떄문, 뺴고, 썌, 쨰).
    /// 그 ㅒ/ㅖ 를 ㅐ/ㅔ 로 읽었을 때 멀쩡한 한글이면 한국어를 치다 생긴 오타 → 영어로 바꾸지 않음.
    fn is_shift_slip_typo(&self, keys: &[Stroke], segs: Option<&[usize]>) -> bool {
        let mut fixed = keys.to_vec();
        let mut any = false;
        for i in 1..keys.len() {
            if Stroke::is_shift_slip(keys[i - 1], keys[i].key, keys[i].shift) { fixed[i].shift_slip = true; any = true; }
        }
        if !any { return false; }
        let syl = hangul::compose_segs(&fixed, segs);
        self.korean.contains(&hangul::join(&syl)) || all_common(&syl)
    }

    /// 아직 한국어를 치는 중으로 볼 수 있는지: 전부 멀쩡한 글자이거나, 마지막에 친 자음 하나만 빼면 멀쩡한 글자 (빈ㄷ → 빈도, 했ㅇ → 했어, 앿 → 약속).
    pub fn maybe_typing_korean(keys: &[Stroke], segs: Option<&[usize]>) -> bool {
        if all_common(&hangul::compose_segs(keys, segs)) { return true; }
        if keys.len() < 3 || hangul::is_vowel(hangul::to_jamo(keys[keys.len() - 1])) { return false; }
        let n = keys.len() - 1;
        let hs: Option<Vec<usize>> = segs.map(|s| s.iter().copied().filter(|&x| x < n).collect());
        all_common(&hangul::compose_segs(&keys[..n], hs.as_deref()))
    }

    /// 두 글자 넘게 전부 Shift 를 누르고 쳤는지
    pub fn all_shift(keys: &[Stroke]) -> bool { keys.len() > 1 && keys.iter().all(|k| k.shift) }

    /// 영어 단어 목록에 있거나, 목록에 있는 단어의 활용형인지 (girls, played, making, cities, stopped, faster, quickly).
    /// 단어 목록에는 기본형만 있어서, 활용형을 영문 상태로 치면 한글로 잘못 바뀌던 문제(girls → 햐긴)를 막음.
    pub fn is_english_word(&self, w: &str) -> bool {
        if w.bytes().any(|c| c.is_ascii_uppercase()) { return self.is_english_word(&w.to_ascii_lowercase()); }
        if self.english.contains(w) { return true; }
        if w.len() < 4 || !w.is_ascii() { return false; }
        ["s", "es", "ed", "d", "ing", "er", "ers", "est", "ly", "ness", "ment", "ful", "less", "able"].iter().any(|&suf| {
            let Some(stem) = w.strip_suffix(suf) else { return false };
            if stem.len() < 3 || self.no_suffix.contains(stem) { return false; }
            if suf == "d" && !stem.ends_with('e') { return false; }   // used 는 되고 godd(행ㅇ), didd(양ㅇ) 는 안 됨
            let (b, short) = (stem.as_bytes(), &stem[..stem.len() - 1]);
            self.english.contains(stem)
                || suf != "s" && suf != "d" && self.english.contains(&cat(stem, "e"))      // making → make, used → use
                || stem.ends_with('i') && self.english.contains(&cat(short, "y"))            // cities, tried, happily
                || b.len() >= 4 && b[b.len() - 1] == b[b.len() - 2] && self.english.contains(short)   // stopped, running, bigger
        })
    }

    /// 띄어쓰기 없이 붙여 쓴 영어 단어 둘 이상인지 (wutheringwaves, leagueoflegends). 약어 조각은 안 셈: decideddl라는 = decide + ddl
    fn joined(&self, p: &str) -> bool {
        if p.len() < 8 { return false; }
        let mut ok = vec![false; p.len() + 1];   // ok[i]: 앞의 i 글자가 영어 단어들로 딱 나뉨
        ok[0] = true;
        for end in 2..=p.len() {
            let hit = (0..=end - 2).any(|from| {
                let part = &p[from..end];
                ok[from] && part.len() < p.len() && (part == "of" || part.len() > 2 && self.is_english_word(part) && !self.no_suffix.contains(part))
            });
            ok[end] = hit;
        }
        ok[p.len()]
    }

    /// 영문 상태로 친 말이 영어인지: 활용형으로만 영어인 말(thans, gowns)은 한국어 단어장(소문, 해준)이 먼저
    fn typed_english(&self, lower: &str, han: &str) -> bool { self.english.contains(lower) || !self.korean.contains(han) && self.is_english_word(lower) }

    fn is_valid_korean(&self, syl: &[Syllable]) -> bool {
        // 완성형 글자로만 이루어져야 함. 단, "안녕ㅋㅋ"처럼 끝에 붙은 ㅋ/ㅎ/ㅠ/ㅜ는 허용
        // — 같은 자모가 반복될 때만 (ㅋㅋ ㅎㅎ ㅠㅠ). ㅜㅎ 는 영어 -ng 를 친 것이라 웃음으로 안 봄 (airing → 먀갸ㅜㅎ)
        let last = syl[syl.len() - 1];
        let laugh = syl.iter().rev().take_while(|s| !s.complete && LAUGH_JAMO.contains(s.ch) && s.ch == last.ch).count();
        let main = &syl[..syl.len() - laugh];
        let end = main.len();
        if end == 0 { return false; }
        if self.korean.contains(&hangul::join(main)) && (self.level > 0 || end >= 2) { return true; }   // 사전에 있는 단어 (드문 글자 포함 가능)

        // 한 글자짜리는 오인이 잦아서(dot→앳, am→므) 보통은 한국어 단어 목록에 있을 때만, 신중은 아예 안 바꿈
        if end == 1 && self.level < 2 || main.iter().any(|s| !s.complete) { return false; }
        // 드문 글자: 채팅에서 흔한 글자(됬 등)는 인정하고, 긴 단어는 4글자에 1개까지 봐 줌 (긴 단어일수록 드문 글자가 섞이기 쉬움)
        let rare = main.iter().filter(|s| !hangul::is_common_or_chat(s.ch)).count();
        match self.level { 2 => true, 0 => rare == 0, _ => rare <= end / 4 }
    }

    /// 앞 단어 다시 검사용: 바로 뒤 단어가 한글로 바뀌었으니 이 단어도 한글일 가능성이 높음 → 기준을 낮춰서 판단 (rk dkssud → 가 안녕)
    pub fn looks_korean_in_context(&self, keys: &[Stroke]) -> bool {
        if keys.is_empty() || any_caps(keys) { return false; }
        let (eng, lower) = (english_text(keys), lower_text(keys));
        let syl = hangul::compose(keys);
        let word = self.is_english_word(&lower);
        if english_shift(keys) && word || self.acronym(keys, &lower, &syl) || capital_one(keys, &syl) { return false; }   // So, For, God, SNS, Sns
        if self.ignored(&lower) || self.force_english.contains(&lower) || self.not_korean.contains(&lower) || self.terminal && COMMANDS.contains(&*lower) { return false; }
        // ㅋㅋ ㅠㅠ ㅜㅜ ㅎㅎㅎ + 한국어 (gg 는 게임에서 영어로 많이 써서 세 번부터)
        let first = keys[0].key;
        let least = if first == b'g' { 3 } else { 2 };
        if one_letter(&lower) && b"zgbn".contains(&first) && lower.len() >= least { return true; }
        if CHAT_JAMO.contains(&*eng) { return true; }   // ㅇㅇ 알겠어
        if syl.iter().any(|s| !s.complete || !hangul::is_common_syllable(s.ch)) { return false; }
        // 영어 단어이기도 하면(so=내, go=해) 한국어 단어 목록에 있을 때만 — 뒤 단어가 한글이니 한국어일 가능성이 더 높음
        !word || self.korean.contains(&hangul::join(&syl))
    }

    /// 앞 단어 다시 검사용: 바로 뒤 단어가 영어로 바뀌었으니 이 단어도 영어일 가능성이 높음
    pub fn looks_english_in_context(&self, keys: &[Stroke]) -> bool {
        if keys.is_empty() || any_caps(keys) { return false; }
        let lower = lower_text(keys);
        if self.ignored(&lower) || self.force_hangul.contains(&lower) { return false; }
        if keys.len() == 1 { return if keys[0].shift { !b"zgbn".contains(&keys[0].key) } else { b"iukyaxcopjlvr".contains(&keys[0].key) }; }   // K, I, u. ㅋ ㅎ ㅠ ㅜ ㅗ ㅡ ㅇ ㄴ 은 한국어 채팅에서 혼자 씀
        if self.is_shift_slip_typo(keys, None) { return false; }
        if self.is_english_word(&lower) { return true; }   // 뒤 단어가 영어이니, 한국어 단어이기도 한 영어 단어(to=새, go=해)도 영어로
        let syl = hangul::compose(keys);
        if self.korean.contains(&hangul::join(&syl)) || korean_chat(keys, &lower) || all_common(&syl) || only_consonants(&syl) { return false; }
        if has_vowel(&lower) { looks_english(&lower) && self.english_score(&lower) > 0.0 } else { keys.len() <= 5 && !Self::maybe_typing_korean(keys, None) }   // smth, mrng 처럼 모음을 뺀 말
    }

    /// 앞 단어 다시 검사: 바로 뒤 단어가 kind 로 바뀔 때, 띄어쓰기로 이어진 앞 단어들(prev, 오래된 것부터) 중 뒤에서 몇 개를 같이 바꿀지.
    /// 확실한 한국어 뒤에 붙은 애매한 말(공부 해 cause 의 해 = go)은 한국어로 둠.
    /// korean_before: prev 바로 앞이 방금 한글로 바꾼 단어임. flow: prev 의 단어마다, 그 단어를 치기 전의 문장 흐름 (next_flow)
    pub fn context_count(&self, prev: &[Vec<Stroke>], kind: Kind, korean_before: bool, flow: Option<&[i32]>) -> usize {
        let fits = |k: &[Stroke]| if kind == Kind::ToHangul { self.looks_korean_in_context(k) } else { self.looks_english_in_context(k) };
        let mut i = prev.len() - prev.iter().rev().take_while(|k| fits(k)).count();
        // I want to 안녕: 영어를 두 단어 넘게 이어 친 뒤의 to 는 새 로 바꾸지 않음
        if kind == Kind::ToHangul && let Some(flow) = flow {
            while i < prev.len() && flow[i] >= 1 && self.plain_english(&lower_text(&prev[i])) { i += 1; }
        }
        if kind == Kind::ToEnglish {
            let mut korean = i > 0 || korean_before;
            // 내 computer, 제 steam: 앞 문맥이 없어도 so, wp 보다 내, 제 를 훨씬 많이 씀
            while i < prev.len() {
                let eng = english_text(&prev[i]);
                if !all_common(&hangul::compose(&prev[i])) || english_shift(&prev[i]) || self.sure_english.contains(&eng) || !(korean || eng == "so" || eng == "wp") { break; }
                i += 1;
                korean = true;
            }
        }
        prev.len() - i
    }

    /// 처음부터 끝까지 Shift 로 친 2~5글자 약자인지 (KBS, LG, SK, GDP). 쌍자음·ㅒㅖ 키가 섞이면 3글자부터, 그리고 한글로는 깨질 때만 (TO = 썌 는 아님).
    /// ㅇㅇ ㅁㅊ ㅋㅋㅠㅠ 같은 자모 놀이는 뺌.
    fn acronym(&self, keys: &[Stroke], lower: &str, syl: &[Syllable]) -> bool {
        // SV, EV: 첫 글쇠가 Shift 를 눌러도 한글이 그대로면(ㄴㅍ) 일부러 누른 것. 같은 글자(SS, GG)와 채팅 말(DW = ㅇㅈ, AC = ㅁㅊ)은 뺌
        let meant = plain_key(keys[0].key) && !one_letter(lower) && lower != "ac" && !CHAT_JAMO.contains(lower);
        let (n, listed, short) = (keys.len(), self.caps_acronyms.contains(lower), SHIFT_ACRONYMS.contains(lower));
        if n < 2 || n > 5 && !meant || only_one_jamo_kind(lower) && !meant && !short && !listed { return false; }
        if keys.iter().any(|k| !k.shift) { return false; }
        let changes = keys.iter().any(|k| changes_with_shift(k.key));
        let laugh = keys.iter().all(|k| b"zgbnm".contains(&k.key));
        let broken = syl.iter().any(|s| !s.complete);
        (!laugh || listed)
            && (!changes || meant && n >= 3 || lower == "ep" || lower == "sp" || broken && (n >= 3 || meant || short)
                || n >= 4 && self.is_english_word(lower) || n >= 3 && listed)
    }

    /// 대문자 약자 + 한글 (SNS가, TV를, ADHD증상을, A와)이면 앞은 영어, 뒤는 한글로 바꾼 결과. 한국어를 칠 때 첫 글자들만 Shift 로 치는 일은 없음
    fn caps_then_korean(&self, t: Typed) -> Option<Decision> {
        let Typed { keys, hangul_mode, eng, lower, han, .. } = t;
        let n = keys.iter().take_while(|k| k.shift).count();
        if n == 0 || keys.len() - n < 2 || self.is_english_word(lower) { return None; }
        let changes = keys[..n].iter().any(|k| changes_with_shift(k.key));
        let head = &lower[..n];
        let syl = hangul::compose(&keys[n..]);
        let rest = &*hangul::join(&syl);
        let head_syl = hangul::compose(&keys[..n]);
        let head_common = all_common(&head_syl);
        let meant = plain_key(keys[0].key) && !head_common;   // MB, SEGA. 써(TJ)·빠(QK) 처럼 Shift 를 덜 뗀 한국어는 뺌
        let allowed = !changes || match n {
            1 => matches!(rest, "를" | "의" | "가" | "와" | "에서"),
            2 => meant || SHIFT_ACRONYMS.contains(head),
            _ => head != "the" && (meant || self.is_english_word(head) || self.caps_acronyms.contains(head)) && !head_common,
        };
        if !allowed { return None; }
        let josa = JOSA.contains(rest);
        let ok = if n == 1 {
            // 한 글자(A와, D를, M창, X같은)는 한글로 치면 자모 하나 + 멀쩡한 한글로 보일 때만
            let pair = PAIRS.contains(&*cat(head, rest));
            let one_after = ONE_AFTER_LETTER.contains(rest);
            let score = self.english_score(lower);
            let limit = if self.korean.contains(rest) { 2.0 } else if syl.len() > 2 { 0.0 } else { -3.0 };
            let fits = if syl.len() == 1 { one_after } else { all_common(&syl) && score < limit };
            let loose = if hangul_mode || one_after { 2.0 } else { 0.0 };
            let ok = !(syl.len() > 1 && one_letter(rest)) && (josa || rest.starts_with('팝') && syl.len() <= 2 || pair || fits)
                && han == cat(&hangul::join(&head_syl), rest) && (CLEAR_JOSA.contains(rest) || score < loose);
            if ok && !josa && !pair && let Some(longer) = self.mixed_josa(t, false) { return Some(longer); }   // Hah라고 를 H모라고 로 나누지 않음
            ok
        } else {
            josa || if syl.len() == 1 {
                // PC방, VIP석, AB형, LED등
                "방석용팝".contains(rest) || all_common(&syl) && (hangul_mode || !changes && !one_letter(head) || SHIFT_ACRONYMS.contains(head) || self.mixers.contains(head))
            } else {
                all_common(&syl) && !self.is_english_word(&lower[n..]) && self.english_score(&lower[n..]) < 0.0
            }
        };
        ok.then(|| t.split(&cat(&eng[..n], rest)))
    }

    /// 한글 뒤에 붙여 친 영어 약자 (케이블TV에서, 고전RPG, 매미OO, 게임cg로)이면 그 부분만 영어로 둔 결과. 소문자는 흔한 약자(mixers)만
    fn korean_then_acronym(&self, t: Typed) -> Option<Decision> {
        let Typed { keys, hangul_mode, eng, lower, .. } = t;
        let limit = if hangul_mode { 2.0 } else { -3.0 };
        for i in 2..keys.len() - 1 {
            let mut j = i + keys[i..].iter().take_while(|k| k.shift).count();
            let caps = j - i >= 2 && !keys[i - 1].shift;
            if caps {
                let mid = &lower[i..j];
                let one = one_letter(mid);
                let listed = if one { mid.starts_with('o') || mid == "xx" } else if j - i == 2 { matches!(mid, "tv" | "pc" | "pd" | "ps") } else { self.caps_acronyms.contains(mid) || self.sure_english.contains(mid) };
                if !listed && (one || !plain_key(keys[i].key) || hangul::compose(&keys[i..j]).iter().any(|s| s.complete)) { return None; }   // 뭐해? 를 치다 Shift 를 일찍 누른 것(anjGO)은 뺌
            } else {
                if keys[i].shift || self.english_score(lower) > limit { continue; }
                j = keys.len().min(i + 5);
                while j > i + 1 && !self.mixers.contains(&lower[i..j]) { j -= 1; }
                // 만들다니ㅎ(lg), 도쿄ㅔㅇ(pd), 안ㄹ을(sf) 은 웃음이나 오타일 때가 더 많고, 끝의 ㅅㅍ 은 스포라는 채팅 말
                if j <= i + 1 || matches!(&lower[i..j], "lg" | "pd" | "sf") || j == keys.len() && lower.ends_with("tv") { continue; }
            }
            let (before, after) = (hangul::compose(&keys[..i]), hangul::compose(&keys[j..]));
            if !all_common(&before) || !all_common(&after) || !hangul_mode && (before.len() < 2 || self.english_score(&lower[..i]) > 0.0) {
                if caps { return None; }
                continue;
            }
            return Some(t.split(&[&hangul::join(&before), &eng[i..j], &hangul::join(&after)].concat()));
        }
        None
    }

    /// 앞에 친 것까지 본 판단. prev: 띄어쓰기로 이어진 바로 앞의 안 바뀐 단어, after_digit: 숫자 바로 뒤에 붙여 친 말
    pub fn decide_after(&self, prev: Option<&[Stroke]>, after_digit: bool, keys: &[Stroke], hangul_mode: bool, segs: Option<&[usize]>) -> Decision {
        if keys.is_empty() { return Decision::none(); }
        let lower = &*lower_text(keys);
        if after_digit && !self.ignored(lower) {
            if UNITS.contains(lower) || keys.len() == 1 && keys[0].shift && plain_key(keys[0].key) {   // 3D, 2L, 29th (29소 가 아니라), 16gb (16휴 가 아니라)
                return hangul_mode.then(|| self.flip(keys, true, segs)).flatten().unwrap_or_else(Decision::none);
            }
            let syl = if hangul_mode { hangul::compose_segs(keys, segs) } else { hangul::compose(keys) };
            let han = &*hangul::join(&syl);
            let t = Typed { keys, hangul_mode, eng: &english_text(keys), lower, han, shown: if hangul_mode { syl.len() } else { keys.len() } };
            if !han.starts_with("유로") && let Some(unit) = self.mixed_josa(t, true) { return unit; }   // 16gb로
            // 3층(cmd), 3층에, 2패(vo), 1무(an), 3부(qn), 1랭(fod), 10에(dp)
            if !hangul_mode && (lower.starts_with("cmd") && all_common(&syl) || AFTER_DIGIT.contains(lower)) { return self.flip(keys, false, None).unwrap_or_else(Decision::none); }
        }
        if !hangul_mode && let Some(prev) = prev
            && (prev.len() >= 3 || english_text(prev) == "a") && ENGLISH_AFTER_ENGLISH.contains(lower) && !self.force_hangul.contains(lower)
            && self.is_english_word(&lower_text(prev)) && !self.looks_korean_in_context(prev) { return Decision::none(); }
        self.decide(keys, hangul_mode, segs)
    }

    /// 찍힌 그대로도 말이 되는 단어인지 (해 = go). 문장부호 건너 앞 단어를 같이 바꿀 때는 이런 말을 안 건드림 (밥 해. Hello)
    pub fn ambiguous(&self, keys: &[Stroke], hangul_mode: bool) -> bool {
        if hangul_mode { all_common(&hangul::compose(keys)) } else { self.is_english_word(&lower_text(keys)) }
    }

    /// 앞말과 상관없이 영어로 보는 흔한 단어. so·wp 는 내·제 를 훨씬 많이 써서 뺌
    fn plain_english(&self, lower: &str) -> bool {
        lower != "so" && lower != "wp" && self.english.contains(lower) && !self.more_english.contains(lower) && !self.no_suffix.contains(lower)
    }

    /// 안 바뀌고 끝난 단어의 언어. 1: 영어, -1: 한국어, 0: 어느 쪽인지 모름 (오타, to = 새)
    pub fn language_of(&self, keys: &[Stroke], hangul_mode: bool) -> i32 {
        let syl = hangul::compose(keys);
        if hangul_mode { return if all_common(&syl) { -1 } else { 0 }; }
        let lower = &*lower_text(keys);
        (lower == "a" || lower == "i" || lower.len() > 1 && self.is_english_word(lower) && !self.korean.contains(&hangul::join(&syl))) as i32
    }

    /// 문장 흐름: 같은 언어로 이어 친 단어 수. 영어면 +, 한국어면 -
    pub fn next_flow(flow: i32, language: i32) -> i32 {
        match language { 0 => flow, 1.. => flow.max(0) + 1, _ => flow.min(0) - 1 }
    }

    /// 문장 흐름까지 본 판단: 앞에서 치던 언어로 친 오타일 수 있으면 바꾸지 않음 (I think fo → 래, 나는 ㅡㄱ는 → mr는)
    pub fn in_flow(&self, d: Decision, keys: &[Stroke], hangul_mode: bool, flow: i32) -> Decision {
        if hangul_mode && flow < 0 && keys.len() == 1 && d.kind == Kind::ToEnglish { return d.keep_hangul(); }   // 비타민 C 먹어
        if d.is_none() || d.forced || self.level == 2 { return d; }
        let conv = &*d.converted;
        let mut keep = false;
        if hangul_mode && flow < 0 {
            let n = if d.mixed { conv.bytes().take_while(u8::is_ascii).count() } else { 0 };
            let (head, low) = (&conv[..n], &*conv[..n].to_lowercase());
            // no라고, hi는 은 바꿈. CG가 처럼 대문자로 친 것은 오타가 아님
            keep = n == 2 && head.bytes().any(|c| c.is_ascii_lowercase()) && !TWO_LETTERS.contains(low) && !self.mixers.contains(low) && (low == "mr" || !self.plain_english(low));
        } else if !hangul_mode && flow > 0 {
            let syl = hangul::compose(keys);
            let lower = &*lower_text(keys);
            if d.mixed {
                let mut rest = conv.chars();
                rest.next();
                let rest = rest.as_str();
                // Seh(She) → S도. Vitamin C를 은 바꿈
                keep = rest.starts_with(|c| c >= '가') && !(keys[0].shift && PAIRS.contains(&*conv.to_lowercase())) && !CLEAR_JOSA.contains(rest);
            } else if syl.len() == 1 {
                keep = !TOP_SYLLABLES.contains(conv) && (flow >= 2 || !COMMON_SYLLABLES.contains(conv));
            } else {
                let chat = one_letter(lower) || chat_core(keys, lower).is_some();   // ㅋㅋㅋㅋ, 내가ㅋㅋㅋ
                let limit = if flow >= 2 { 0.0 } else { 3.0 };
                keep = !chat && !self.korean.contains(conv) && !(korean_shift(keys) && all_common(&syl)) && self.english_score(lower) > limit;
            }
        }
        if keep { Decision::none() } else { d }
    }

    /// 꾸밈을 뗀 알맹이가 한국어인지, 그리고 그 글 전체 (받침으로 붙은 내갘ㅋㅋ 가 아니라 내가ㅋㅋㅋ)
    fn korean_core(&self, keys: &[Stroke], lower: &str, from: usize, to: usize) -> (bool, String) {
        let syl = hangul::compose(&keys[from..to]);
        let main = hangul::join(&syl);
        let text = [&hangul::join(&hangul::compose(&keys[..from])), &main, &hangul::join(&hangul::compose(&keys[to..]))].map(String::as_str).concat();
        // 한 글자(하ㅠㅠ)는 ㅋㅋ·ㅠㅠ 거나 세 번 이상일 때만 (robb, cunn 같은 이름)
        let enough = syl.len() > 1 || from.max(keys.len() - to) >= 3 || lower.starts_with("zz") || lower.ends_with("zz");
        let limit = if lower.ends_with("mm") { 0.0 } else { ENGLISH_KEEP };
        (all_common(&syl) && (self.korean.contains(&main) || enough && self.english_score(&lower[from..to]) < limit), text)
    }

    /// 늘여 쓴 영어의 원래 단어 (yesss → yes, helloooo → hello, sooon → 아님)
    fn unstretched<'a>(&self, lower: &'a str) -> Option<&'a str> {
        let run = run_at_end(lower);
        let rest = lower.len() - run;
        if run < 3 || rest < 1 { return None; }
        let (one, two) = (&lower[..rest + 1], &lower[..rest + 2]);
        if matches!(one, "ah" | "eh" | "oh" | "uh" | "um" | "em" | "hm") { return Some(one); }   // ahhhh
        [one, two].into_iter().find(|w| self.is_english_word(w))
    }

    /// 한글 상태에서 친 영어 줄임말 (애ㅜ'ㅅ = don't, ㅑ'ㅡ = I'm)이면 바꾼 결과. head: ' 앞, rest: ' 뒤
    pub fn contraction(&self, head: &[Stroke], head_segs: Option<&[usize]>, rest: &[Stroke], rest_segs: Option<&[usize]>) -> Option<Decision> {
        if head.is_empty() || rest.is_empty() || any_caps(head) || any_caps(rest) { return None; }   // 한글 모드 + Caps Lock 이면 화면 글자를 알 수 없음
        let (h, r) = (&*lower_text(head), &*lower_text(rest));
        let ok = if r == "s" { head.len() >= 2 && (self.is_english_word(h) || self.decide(head, true, head_segs).kind == Kind::ToEnglish) }
                 else { SHORT_FORMS.get(r).is_some_and(|heads| heads.contains(h)) };
        let key = cat(h, r);
        if !ok || self.ignored(&key) { return None; }
        let (a, b) = (hangul::compose_segs(head, head_segs), hangul::compose_segs(rest, rest_segs));
        let converted = format!("{}'{}", english_text(head), english_text(rest));
        Some(Decision::new(Kind::ToEnglish, &converted, &format!("{}'{}", hangul::join(&a), hangul::join(&b)), a.len() + 1 + b.len(), &key))
    }

    /// 선택한 글 변환 → (결과, 한글로 바꿨는지). 한글과 영문이 섞여 있으면 잘못 친 조각만 골라 바꾸고 (dkssud 하세요 → 안녕 하세요),
    /// 골라낼 것이 없으면 영문 조각을 모두 한글로 바꿈 (스크린tit을 → 스크린샷을). 한 가지 글자뿐이면 통째로 반대로.
    pub fn convert_selection(&self, s: &str) -> (String, bool) {
        let whole = hangul::convert_text(s);
        if whole.1 || !s.contains(|c: char| c.is_ascii_alphabetic()) { return whole; }
        // 조각: 영문(1), 한글(2), 그 밖(0)
        let class = |c: char| if c.is_ascii_alphabetic() { 1 } else if hangul::is_hangul_char(c) { 2 } else { 0 };
        let mut runs: Vec<(i32, String)> = Vec::new();
        for c in s.chars() {
            match runs.last_mut() { Some((k, t)) if *k == class(c) => t.push(c), _ => runs.push((class(c), c.into())) }
        }
        let (mut found, mut last, mut out, mut digit) = (false, true, String::new(), false);
        for (k, t) in &runs {
            if *k == 0 { out.push_str(t); digit = t.ends_with(|c: char| c.is_ascii_digit() || ('０'..='９').contains(&c)); continue; }
            let latin = *k == 1;
            let keys = if latin { strokes(t) } else { strokes(&hangul::convert_text(t).0) };
            let d = self.decide_after(None, digit, &keys, !latin, None);
            digit = false;
            if d.is_none() { out.push_str(t); continue; }
            found = true;
            last = d.kind == Kind::ToHangul;
            out.push_str(&d.converted);
        }
        if !found { out = runs.iter().map(|(k, t)| if *k == 1 { hangul::convert_text(t).0 } else { t.clone() }).collect(); }
        (out, last)
    }

    /// 판단 없이 반대 모드로 바꾼 결과 ("지금 바로 변환" 단축키용). segs: 한글 상태에서 화면에 보이는 글자 조각 (Backspace 로 생긴 확정 경계)
    pub fn flip(&self, keys: &[Stroke], hangul_mode: bool, segs: Option<&[usize]>) -> Option<Decision> {
        if keys.is_empty() || hangul_mode && any_caps(keys) { return None; }   // 한글 모드 + Caps Lock 이면 화면 글자를 알 수 없음
        let (eng, lower) = (english_text(keys), lower_text(keys));
        let syl = if hangul_mode { hangul::compose_segs(keys, segs) } else { hangul::compose(keys) };
        let han = hangul::join(&syl);
        let d = if hangul_mode { Decision::new(Kind::ToEnglish, &eng, &han, syl.len(), &lower) } else { Decision::new(Kind::ToHangul, &han, &eng, keys.len(), &lower) };
        Some(Decision { forced: true, ..d })
    }

    /// 영어+숫자 뒤에 이어 친 말(gpt4라고, win11에서)을 한글로 바꿔도 되는지. 비밀번호·코드(a1b)가 바뀌지 않게 조사만
    pub fn after_code(s: &str) -> bool { CLEAR_JOSA.contains(s) || quote(s) || matches!(s, "도" | "로" | "으로" | "만") }

    /// 영문으로 친 '영어+숫자' 뒤에 이어 친 말(gpt4라고, a4용지). 조사이거나 두 글자 넘는 한국어 낱말일 때만 바꿈
    pub fn decide_after_code(&self, keys: &[Stroke]) -> Decision {
        let d = self.decide(keys, false, None);
        let ok = d.kind == Kind::ToHangul
            && (Self::after_code(&d.converted) || !d.mixed && d.converted.chars().count() > 1 && (self.korean.contains(&d.converted) || self.english_score(&d.keys) < -5.0));
        if ok { d } else { Decision::none() }
    }

    /// 한글 상태에서 숫자 바로 앞에 친 깨진 글자가 영어인지 (ㅁ4 = a4, ㄴ24 = s24, ㅔㄴ4 = ps4, ㅎㅅㅁ5 = gta5). ㅡ0ㅡ 표정과 ㅅ1발 ㅁ1친 ㅂ2 같은 말은 아님
    fn code_head(&self, keys: &[Stroke], syl: &[Syllable], lower: &str, tail: &str, next: &str) -> bool {
        if !tail.starts_with(|c: char| ('1'..='9').contains(&c)) || syl.iter().any(|s| s.complete) { return false; }
        if one_letter(lower) && keys.len() > 1 || CHAT_JAMO.contains(lower) { return false; }   // ㅋㅋ2, ㄹㅇ21세기
        if keys.len() > 1 {
            return self.is_english_word(lower) || self.caps_acronyms.contains(lower) || UNITS.contains(lower) || !only_consonants(syl) && has_consonant_key(lower);
        }
        let (key, shift) = (keys[0].key, keys[0].shift);
        if !shift && LAUGH_JAMO.contains(syl[0].ch) { return false; }
        let josa = JOSA.contains(next);
        if !shift && b"qwt".contains(&key) { return josa; }   // ㅅ8, ㅂ2
        josa || !tail.starts_with('1') || !b"qwta".contains(&key) || next.is_empty() && tail != "18"
    }

    /// 영문 상태에서 숫자 앞에 친 말이 한국어일 수 있는지. 혼자서는 안 바꾸는 말(제1회 의 제 = wp)도 포함
    pub fn korean_head(&self, keys: &[Stroke]) -> bool {
        !self.decide(keys, false, None).is_none() || !self.plain_english(&lower_text(keys)) && self.looks_korean_in_context(keys)
    }

    /// 숫자를 끼고 붙여 친 말(시즌2의, 별5개, a4용지, ps4로)의 판단. 마지막 조각 뒤의 숫자는 결과에 안 넣음.
    /// 영문 상태에서는 모든 조각이 한국어(또는 숫자 뒤의 단위)일 때만 바꿈
    pub fn decide_pieces(&self, pieces: &[Piece], hangul_mode: bool) -> Decision {
        let (mut conv, mut orig, mut key, mut shown) = (String::new(), String::new(), String::new(), 0);
        let (mut changed, mut korean, mut mixed) = (false, false, false);
        for (i, p) in pieces.iter().enumerate() {
            if p.keys.is_empty() || any_caps(&p.keys) { return Decision::none(); }
            let last = i == pieces.len() - 1;
            let before = i.checked_sub(1).map(|b| &pieces[b]);
            let after_digit = before.is_some_and(|b| b.tail.ends_with(|c: char| c.is_ascii_digit()));
            let syl = if hangul_mode { hangul::compose_segs(&p.keys, p.segs.as_deref()) } else { hangul::compose(&p.keys) };
            let (eng, lower, han) = (english_text(&p.keys), &*lower_text(&p.keys), hangul::join(&syl));
            let d = self.decide_after(None, after_digit, &p.keys, hangul_mode, p.segs.as_deref());
            let text;
            if hangul_mode {
                let next = if last { Vec::new() } else { hangul::compose_segs(&pieces[i + 1].keys, pieces[i + 1].segs.as_deref()) };
                // 한국어 뒤에서는 단위나 확실한 영어만 (별5개ㅋ → roz, 쳇ㅡ3ㅡ → m 방지)
                let english = d.kind == Kind::ToEnglish
                    && (changed || self.sure_english.contains(lower) || before.is_none_or(|b| UNITS.contains(lower) && b.keys.last().map(|k| k.key) != Some(p.keys[0].key)));
                if before.is_none() && all_common(&next) && self.code_head(&p.keys, &syl, lower, &p.tail, &hangul::join(&next)) { text = eng.clone(); changed = true; korean = true; }
                else if d.kind == Kind::ToHangul || english { korean |= !english; text = d.converted; changed = true; }
                else { text = han.clone(); korean = true; }
            }
            else if !d.is_none() { mixed |= d.mixed; text = d.converted; changed = true; }
            else if after_digit && UNITS.contains(lower) { text = eng.clone(); mixed = true; }   // 용량16gb
            else if before.is_some() && self.looks_korean_in_context(&p.keys) || before.is_none() && self.korean_head(&p.keys) { text = han.clone(); }
            else { return Decision::none(); }
            let tail = if last { "" } else { &*p.tail };
            conv += &cat(&text, tail);
            orig += &cat(if hangul_mode { &han } else { &eng }, tail);
            key += &cat(lower, if last && pieces.len() > 1 { "" } else { &p.tail });
            shown += tail.len() + if hangul_mode { syl.len() } else { p.keys.len() };
        }
        if !changed || self.ignored(&key) { return Decision::none(); }
        let kind = if !hangul_mode || korean { Kind::ToHangul } else { Kind::ToEnglish };
        Decision { mixed: mixed || hangul_mode && korean, same_mode: hangul_mode && korean, ..Decision::new(kind, &conv, &orig, shown, &key) }
    }

    /// strong_josa 앞의 말이 영어인지. 목록에 없는 말(snich라고)과 드문 단어(loading라고)도 봄
    fn english_head(&self, head: &[Stroke], p: &str, syl: &[Syllable], josa: &str, hangul_mode: bool, lower: &str) -> bool {
        let quoted = josa.starts_with('라');
        if quoted && p.ends_with("dl") { return false; }   // appledl + 라고 가 아니라 apple + 이라고
        // 라고·라는 은 받침 뒤에 안 붙음(이라고) → 랙라고 는 for라고. ㄹ 은 말라고·달라고 가 있어서 뺌
        let f = syl.last().map_or(0, final_of);
        let caps = head.iter().all(|k| k.shift);
        let known = self.is_english_word(p);
        if quoted && f != 0 && f != 8 && (caps || known) { return true; }   // SKT라고 (났라고)
        if all_common(syl) {   // work라고 (재가라고)
            let listed = if hangul_mode { self.sure_english.contains(p) } else { self.plain_english(p) };
            return p.len() >= 4 && listed && !self.korean.contains(&hangul::join(syl));
        }
        // 목록에 없는 말은 긴 조사부터: Maga이라는 을 Magadlfk는 으로 자르지 않게
        if !known && (2..head.len()).any(|i| {
            let longer = cat(&hangul::join(&hangul::compose(&head[i..])), josa);
            JOSA.contains(&*longer) || TAILS.contains(&longer) || quote(&longer)
        }) { return false; }
        // 통째로도 영어로 바뀔 말이면(brexitrk) 나누는 쪽이 나음
        if hangul_mode { return (known || self.english_score(p) > 5.0 || self.english_score(lower) > 2.0) && self.decide(head, true, None).kind == Kind::ToEnglish; }
        known || caps || looks_english(p) && self.english_score(p) > 0.0
    }

    /// 영어 뒤에 붙을 수 있는 말이면 명사 부분(하다·조사면 ""): 하다·조사(TAILS), 또는 명사와 그 뒤의 조사 (파일, 파일을)
    fn tail_noun<'a>(&self, head: &str, s: &'a str) -> Option<&'a str> {
        if TAILS.contains(s) { return Some(""); }
        let ends: Vec<usize> = s.char_indices().map(|(i, c)| i + c.len_utf8()).take(5).collect();
        ends.iter().rev().map(|&e| s.split_at(e)).find(|(noun, rest)| {
            (self.nouns.contains(*noun) || PAIRS.contains(&*cat(head, noun))) && (rest.is_empty() || JOSA.contains(rest) || TAILS.contains(*rest))
        }).map(|(noun, _)| noun)
    }

    /// '영어 단어 + 조사' 로 나눠 볼 수 있으면 앞은 영어, 뒤는 한글로 바꾼 결과 (airk → ai가, 한글 상태의 먀가 → ai가).
    /// 앞부분은 영어 단어 목록(또는 사용자가 예외로 둔 단어)에 있어야 하고, 한국어로도 말이 되는 경우(sork = 내가, tofh = 새로)는 한국어를 우선.
    /// unit: 숫자 바로 뒤에 친 말이라 앞부분을 단위로만 봄 (16gb로)
    fn mixed_josa(&self, t: Typed, unit: bool) -> Option<Decision> {
        let Typed { keys, hangul_mode, eng, lower, han, .. } = t;
        if !unit && (self.korean.contains(han) || JOSA.contains(han)) { return None; }   // 통째로 조사인 말(으로=dm+로, 에는, 보다)은 안 나눔
        let whole_common = all_common(&hangul::compose(keys));
        // 첫 글자가 쌍자음이고 전부 멀쩡한 한글이면 한국어 (쏟는 → The는 이던 문제)
        let korean = keys.len() > 1 && keys[0].shift && b"qwert".contains(&keys[0].key) && eng.as_bytes()[1].is_ascii_lowercase() && whole_common;
        let whole_score = self.english_score(lower);
        let (whole_word, mixer_limit) = (self.is_english_word(lower), if hangul_mode { 4.0 } else { -3.0 });
        for split in (1..keys.len()).rev().take(24) {
            let tsyl = hangul::compose(&keys[split..]);
            if tsyl.iter().any(|s| !s.complete) { continue; }
            let josa = &*hangul::join(&tsyl);
            let one = tsyl.len() == 1;
            let (head, p, shown_head) = (&keys[..split], &lower[..split], &eng[..split]);
            if josa == "로" && p.ends_with("dm") { continue; }   // m으로 를 mdm로 로 나누지 않음
            let plain = JOSA.contains(josa);
            let tail_common = all_common(&tsyl);
            let hsyl = hangul::compose(head);
            let head_common = all_common(&hsyl);
            let word = self.is_english_word(p);
            // 3d영화, sf영화. 영문 상태에서는 vrey(very) 같은 영어 오타를 vr됴 로 나누지 않게 한국어다울 때만
            let listed = if unit { UNITS.contains(p) } else { self.mixers.contains(p) };
            let mixer = listed && whole_score < mixer_limit && !(p.len() == 2 && eng.bytes().all(|c| c.is_ascii_uppercase())) && !whole_word && tail_common && !head_common && josa != "어";   // tv어 는 싶어 의 오타
            // 조사까지 붙였을 때 영어다움이 떨어지는 정도. 안 떨어지면 통째로 이름이나 드문 말 (wikileaks = wikile만, minsk = min나)
            let drop = self.english_score(p) - whole_score;
            let whole = !hangul_mode && drop < if word { 0.0 } else { 4.0 };
            let mut strong = !unit && split > 1 && strong_josa(josa) && !(whole && one) && tail_common;
            // 목록에 없는 말 + 가 이 에 도 로: 조사까지 붙이면 영어다움이 뚝 떨어질 때 (brexitrk = brexit가)
            if !strong && !unit && plain && split >= 4 && one && "가이에도로".contains(josa) && !word && tail_common { strong = drop > if hangul_mode { 2.0 } else { 4.0 }; }
            let circle = circles(shown_head) && tail_common;   // OOO기, OO는
            if korean && !strong { continue; }
            let noun = if circle || plain || mixer || strong { "" } else if let Some(n) = self.tail_noun(p, josa) { n } else { continue };

            let mut known = circle || mixer || !noun.is_empty() && PAIRS.contains(&*cat(p, noun)) || unit && UNITS.contains(p);
            if !known && (unit || split < 2) { continue; }   // 영어는 2글자 이상
            // sns(눈)·aos(맨) 는 한글과 겹쳐서 단어 목록에 없음: 받침에 안 맞는 조사(맨를, 눈라고)면 영어. 눈가·센가·친가 는 있는 말
            if CLASHING.contains(p) && (plain && (keys[0].shift && plain_key(keys[0].key) || wrong_josa(&hsyl, josa) && !matches!(han, "눈가" | "센가" | "친가")) || josa.starts_with('라') && quote(josa)) { known = true; }
            if !one && !head_common && self.joined(p) { known = true; }   // wutheringwaves하지마. 밋밋했지만(alt+alt+got)은 한국어
            // 대문자가 뒤쪽에만 있으면 영어가 아니라 쌍받침을 친 한국어 (쳤다 = cuTek → cuT다, 했을 = goTdmf → goT을 이던 문제)
            if odd_case(shown_head) && split < 5 && !english_shift(head) { continue; }   // iPhone은, GitHub에 는 나눔
            if !known && !(strong && self.english_head(head, p, &hsyl, josa, hangul_mode, lower)) {
                if korean { continue; }
                // 다(ek)·요(dy)·야(di)·나(sk) 는 이름 끝과 겹쳐서 드문 단어 뒤에서는 안 나눔 (dalek, mundy, fendi)
                let more = self.more_english.contains(p) && plain && (whole && one || p.len() < 5 && (whole_common || one && !"은는이가을를에의와과도로만".contains(josa)));
                if (!word || more) && !self.ignored(p) { continue; }
                let sure = self.sure_english.contains(p);
                // 하다·명사 꼬리는 앞부분이 한글로 깨지거나 확실한 영어일 때만 (행해 = god해, 약하고 = dir하고 로 안 나눔)
                if !plain && head_common && !sure { continue; }
                if josa == "해" && !hangul_mode && split < 4 { continue; }   // fargo, ringo
                // 두 글자 영어는 한국어 오타와 헷갈림 (ㅡㄱ들 = 그들, ㅁㅅ해 = 못해) → 한글 상태에서는 두 글자 이상 낱말(ui버튼)만
                if hangul_mode && !plain && noun.chars().count() < 2 && split == 2 && !TWO_LETTERS.contains(p) { continue; }   // ㅁ라해(afk해) = 말해
                // 한글 상태에서 통째로 멀쩡한 글자면 짧은 약자(ai, api)나 확실한 영어만 나눔 (리마는 → flak는, 무민은 → anals은 이던 문제)
                if hangul_mode && p.len() > 3 && !sure && whole_common { continue; }
                if self.korean.contains(&hangul::join(&hsyl)) && !(split > 2 && sure && plain && wrong_josa(&hsyl, josa)) { continue; }   // so=내, go=해, to=새 → 내가 · 해는 · 새로
            }
            return Some(t.split(&cat(shown_head, josa)));
        }
        None
    }

    /// segs: 한글 상태에서 화면에 보이는 글자 조각 (Backspace 로 생긴 확정 경계)
    pub fn decide(&self, keys: &[Stroke], hangul_mode: bool, segs: Option<&[usize]>) -> Decision {
        let none = Decision::none;
        if keys.is_empty() { return none(); }
        if !hangul_mode && keys[0].caps && !keys[keys.len() - 1].caps {
            // Caps Lock 으로 친 영어 뒤에 끄고 이어 친 한국어 (NASA라고): 화면 글자가 같은 Shift 로 바꿔서 봄
            let shifted: Vec<Stroke> = keys.iter().map(|k| Stroke::from_char(k.english_char())).collect();
            let c = self.decide(&shifted, false, None);
            return if c.mixed { c } else { none() };
        }
        if any_caps(keys) { return none(); }

        let (eng, lower) = (&*english_text(keys), &*lower_text(keys));
        if self.ignored(lower) { return none(); }

        let syl = if hangul_mode { hangul::compose_segs(keys, segs) } else { hangul::compose(keys) };
        let han = &*hangul::join(&syl);
        let to_hangul = |han: &str| Decision::new(Kind::ToHangul, han, eng, keys.len(), lower);
        let to_english = || Decision::new(Kind::ToEnglish, eng, han, syl.len(), lower);

        // 사용자가 지정한 "항상 바꿀 단어"는 판단 규칙보다 우선
        if !hangul_mode && self.force_hangul.contains(lower) { return Decision { forced: true, ..to_hangul(han) }; }
        if hangul_mode && self.force_english.contains(lower) { return Decision { forced: true, ..to_english() }; }

        // 대문자 한 글자 (K, I, 비타민 C). 시프트를 눌러도 한글이 같은 글쇠라 한국어면 누를 이유가 없음. ㅋ ㅎ ㅠ ㅜ 는 채팅에서 혼자 써서 뺌
        // OO, OOO (이름·욕을 가린 동그라미): ㅒㅒ 라는 한국어는 없음
        if circles(eng) { return if hangul_mode { to_english().keep_hangul() } else { none() }; }
        let normal = self.level > 0;
        if hangul_mode && normal && keys.len() == 1 && keys[0].shift && !b"qwertopzgbn".contains(&keys[0].key) { return to_english(); }
        if keys.len() < if normal { 2 } else { 3 } { return none(); }

        let t = Typed { keys, hangul_mode, eng, lower, han, shown: if hangul_mode { syl.len() } else { keys.len() } };
        let dict = self.is_english_word(lower);
        let common = all_common(&syl);
        if normal {
            if let Some(d) = self.caps_then_korean(t) { return d; }
            if keys.len() > 3 && !common && !dict && let Some(d) = self.korean_then_acronym(t) { return d; }
        }
        let score = self.english_score(lower);

        if !hangul_mode {
            if self.terminal && COMMANDS.contains(lower) { return none(); }
            // 영문 상태에서 친 글자 -> 한글로 바꿀지
            // Shift 를 잘못 눌러도(QLdir) 쌍자음이 없는 키(L=ㅣ 등)는 한글이 똑같으므로 그대로 판단 → 삐약
            let korean_shift = korean_shift(keys) && common;
            if !korean_shift && (self.typed_english(lower, han) || self.unstretched(lower).is_some() || self.level < 2 && (self.acronym(keys, lower, &syl) || capital_one(keys, &syl))) { return none(); }
            let mixed = self.mixed_josa(t, false);
            if korean_shift && syl.len() > 1 { return mixed.unwrap_or_else(|| to_hangul(han)); }
            // ㅋㅋㅋㅋ ㅠㅠㅠ 만 친 경우: 영어로는 안 쓰는 길이만 (zzz, ggg 는 그대로)
            let least = match keys[0].key { b'b' => 3, b'z' | b'g' | b'n' => 4, _ => usize::MAX };
            if one_letter(lower) && keys.len() >= least { return to_hangul(han); }
            let mut text = han.to_string();
            if normal && let Some((from, to)) = chat_core(keys, lower) {
                let mut core = self.korean_core(keys, lower, from, to);
                if !core.0 && from >= 3 { core = self.korean_core(keys, lower, from - 1, to); }   // ㅎㅎ해요 처럼 웃음과 첫소리가 같은 말
                text = core.1;   // 알맹이가 한국어가 아니어도 아래 판단은 이 표기로 함 (원본과 같음)
                if core.0 { return to_hangul(&text); }
            }
            if mixed.is_some() { return mixed.unwrap(); }
            if !self.is_valid_korean(&syl) || self.not_korean.contains(lower) { return none(); }
            let keep = if english_shift(keys) { CAPITAL_KEEP } else { ENGLISH_KEEP };
            if self.level < 2 && !self.korean.contains(&text) && score > keep { return none(); }   // 목록에 없는 이름·신조어 (shanti = 노무샤)
            return to_hangul(&text);
        }

        // 한글 상태에서 친 글자 -> 영문으로 바꿀지
        if normal && keys[0].shift && !dict && let Some(d) = self.mixed_josa(t, false) { return d; }   // Mary가
        let looks = looks_english(lower);
        let korean_word = self.korean.contains(han);
        let meant_shift = english_shift(keys) && !only_one_jamo_kind(lower);
        if normal && self.acronym(keys, lower, &syl) || meant_shift && (dict || normal && !korean_word && looks && score > CAPITAL_KEEP) { return to_english(); }
        if korean_word { return none(); }
        let last = eng.len() - 1;
        // Then = 쏘두, Work = 째가: 대문자로 시작하는 흔한 영어이고 한국어 낱말은 아님
        if normal && keys.len() >= 4 && keys[0].shift && eng[1..] == lower[1..] && self.plain_english(lower) { return to_english(); }
        // ㅠㅠ모두, 좀ㅎㅎ, 진짜ㅏㅏㅏ: 꾸밈을 떼면 멀쩡한 한국어
        if !dict && korean_chat(keys, lower) { return none(); }
        // yesss, noooo: 늘여 쓴 영어 단어
        if normal && let Some(plain) = self.unstretched(lower) && !all_common(&hangul::compose(&keys[..plain.len()])) { return to_english(); }
        let complete = syl.iter().all(|s| s.complete);
        // 마지막 글자만 Shift 이고 글자는 완성됨 (햬 = gO, 냬 = sO): 영어를 그렇게 쓰지 않으니 한국어 오타
        if keys[last].shift && eng[..last] == lower[..last] && complete { return none(); }
        // 해ㅠ, 내ㅜ, ㅇㅁㅇ. 얘ㅜ(dOn)·걔ㅠ(rOb) 처럼 중간의 쌍자음·ㅒㅖ 키만 Shift 로 친 것도 한국어
        if HANGUL_KEEP.contains(eng) || syl.len() == 2 && syl[0].complete && "ㅠㅜㅡ".contains(syl[1].ch) && korean_shift(keys) { return none(); }
        if self.is_shift_slip_typo(keys, segs) { return none(); }   // 떄문, 뺴고, 썌 처럼 Shift 를 덜 뗀 한국어 오타
        if !dict && let Some(d) = self.mixed_josa(t, false) { return d; }   // week → we다 방지
        let sure = self.sure_english.contains(lower);
        if common && !sure { return none(); }
        let typing = Self::maybe_typing_korean(keys, segs);
        if typing && odd_case(eng) { return none(); }   // 했ㅇ(goTd), 했ㄴ(goTs)
        // ㅋㅋ, ㅇㅇ, ㅠㅠ 같은 자음/모음 놀이 보호. 사전 단어는 한글 쪽에 자음과 모음이 섞여 있으면 허용 (html=ㅗ싀, thx=솥, btw=ㅠㅅㅈ)
        if !has_vowel(lower) && (!dict || only_one_jamo_kind(lower)) && !sure { return none(); }
        if dict { return to_english(); }

        // 깨진 글자가 있고 철자가 영어에 가까우면 영어로 봄 (누ㅑ초 = snich): 신중은 사전 단어만, 보통·적극은 3글자 이상 (적극이 더 낮은 기준).
        // 기준을 낮출수록 드문 이름을 더 살리고 한국어 오타(안ㅕㅇ, 그래ㅛㅇ)를 더 바꿈 (지금 오타의 2%)
        // 모든 글자가 완성된 한글이면(드문 글자가 섞여도) 사전 단어일 때만: 딮기 · 롤챔스 같은 신조어·줄임말을 영어로 바꾸지 않음 (딮기 → elvrl)
        if !normal || complete || keys.len() < 3 || !looks { return none(); }
        let readable = !typing && has_consonant_key(lower) && !only_consonants(&syl);   // 빈ㄷ, 당ㅅ 은 치는 중이거나 한글 오타. 모음만 친 것(ㅗㅜㅑ)은 한국어 채팅
        // 멀쩡한 글자가 하나도 없으면(ㄹㄷㅇㄷㄱㄷㄱ = federer, ㅑㅙㅔ = ihop) 짧거나 점수가 낮아도 영어
        let all_invalid = syl.iter().all(|s| !s.complete || !hangul::is_common_or_chat(s.ch));
        let need = if all_invalid { 0.0 } else if self.level == 1 { 2.0 } else { 1.0 };
        // Aiyah = 먀ㅛ모: 첫 글자를 대문자로 친 깨진 말
        if readable && score > need || meant_shift { to_english() } else { none() }
    }
}
