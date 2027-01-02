//! 사용 설명서 창 (글은 help.txt: "# " 큰 제목, "## " 제목, "### " 작은 제목, "- " 항목)
use crate::core::Rect;
use crate::gfx::Color;
use crate::store;
use crate::sys::{self, per_monitor, wide};
use crate::ui::{self, *};
use std::cell::Cell;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::RichEdit::*;
use windows::Win32::UI::Controls::{EM_CHARFROMPOS, EM_REPLACESEL, EM_SCROLLCARET, EM_SETREADONLY, EM_SETSEL};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const TEXT: &str = include_str!("help.txt");

pub struct HelpForm { pub h: Cell<HWND>, text: Cell<HWND>, k: Cell<f32>, ink: [Color; 3] }

impl HelpForm {
    pub fn open(theme_mode: i32, closed: Rc<dyn Fn()>) -> Rc<HelpForm> {
        per_monitor(|| {
            unsafe { let _ = windows::Win32::System::LibraryLoader::LoadLibraryW(w!("Msftedit.dll")); }
            theme::apply(theme_mode);
            let at = sys::cursor_pos();
            let (wa, k) = (sys::work_area(at.0, at.1), sys::scale_at(at.0, at.1));
            let back = theme::bg();
            let f = Rc::new(HelpForm { h: Cell::default(), text: Cell::default(), k: Cell::new(k), ink: [theme::blue(), theme::ink(), theme::sub()] });
            // 화면보다 크면 화면에 맞춤 (저해상도 대응), 크기 조절 가능
            let (w, h) = frame((600.0 * k) as i32, (720.0 * k) as i32, FORM, k);
            let (w, h) = (w.min(wa.w - 40), h.min(wa.h - 60));
            let (x, y) = position(wa, (w, h), None);
            let me = f.clone();
            let h = sys::window(&format!("{} - 사용 설명서", store::title()), FORM, WS_EX_CONTROLPARENT, Rect::new(x, y, w, h), None, Rc::new(move |h, m, w, l| {
                match m {
                    WM_ERASEBKGND => { let c = Canvas { dc: windows::Win32::Graphics::Gdi::HDC(w.0 as *mut _), r: sys::client_rect(h) }; c.fill(c.r, back); return Some(LRESULT(1)); }
                    WM_SIZE => me.arrange(),
                    WM_SETFOCUS => focus(me.text.get()),
                    WM_GETMINMAXINFO => { let k = me.k.get(); unsafe { (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (420.0 * k) as i32, y: (400.0 * k) as i32 } }; }
                    WM_DPICHANGED => {   // 배율이 다른 모니터로 옮기면 창은 그대로 두고 글만 그 배율로 다시 씀
                        let (t, r) = (me.text.get(), sys::rect(unsafe { *(l.0 as *const RECT) }));
                        let p = POINTL { x: 1, y: 1 };
                        let top = send(t, EM_CHARFROMPOS, 0, &raw const p as isize);   // 읽던 자리
                        draw_once(h, || {
                            me.k.set((w.0 & 0xFFFF) as f32 / 96.0);
                            let _ = unsafe { SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE) };
                            me.write();
                            me.go(top as usize);
                        });
                    }
                    WM_CLOSE => destroy(h),
                    WM_DESTROY => { remove_form(h); closed(); }
                    _ => return None,
                }
                Some(LRESULT(0))
            }));
            f.h.set(h);
            theme::title(h);
            add_form(h, None, None);
            let t = sys::control("RICHEDIT50W", "", WS_VISIBLE | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_NOHIDESEL) as u32), h, Rc::new(|_, _, _, _| None));
            f.text.set(t);
            theme::bars(t);
            send(t, EM_SETBKGNDCOLOR, 0, colorref(back).0 as isize);
            f.arrange();
            f.write();
            f.go(0);
            f
        })
    }

    fn arrange(&self) {
        let (k, r) = (self.k.get(), sys::client_rect(self.h.get()));
        let s = |v: f32| (v * k) as i32;
        place(self.text.get(), Rect::new(s(18.0), s(12.0), r.w - s(24.0), r.h - s(24.0)));
    }
    fn go(&self, at: usize) { send(self.text.get(), EM_SETSEL, at, at as isize); send(self.text.get(), EM_SCROLLCARET, 0, 0); }

    fn write(&self) {
        let t = self.text.get();
        send(t, WM_SETREDRAW, 0, 0);
        send(t, EM_SETREADONLY, 0, 0);
        ui::set_text(t, "");
        let [blue, ink, sub] = self.ink;
        for (i, l) in TEXT.lines().enumerate() {
            match l.split_once(' ') {
                Some(("#", s)) => self.add(s, 15.0, true, blue, false),
                Some(("##", s)) => { if i > 0 { self.add("", 9.75, false, ink, false); } self.add(s, 12.0, true, ink, false); }
                Some(("###", s)) => self.add(s, 10.0, true, ink, false),
                Some(("-", s)) => self.add(&format!("•  {s}"), 9.75, false, sub, true),
                _ => self.add(l, 9.75, false, sub, false),
            }
        }
        send(t, EM_SETREADONLY, 1, 0);
        send(t, WM_SETREDRAW, 1, 0);
        redraw(t);
    }

    fn add(&self, s: &str, pt: f32, bold: bool, ink: Color, bullet: bool) {
        let t = self.text.get();
        // 리치 에디트는 이 창의 배율로 글자 크기를 정함 (1pt = 20)
        let twips = |px: f32| (px * 15.0) as i32;
        let mut c = CHARFORMAT2W::default();
        c.Base.cbSize = size_of::<CHARFORMAT2W>() as u32;
        c.Base.dwMask = CFM_FACE | CFM_SIZE | CFM_COLOR | CFM_BOLD;
        c.Base.dwEffects = if bold { CFE_BOLD } else { CFE_EFFECTS(0) };
        c.Base.yHeight = (pt * 20.0) as i32;
        c.Base.crTextColor = colorref(ink);
        let face = wide("Malgun Gothic");
        c.Base.szFaceName[..face.len()].copy_from_slice(&face);
        let mut p = PARAFORMAT2::default();
        p.Base.cbSize = size_of::<PARAFORMAT2>() as u32;
        p.Base.dwMask = PFM_STARTINDENT | PFM_OFFSET;
        if bullet { p.Base.dxStartIndent = twips(12.0); p.Base.dxOffset = twips(14.0); }
        send(t, EM_SETSEL, usize::MAX >> 33, -1);
        send(t, EM_SETCHARFORMAT, SCF_SELECTION as usize, &raw const c as isize);
        send(t, EM_SETPARAFORMAT, 0, &raw const p as isize);
        send(t, EM_REPLACESEL, 0, wide(&format!("{s}\r")).as_ptr() as isize);
    }
}
