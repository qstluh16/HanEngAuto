//! 클립보드 읽기·쓰기, 통째로 담아 두었다가 되돌리기
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::{CopyEnhMetaFileW, DeleteEnhMetaFile, HENHMETAFILE};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::core::Result;

const TEXT: u32 = 13;
const ENHMETA: u32 = 14;

struct Opened;
impl Drop for Opened { fn drop(&mut self) { let _ = unsafe { CloseClipboard() }; } }
/// 다른 프로그램이 잠깐 쓰고 있을 수 있어서 여러 번
fn open(owner: HWND) -> Result<Opened> {
    for _ in 0..5 { if unsafe { OpenClipboard(Some(owner)) }.is_ok() { return Ok(Opened); } std::thread::sleep(Duration::from_millis(40)); }
    unsafe { OpenClipboard(Some(owner)) }.map(|_| Opened)
}
pub fn sequence() -> u32 { unsafe { GetClipboardSequenceNumber() } }

fn bytes(h: HANDLE) -> Option<Vec<u8>> {
    unsafe {
        let g = HGLOBAL(h.0);
        let n = GlobalSize(g);
        let p = GlobalLock(g);
        if p.is_null() { return None; }
        let v = std::slice::from_raw_parts(p.cast::<u8>(), n).to_vec();
        let _ = GlobalUnlock(g);
        Some(v)
    }
}
fn put(format: u32, data: &[u8]) -> Result<()> {
    unsafe {
        let g = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1))?;
        let p = GlobalLock(g);
        if !p.is_null() { std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len()); let _ = GlobalUnlock(g); }
        SetClipboardData(format, Some(HANDLE(g.0))).map(|_| ()).inspect_err(|_| { let _ = GlobalFree(Some(g)); })
    }
}

pub fn text(owner: HWND) -> Option<String> {
    let _c = open(owner).ok()?;
    let b = bytes(unsafe { GetClipboardData(TEXT) }.ok()?)?;
    Some(crate::sys::from_wide(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
}
pub fn set_text(owner: HWND, s: &str) -> Result<()> {
    let _c = open(owner)?;
    unsafe { EmptyClipboard()? };
    put(TEXT, &s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>())
}

/// 담아 둔 클립보드 전체
#[derive(Default)]
pub struct Saved { data: Vec<(u32, Vec<u8>)>, picture: Option<HENHMETAFILE> }
impl Drop for Saved { fn drop(&mut self) { if let Some(p) = self.picture.take() { let _ = unsafe { DeleteEnhMetaFile(Some(p)) }; } } }

pub fn save(owner: HWND) -> Option<Saved> {
    let _c = open(owner).ok()?;
    let (mut s, mut f) = (Saved::default(), 0);
    loop {
        f = unsafe { EnumClipboardFormats(f) };
        if f == 0 { return Some(s); }
        // 메모리 덩어리가 아닌 것(비트맵·팔레트 핸들 등)은 뺌: 그림은 Windows 가 DIB 로도 같이 내 주므로 그걸로 되살아남
        if matches!(f, 2 | 3 | 9 | 0x80..=0x8E | 0x200..=0x3FF) { continue; }
        // 원래 프로그램에 이어진 연결 정보라 복사하면 안 되는 것
        let mut n = [0u16; 64];
        let len = unsafe { GetClipboardFormatNameW(f, &mut n) };
        if matches!(String::from_utf16_lossy(&n[..len.max(0) as usize]).as_str(), "DataObject" | "Ole Private Data") { continue; }
        let Ok(h) = (unsafe { GetClipboardData(f) }) else { continue };
        if f == ENHMETA { let p = unsafe { CopyEnhMetaFileW(HENHMETAFILE(h.0), None) }; if !p.is_invalid() { s.picture = Some(p); } }
        else if let Some(b) = bytes(h) { s.data.push((f, b)); }
    }
}

pub fn restore(owner: HWND, mut s: Saved) -> Result<()> {
    let _c = open(owner)?;
    unsafe { EmptyClipboard()? };
    for (f, b) in &s.data { let _ = put(*f, b); }
    if let Some(p) = s.picture.take() && unsafe { SetClipboardData(ENHMETA, Some(HANDLE(p.0))) }.is_err() { s.picture = Some(p); }
    Ok(())
}
