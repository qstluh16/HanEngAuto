//! GDI+ 그리기 도구, 상태 아이콘, 입력 위치 표시 모양
use crate::sys::wide;
use std::cell::Cell;
use std::ptr::null_mut;
use windows::Win32::Graphics::Gdi::{HBITMAP, HDC};
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::UI::WindowsAndMessaging::HICON;
use windows::core::PCWSTR;

/// 0xAARRGGBB
pub type Color = u32;
pub const fn rgb(c: u32) -> Color { 0xFF00_0000 | c }
pub const WHITE: Color = rgb(0xFFFFFF);
pub const BLUE: Color = rgb(0x2563EB);
pub const SLATE: Color = rgb(0x334155);
pub const AMBER: Color = rgb(0xD97706);
pub const RED: Color = rgb(0xDC2626);
pub const GRAY: Color = rgb(0x94A3B8);
pub const INK: Color = rgb(0x15181E);

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Box4 { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl Box4 {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self { Self { x, y, w, h } }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    pub fn grow(&self, d: f32) -> Box4 { Box4::new(self.x - d, self.y - d, self.w + d * 2.0, self.h + d * 2.0) }
    pub fn contains(&self, x: f32, y: f32) -> bool { x >= self.x && x < self.right() && y >= self.y && y < self.bottom() }
    fn raw(&self) -> RectF { RectF { X: self.x, Y: self.y, Width: self.w, Height: self.h } }
}

/// 프로그램 시작 때 한 번
pub fn start() {
    let (mut t, i) = (0, GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() });
    unsafe { GdiplusStartup(&mut t, &i, null_mut()) };
}

/// 끝나면 저절로 정리되는 GDI+ 물건
macro_rules! handle {
    ($name:ident, $raw:ty, $drop:expr) => {
        pub struct $name(*mut $raw);
        impl Drop for $name { fn drop(&mut self) { if !self.0.is_null() { unsafe { $drop(self.0) }; } } }
    };
}
handle!(Family, GpFontFamily, |p| GdipDeleteFontFamily(p));
handle!(Shape, GpPath, |p| GdipDeletePath(p));
handle!(Brush, GpSolidFill, |p: *mut GpSolidFill| GdipDeleteBrush(p.cast()));
handle!(Pen, GpPen, |p| GdipDeletePen(p));
handle!(Format, GpStringFormat, |p| GdipDeleteStringFormat(p));
handle!(Image, GpBitmap, |p: *mut GpBitmap| GdipDisposeImage(p.cast()));
handle!(RawFont, GpFont, |p| GdipDeleteFont(p));

impl Family {
    fn new(name: &str) -> Option<Family> {
        let mut p = null_mut();
        unsafe { GdipCreateFontFamilyFromName(PCWSTR(wide(name).as_ptr()), null_mut(), &mut p) };
        (!p.is_null()).then_some(Family(p))
    }
    fn ratio(&self) -> f64 {
        let (mut line, mut em) = (0, 0);
        unsafe { GdipGetLineSpacing(self.0, 0, &mut line); GdipGetEmHeight(self.0, 0, &mut em) };
        line as f64 / em.max(1) as f64
    }
}
/// 글꼴 크기 대비 한 줄 높이
pub fn line_ratio(font: &str) -> Option<f64> { Family::new(font).map(|f| f.ratio()) }

/// 픽셀 크기로 만든 글꼴
pub struct Font { raw: RawFont, pub size: f32, pub height: i32 }
impl Font {
    pub fn new(name: &str, px: f32, bold: bool) -> Font {
        let f = Family::new(name).or_else(|| Family::new("Segoe UI")).unwrap_or(Family(null_mut()));
        let mut p = null_mut();
        unsafe { GdipCreateFont(f.0, px, bold as i32, UnitPixel, &mut p) };
        Font { raw: RawFont(p), size: px, height: (px as f64 * f.ratio()).ceil() as i32 }
    }
}

impl Shape {
    pub fn new() -> Shape { let mut p = null_mut(); unsafe { GdipCreatePath(FillModeAlternate, &mut p) }; Shape(p) }
    pub fn arc(&self, x: f32, y: f32, d: f32, from: f32, sweep: f32) -> &Self { unsafe { GdipAddPathArc(self.0, x, y, d, d, from, sweep) }; self }
    pub fn line(&self, p: &[(f32, f32)]) -> &Self { let v = points(p); unsafe { GdipAddPathLine2(self.0, v.as_ptr(), v.len() as i32) }; self }
    fn bezier(&self, p: [f32; 8]) -> &Self { unsafe { GdipAddPathBezier(self.0, p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]) }; self }
    pub fn close(&self) -> &Self { unsafe { GdipClosePathFigure(self.0) }; self }

    pub fn round_rect(r: Box4, radius: f32) -> Shape {
        let (s, d) = (Shape::new(), radius * 2.0);
        s.arc(r.x, r.y, d, 180.0, 90.0).arc(r.right() - d, r.y, d, 270.0, 90.0).arc(r.right() - d, r.bottom() - d, d, 0.0, 90.0).arc(r.x, r.bottom() - d, d, 90.0, 90.0).close();
        s
    }

    /// 100 크기 글자의 외곽선과 그 범위
    fn glyph(text: &str, font: &str) -> Option<(Shape, Box4)> {
        let (f, s, t) = (Family::new(font)?, Shape::new(), wide(text));
        let mut b = RectF::default();
        unsafe {
            GdipAddPathString(s.0, PCWSTR(t.as_ptr()), -1, f.0, 1 /*굵게*/, 100.0, &RectF::default(), typographic().0);
            GdipGetPathWorldBounds(s.0, &mut b, null_mut(), null_mut());
        }
        (b.Width > 0.0 && b.Height > 0.0).then_some((s, Box4::new(b.X, b.Y, b.Width, b.Height)))
    }
}

fn points(p: &[(f32, f32)]) -> Vec<PointF> { p.iter().map(|p| PointF { X: p.0, Y: p.1 }).collect() }

/// 앞뒤 빈틈이 없는 글자 놓기. 시스템이 같이 쓰는 것이라 복사해서 씀
fn typographic() -> Format {
    let (mut g, mut f) = (null_mut(), null_mut());
    unsafe { GdipStringFormatGetGenericTypographic(&mut g); GdipCloneStringFormat(g, &mut f) };
    Format(f)
}
fn one_line() -> Format {
    let f = typographic();
    unsafe { GdipSetStringFormatFlags(f.0, 0x1000 /*NoWrap*/ | 0x800 /*MeasureTrailingSpaces*/ | 0x4000 /*NoClip*/) };
    f
}

fn brush(c: Color) -> Brush { let mut p = null_mut(); unsafe { GdipCreateSolidFill(c, &mut p) }; Brush(p) }
pub fn pen(c: Color, width: f32) -> Pen {
    let mut p = null_mut();
    unsafe { GdipCreatePen1(c, width, UnitWorld, &mut p); GdipSetPenLineJoin(p, LineJoinRound) };
    Pen(p)
}
impl Pen {
    pub fn round_ends(self) -> Pen { unsafe { GdipSetPenStartCap(self.0, LineCapRound); GdipSetPenEndCap(self.0, LineCapRound) }; self }
    pub fn dashed(self) -> Pen { unsafe { GdipSetPenDashStyle(self.0, DashStyleDash) }; self }
}

impl Image {
    /// 투명한 새 그림
    pub fn new(w: i32, h: i32) -> Image {
        let mut p = null_mut();
        unsafe { GdipCreateBitmapFromScan0(w, h, 0, 0x26200A /*32bppArgb*/, None, &mut p) };
        Image(p)
    }
    pub fn graphics(&self) -> G { let mut g = null_mut(); unsafe { GdipGetImageGraphicsContext(self.0.cast(), &mut g) }; G::wrap(g) }
    pub fn hbitmap(&self) -> HBITMAP { let mut h = HBITMAP::default(); unsafe { GdipCreateHBITMAPFromBitmap(self.0, &mut h, 0) }; h }
    pub fn hicon(&self) -> HICON { let mut h = HICON::default(); unsafe { GdipCreateHICONFromBitmap(self.0, &mut h) }; h }
    pub fn pixel(&self, x: i32, y: i32) -> Color { let mut c = 0; unsafe { GdipBitmapGetPixel(self.0, x, y, &mut c) }; c }
}

/// 그리는 판. 부드러운 테두리, 좌표 = 픽셀 경계
pub struct G { g: *mut GpGraphics, half: Cell<f32> }
impl Drop for G { fn drop(&mut self) { unsafe { GdipDeleteGraphics(self.g) }; } }
impl G {
    fn wrap(g: *mut GpGraphics) -> G {
        unsafe { GdipSetSmoothingMode(g, SmoothingModeAntiAlias); GdipSetPixelOffsetMode(g, PixelOffsetModeHalf); GdipSetTextRenderingHint(g, TextRenderingHintSystemDefault) };
        G { g, half: Cell::new(0.0) }
    }
    /// 설정 창 부품용: C# 판과 같은 기본 픽셀 맞춤 (좌표 = 픽셀 가운데)
    pub fn on_dc(dc: HDC) -> G {
        let mut g = null_mut();
        unsafe { GdipCreateFromHDC(dc, &mut g) };
        let g = G::wrap(g);
        unsafe { GdipSetPixelOffsetMode(g.g, PixelOffsetModeDefault) };
        g
    }
    /// 반 픽셀처럼 작은 만큼 옆으로 옮겨 그림 (글자는 온전한 픽셀에 맞춤)
    pub fn shift(&self, dx: f32) { self.half.set(dx); unsafe { GdipTranslateWorldTransform(self.g, dx, 0.0, MatrixOrderPrepend) }; }
    /// f 안에서만 옮기고 늘려서 그림
    pub fn scoped(&self, (dx, dy): (f32, f32), (sx, sy): (f32, f32), f: impl FnOnce()) {
        let mut s = 0;
        unsafe {
            GdipSaveGraphics(self.g, &mut s);
            GdipTranslateWorldTransform(self.g, dx, dy, MatrixOrderPrepend);
            GdipScaleWorldTransform(self.g, sx, sy, MatrixOrderPrepend);
            f();
            GdipRestoreGraphics(self.g, s);
        }
    }
    pub fn clear(&self, c: Color) { unsafe { GdipGraphicsClear(self.g, c) }; }
    pub fn fill(&self, s: &Shape, c: Color) { unsafe { GdipFillPath(self.g, brush(c).0.cast(), s.0) }; }
    pub fn stroke(&self, s: &Shape, p: &Pen) { unsafe { GdipDrawPath(self.g, p.0, s.0) }; }
    pub fn lines(&self, p: &Pen, at: &[(f32, f32)]) { let v = points(at); unsafe { GdipDrawLines(self.g, p.0, v.as_ptr(), v.len() as i32) }; }
    pub fn rect(&self, r: Box4, c: Color) { unsafe { GdipFillRectangle(self.g, brush(c).0.cast(), r.x, r.y, r.w, r.h) }; }
    pub fn ellipse(&self, r: Box4, c: Color) { unsafe { GdipFillEllipse(self.g, brush(c).0.cast(), r.x, r.y, r.w, r.h) }; }
    pub fn round(&self, r: Box4, radius: f32, c: Color) { self.fill(&Shape::round_rect(r, radius.min(r.w.min(r.h) / 2.0 - 0.01)), c); }

    pub fn text(&self, s: &str, f: &Font, c: Color, x: f32, y: f32) {
        let t = wide(s);
        unsafe { GdipDrawString(self.g, PCWSTR(t.as_ptr()), -1, f.raw.0, &Box4::new(x, y, 0.0, 0.0).raw(), one_line().0, brush(c).0.cast()) };
    }
    pub fn text_width(&self, s: &str, f: &Font) -> f32 {
        let (t, mut b) = (wide(s), RectF::default());
        unsafe { GdipMeasureString(self.g, PCWSTR(t.as_ptr()), -1, f.raw.0, &RectF::default(), one_line().0, &mut b, null_mut(), null_mut()) };
        b.Width
    }

    /// 글자 외곽선을 상자 가운데에 정확히 맞춰서 채움
    fn glyph(&self, text: &str, font: &str, r: Box4, height_ratio: f32, c: Color, outline: Option<&Pen>) {
        let Some((s, b)) = Shape::glyph(text, font) else { return };
        let k = (r.h * height_ratio / b.h).min(r.w * 0.8 / b.w);
        let mut m = null_mut();
        unsafe {
            GdipCreateMatrix2(k, 0.0, 0.0, k, r.x + r.w / 2.0 - (b.x + b.w / 2.0) * k, r.y + r.h / 2.0 - (b.y + b.h / 2.0) * k, &mut m);
            GdipTransformPath(s.0, m);
            GdipDeleteMatrix(m);
        }
        if let Some(p) = outline { self.stroke(&s, p); }
        self.fill(&s, c);
    }
}

// ───────────────────────── 상태 아이콘 ─────────────────────────
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppState { Hangul, English, NotKorean, Paused, Guarded }

impl AppState {
    pub fn color(self) -> Color {
        match self { AppState::Hangul => BLUE, AppState::English => SLATE, AppState::Paused => RED, AppState::Guarded => AMBER, AppState::NotKorean => GRAY }
    }
}

/// 키보드 키 모양 (앱 아이콘과 같은 모양). white 면 흰 키 + 회색 옆면. 글자를 놓을 윗면을 돌려줌
fn key_shape(g: &G, r: Box4, c: Color, white: bool) -> Box4 {
    let (h, rad, e) = ((r.h * 0.87).round_ties_even(), r.w * 0.26, if white { r.w * 0.042 } else { 0.0 });   // 윗면 높이는 온전한 픽셀로: 작은 아이콘에서도 옆면이 또렷하게
    let top = Box4::new(r.x, r.y, r.w, h);
    let (cr, cg, cb) = (c >> 16 & 255, c >> 8 & 255, c & 255);
    g.fill(&Shape::round_rect(r, rad), if white { rgb(0x78808E) } else { rgb((cr * 7 / 10) << 16 | (cg * 7 / 10) << 8 | cb * 3 / 4) });
    g.fill(&Shape::round_rect(top.grow(-e), rad - e), if white { WHITE } else { c });
    top
}

/// 상태 아이콘 (트레이, 설정 창 상단에 사용)
pub fn state_icon(g: &G, r: Box4, s: AppState) {
    let en = s == AppState::English;
    let r = key_shape(g, r, s.color(), en);
    let (w, h, fg) = (r.w, r.h, if en { INK } else { WHITE });
    match s {
        AppState::Hangul => g.glyph("한", "Malgun Gothic", r, 0.68, fg, None),
        AppState::English => g.glyph("A", "Segoe UI", r, 0.62, fg, None),
        AppState::Paused => {
            let (bw, bh, gap) = (w * 0.16, h * 0.50, w * 0.12);
            for x in [r.x + w / 2.0 - gap / 2.0 - bw, r.x + w / 2.0 + gap / 2.0] { g.round(Box4::new(x, r.y + (h - bh) / 2.0, bw, bh), bw * 0.3, fg); }
        }
        AppState::Guarded => {
            let bw = w * 0.16;
            g.round(Box4::new(r.x + (w - bw) / 2.0, r.y + h * 0.20, bw, h * 0.38), bw * 0.4, fg);
            g.ellipse(Box4::new(r.x + (w - bw * 1.1) / 2.0, r.y + h * 0.66, bw * 1.1, bw * 1.1), fg);
        }
        AppState::NotKorean => g.round(Box4::new(r.x + w * 0.28, r.y + h * 0.44, w * 0.44, h * 0.12), h * 0.05, fg),
    }
}

// ───────────────────────── 입력 위치 한/영 표시 ─────────────────────────
/// 한글과 영문은 색만이 아니라 밝기나 모양도 다르게 (작은 화살표만 색으로 구분)
pub mod marks {
    use super::*;
    pub const NAMES: [&str; 7] = ["끄기", "기본형: 키보드 키", "기본형: 말풍선", "기본형: 글자만", "간소화: 밑줄", "간소화: 점과 고리", "간소화: 작은 화살표"];
    const MID: Color = rgb(0x78808E);
    const DARK: Color = rgb(0x4B5566);

    /// 96dpi 기준 크기. 한글·영문이 같은 크기라 바뀔 때 창이 움직이지 않음
    pub fn size(id: i32) -> (f32, f32) {
        match id { 1 => (19.0, 19.0), 4 => (24.0, 18.0), 5 => (18.0, 16.0), 6 => (18.0, 5.0), 7 => (13.0, 9.0), _ => (10.0, 10.0) }
    }

    fn dot(g: &G, cx: f32, cy: f32, r: f32, c: Color) { g.ellipse(Box4::new(cx - r, cy - r, r * 2.0, r * 2.0), c) }
    fn tri(g: &G, cx: f32, top: f32, half: f32, h: f32, c: Color) {
        let s = Shape::new();
        s.line(&[(cx, top), (cx - half, top + h), (cx + half, top + h)]).close();
        g.fill(&s, c);
    }
    fn letter(ko: bool) -> (&'static str, &'static str) { if ko { ("한", "Malgun Gothic") } else { ("A", "Segoe UI") } }

    /// 바탕이 있으면 외곽선을 채우지 않고 글자로 그림: 획이 픽셀에 맞아 작은 크기·어떤 배율에서도 또렷함
    fn glyph(g: &G, ko: bool, cx: f32, cy: f32, h: f32, c: Color) {
        let (text, font) = letter(ko);
        let Some((_, b)) = Shape::glyph(text, font) else { return };
        let f = Font::new(font, (h * 100.0 / b.h).round_ties_even(), true);
        let (ink, half) = (ink_box(text, &f), g.half.get());   // 창을 반 픽셀 옮겨 그릴 때도 글자는 온전한 픽셀에
        g.text(text, &f, c, (cx - ink.x - ink.w / 2.0 + half).round_ties_even() - half, (cy - ink.y - ink.h / 2.0).round_ties_even());
    }

    /// 실제로 찍히는 픽셀 범위 (그릴 자리 기준). 픽셀에 맞춰 다듬은 글자는 외곽선 계산과 1픽셀쯤 달라서 직접 잼
    fn ink_box(text: &str, f: &Font) -> Box4 {
        let n = f.size as i32;
        let img = Image::new(n * 3, n * 3);
        let g = img.graphics();
        g.clear(rgb(0));
        g.text(text, f, WHITE, n as f32, n as f32);
        drop(g);
        let (mut l, mut t, mut r, mut b) = (n * 3, n * 3, 0, 0);
        for y in 0..n * 3 { for x in 0..n * 3 {
            if img.pixel(x, y) >> 8 & 255 > 90 { l = l.min(x); r = r.max(x + 1); t = t.min(y); b = b.max(y + 1); }
        } }
        Box4::new((l - n) as f32, (t - n) as f32, (r - l) as f32, (b - t) as f32)
    }

    /// 납작한 알약에 꼬리를 한 줄로 이은 말풍선. 꼬리 끝은 위 가운데 (0 높이), top 은 몸통 윗끝
    fn pill(w: f32, h: f32, top: f32, k: f32) -> Shape {
        let (s, cx, d) = (Shape::new(), w / 2.0, h - top - 0.02);
        let (tip, side, root, sy) = (0.8 * k, 3.3 * k, 5.4 * k, top * 0.84);
        s.arc(0.0, top, d, 180.0, 90.0)
            .bezier([cx - root, top, cx - 4.2 * k, top, cx - 3.9 * k, top, cx - side, sy])
            .bezier([cx - tip, tip * 0.8, cx - tip * 0.4, 0.0, cx + tip * 0.4, 0.0, cx + tip, tip * 0.8])
            .bezier([cx + side, sy, cx + 3.9 * k, top, cx + 4.2 * k, top, cx + root, top])
            .arc(w - d, top, d, 270.0, 90.0).arc(w - d, h - d, d, 0.0, 90.0).arc(0.0, h - d, d, 90.0, 90.0).close();
        s
    }

    /// width: 그릴 칸의 폭 (픽셀). 가운데가 캐럿 자리. above: 캐럿 위에 놓임 → 꼬리와 화살표를 아래로 뒤집음
    pub fn paint(g: &G, id: i32, ko: bool, width: f32, k: f32, above: bool) {
        let (cx, height) = (width / 2.0, (size(id).1 * k).round_ties_even());
        let flip = |f: &dyn Fn()| if above { g.scoped((0.0, height), (1.0, -1.0), f) } else { f() };
        let main = if ko { BLUE } else { DARK };
        match id {
            1 => {   // 키보드 키: 한글은 파란 키, 영문은 흰 키 (트레이 아이콘과 같은 모양)
                let top = key_shape(g, Box4::new(0.0, 0.0, width, (19.0 * k).round_ties_even()), BLUE, !ko);
                glyph(g, ko, cx, top.h / 2.0, if ko { 10.8 } else { 9.8 } * k, if ko { WHITE } else { INK });
            }
            4 => {   // 말풍선: 꼬리가 캐럿을 가리킴. 글자는 뒤집지 않음
                let top = (3.5 * k).round_ties_even();
                let mid = (top + height) / 2.0;
                flip(&|| g.fill(&pill(width, height, top, k), if ko { BLUE } else { SLATE }));
                glyph(g, ko, cx, if above { height - mid } else { mid }, if ko { 9.6 } else { 8.6 } * k, WHITE);
            }
            5 => {   // 글자만: 어떤 바탕에서도 보이게 흰 테두리
                let ((t, f), h) = (letter(ko), 12.0 * k);
                g.glyph(t, f, Box4::new(cx - h, 8.0 * k - h / 2.0, h * 2.0, h), 1.0, main, Some(&pen(WHITE, 3.0 * k)));
            }
            6 => {   // 밑줄: 한글은 길고 파랑, 영문은 짧고 회색
                let w = if ko { width - 1.6 * k } else { 7.0 * k };
                g.round(Box4::new(cx - w / 2.0 - 0.8 * k, 0.0, w + 1.6 * k, 5.0 * k), 2.5 * k, WHITE);
                g.round(Box4::new(cx - w / 2.0, 0.8 * k, w, 3.4 * k), 1.7 * k, if ko { BLUE } else { MID });
            }
            7 => flip(&|| {   // 작은 화살표
                tri(g, cx, 0.0, 6.4 * k, 9.0 * k, WHITE);
                tri(g, cx, 1.6 * k, 4.7 * k, 6.5 * k, if ko { BLUE } else { MID });
            }),
            _ => {   // 점과 고리: 한글은 꽉 찬 점, 영문은 빈 고리
                dot(g, cx, 5.0 * k, width / 2.0, WHITE);
                dot(g, cx, 5.0 * k, width / 2.0 - 0.8 * k, main);
                if !ko { dot(g, cx, 5.0 * k, 2.1 * k, WHITE); }
            }
        }
    }
}
