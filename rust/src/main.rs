//! 한/영 자동 전환: 시작하는 곳
#![windows_subsystem = "windows"]
use haneng::{app, gfx, popup, startup, store, sys, ui, updater};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, PostMessageW};
use windows::core::w;

fn main() {
    std::panic::set_hook(Box::new(|i| store::log(format!("오류 {i}"))));
    let args: Vec<String> = std::env::args().skip(1).collect();
    updater::after_update(&args);
    let has = |n: &str| args.iter().any(|a| a.eq_ignore_ascii_case(n));
    let tray = has("/tray");
    // '관리자 권한으로 실행'이 켜져 있으면 관리자 권한으로 다시 띄우고 이 실행은 끝냄 (Windows 확인 창에서 '아니요'면 일반 권한으로 계속)
    let mut boot = store::Settings::default();
    boot.load();
    if boot.run_as_admin && !sys::is_admin() && startup::relaunch_elevated(&args.join(" ")) { return; }

    unsafe {
        // 하나만 실행 (C# 판과 같은 이름이라 둘이 같이 켜지지도 않음). 자동 시험은 따로
        let name = if *sys::TEST_MODE { w!("HanEngAuto_SingleInstance_Test") } else { w!("HanEngAuto_SingleInstance") };
        let mutex = CreateMutexW(None, false, name).ok();   // 관리자 권한으로 실행 중인 것이 이미 있으면 실패함
        // 다시 시작: 앞 실행이 끝날 때까지 잠깐 기다림
        let owned = mutex.is_some_and(|m| matches!(WaitForSingleObject(m, if has("/restart") { 8000 } else { 0 }), WAIT_OBJECT_0 | WAIT_ABANDONED));
        if !owned {
            // 이미 실행 중이면 기존 창을 띄워 달라고 알림 (로그인 때 자동 실행이면 조용히 끝냄)
            if !tray && !*sys::TEST_MODE {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(Some(HWND(0xFFFF as *mut _)), app::show_me_message(), WPARAM(0), LPARAM(0));
            }
            return;
        }
        popup::restore_cursors();   // 이전 실행이 비정상 종료돼 커서가 숨겨진 채라면 되살림
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        gfx::start();
        sys::start_invoker();
        let a = app::App::start(!tray);
        ui::run(&a.quit);
        popup::restore_cursors();
        if let Some(m) = mutex { let _ = ReleaseMutex(m); let _ = CloseHandle(m); }
    }
    std::process::exit(0);
}
