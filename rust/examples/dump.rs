//! compare/Dump.cs 와 같은 일을 러스트 판정기로 함 (사용법은 compare/compare.sh)
use haneng::core::*;
use std::io::{BufRead, BufReader, BufWriter, Write};

fn k(s: &str) -> Vec<Stroke> { strokes(&s.chars().filter(char::is_ascii_alphabetic).collect::<String>()) }
fn d(d: &Decision) -> String {
    let kind = match d.kind { Kind::None => return "-".into(), Kind::ToHangul => "H", Kind::ToEnglish => "E" };
    let f = |b, s| if b { s } else { "" };
    format!("{kind}{},{},{},{},{}{}{}", d.converted, d.original, d.shown, d.keys, f(d.forced, "f"), f(d.mixed, "m"), f(d.same_mode, "s"))
}
fn od(x: Option<Decision>) -> String { x.map_or("null".into(), |x| d(&x)) }
fn b(x: bool) -> u8 { x as u8 }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut det = haneng::words::new_detector();
    det.level = a[3].parse().unwrap();
    for w in "rkatk hello tlqkf api".split(' ') { det.ignore.add(w); }
    det.session_ignore.add("skrk"); det.force_hangul.add("go"); det.force_hangul.add("dot"); det.force_english.add("dot"); det.force_english.add("dkssud");
    let mut o = BufWriter::new(std::fs::File::create(&a[2]).unwrap());
    for line in BufReader::new(std::fs::File::open(&a[1]).unwrap()).lines() {
        let line = line.unwrap();
        let s = &line[2..];
        let len = s.chars().count();
        let mut r: Vec<String> = Vec::new();
        match line.as_bytes()[0] {
            t @ (b'W' | b'X') => {
                let text = if s.chars().any(hangul::is_hangul_char) { hangul::convert_text(s).0 } else { s.to_string() };
                let mut keys = k(&text);
                let mut segs = None;
                if t == b'X' {
                    let n = keys.len();
                    for x in &mut keys[..n / 2] { x.caps = len % 2 == 0; }
                    segs = Some(vec![0, n.div_ceil(2)]);
                }
                det.terminal = len % 7 == 0;
                for h in [false, true] {
                    let sg = if h { segs.as_deref() } else { None };
                    let x = det.decide(&keys, h, sg);
                    r.push(d(&x)); r.push(d(&det.decide_after(None, true, &keys, h, sg))); r.push(od(det.flip(&keys, h, sg)));
                    for f in [-2, -1, 1, 2] { r.push(d(&det.in_flow(x.clone(), &keys, h, f))); }
                    r.push(format!("{}{}", det.language_of(&keys, h), b(det.ambiguous(&keys, h))));
                }
                r.push(format!("{}{}{}{}{}{}{}", d(&det.decide_after_code(&keys)), b(det.looks_korean_in_context(&keys)), b(det.looks_english_in_context(&keys)), b(det.korean_head(&keys)),
                    b(Detector::maybe_typing_korean(&keys, segs.as_deref())), b(Detector::all_shift(&keys)), hangul::last_syllable_start(&keys)));
                det.terminal = false;
            }
            b'P' => {
                let mut l: Vec<Piece> = Vec::new();
                for c in s.chars() {
                    if c.is_ascii_alphabetic() {
                        if l.last().is_none_or(|p| !p.tail.is_empty()) { l.push(Piece::default()); }
                        l.last_mut().unwrap().keys.push(Stroke::from_char(c));
                    } else if let Some(p) = l.last_mut() { p.tail.push(c); }
                }
                r.push(d(&det.decide_pieces(&l, false))); r.push(d(&det.decide_pieces(&l, true)));
            }
            b'C' => { let p: Vec<&str> = s.split('\'').collect(); r.push(od(det.contraction(&k(p[0]), None, &k(p[1]), None))); }
            b'S' => {
                for (t, h) in [det.convert_selection(s), hangul::convert_text(s)] { r.push(format!("{t}{}", b(h))); }
                r.push(hangul::to_keys(s)); r.push(hangul::from_keys(s)); r.push(force_target(s));
            }
            _ => {
                let p: Vec<_> = s.split(' ').map(k).collect();
                let fl: Vec<i32> = (0..p.len()).map(|i| (i % 3) as i32 - (len % 2) as i32).collect();
                for kind in [Kind::ToHangul, Kind::ToEnglish] { for kb in [false, true] { for f in [None, Some(&fl[..])] { r.push(det.context_count(&p, kind, kb, f).to_string()); } } }
                r.push(d(&det.decide_after(Some(&p[0]), false, &p[p.len() - 1], false, None)));
            }
        }
        writeln!(o, "{}", r.join("|")).unwrap();
    }
}
