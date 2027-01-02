//! 윈도우를 켤 때 실행, 관리자 권한으로 다시 시작
use crate::store::{home, log};
use crate::sys::{Key, wide};
use std::path::{Path, PathBuf};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_BINARY};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::core::{PCWSTR, w};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// 작업 관리자 → 시작 앱에서 끈 상태가 저장되는 곳. 값의 첫 바이트가 홀수(01, 03)면 꺼짐, 짝수(02, 06)면 켜짐
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APP: &str = "HanEngAuto";

pub fn exe() -> PathBuf { std::env::current_exe().unwrap_or_default() }
pub fn same_path(a: &Path, b: &Path) -> bool { let n = |p: &Path| std::path::absolute(p).unwrap_or(p.into()).to_string_lossy().to_lowercase(); n(a) == n(b) }

/// 로그인 때 Windows 가 실행할 명령: %LOCALAPPDATA%\HanEngAuto 의 고정 사본. 부를 때마다 사본을 새로 고침.
/// 받은 exe 경로를 그대로 등록하면, 새 버전으로 바꾸며 옛 파일을 지웠을 때 다음 로그인 때 실행이 안 됐음
fn command() -> String {
    let (mut exe, stable) = (exe(), home().join("HanEngAuto.exe"));
    if !same_path(&exe, &stable) {
        let copy = || -> std::io::Result<()> {
            crate::updater::save_source(&exe);
            std::fs::create_dir_all(home())?;
            let src = std::fs::metadata(&exe)?;
            let same = std::fs::metadata(&stable).is_ok_and(|c| c.len() == src.len() && c.modified().ok() == src.modified().ok());
            if !same {
                let tmp = stable.with_extension("exe.tmp");
                std::fs::copy(&exe, &tmp)?;   // 고친 날짜도 그대로 복사됨
                std::fs::rename(&tmp, &stable)?;
            }
            Ok(())
        };
        match copy() { Ok(()) => exe = stable, Err(e) => log(format!("startup copy: {e}")) }   // 사본이 실행 중이거나 못 쓰면 이 exe 를 그대로 등록
    }
    format!("\"{}\" /tray", exe.display())
}

fn disabled_by_windows() -> bool { Key::open(HKEY_CURRENT_USER, APPROVED).and_then(|k| k.bytes(APP)).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0)) }

/// 로그인할 때 실제로 실행되는지 (Run 항목이 있고 Windows 시작 앱 목록에서도 켜져 있음)
pub fn is_on() -> bool { Key::open(HKEY_CURRENT_USER, RUN).is_some_and(|k| k.string(APP).is_some()) && !disabled_by_windows() }

/// 레지스트리 Run 항목 하나만 씀 (일반 트레이 프로그램과 같은 방식). 예약 작업은 쓰지 않음: 키보드 후킹과 합쳐져서 Windows Defender 가 exe 를 삭제한 적이 있음.
/// 설정 창에서 켜면 Windows 시작 앱 목록의 '사용 안 함'도 '사용'으로 되돌림 (사용자가 직접 켠 것이므로)
pub fn set(on: bool) -> windows::core::Result<()> {
    if *crate::sys::TEST_MODE { return Ok(()); }
    let (run, ok) = (Key::create(RUN)?, Key::create(APPROVED)?);
    if on {
        run.set_string(APP, &command())?;
        if disabled_by_windows() { ok.set(APP, REG_BINARY, &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])?; }
    } else { run.delete(APP); ok.delete(APP); }
    Ok(())
}

/// 켜져 있으면: exe 를 옮겼거나 이름을 바꿨을 때(새 버전) 경로만 고침 (Windows 에서 꺼 둔 상태는 그대로)
pub fn fix_path() {
    if *crate::sys::TEST_MODE { return; }   // 자동 시험이 실제 등록을 바꾸지 않게
    let Some(v) = Key::open(HKEY_CURRENT_USER, RUN).and_then(|k| k.string(APP)) else { return };
    let want = command();
    if v.to_lowercase() != want.to_lowercase() && let Err(e) = Key::create(RUN).and_then(|k| k.set_string(APP, &want)) { log(format!("startup path: {e}")); }
}

/// 이 exe 를 관리자 권한으로 실행. Windows 확인 창에서 '아니요'를 누르면 false
pub fn relaunch_elevated(args: &str) -> bool {
    let (f, a) = (wide(&exe().to_string_lossy()), wide(args));
    let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC, lpVerb: w!("runas"), lpFile: PCWSTR(f.as_ptr()), lpParameters: PCWSTR(a.as_ptr()), nShow: 1, ..Default::default() };
    unsafe { ShellExecuteExW(&mut i) }.is_ok()
}
