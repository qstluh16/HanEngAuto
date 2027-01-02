//! 자동 일시 정지: 안티치트/지정한 프로그램/전체 화면 프로그램이 감지되면 프로그램 전체를 멈춤 (후킹 해제)
//!
//! 안전 원칙
//!  - 게임 프로세스를 열지 않음 (OpenProcess 없음). 프로세스 이름은 시스템 스냅샷 목록에서만 읽음
//!  - 게임 메모리 읽기/쓰기, DLL 주입, 드라이버 사용 없음
//!  - 감지되는 동안에는 키보드/마우스 후킹을 아예 해제하고, 키 입력 주입·IME 메시지·커서 숨기기도 하지 않음
//!  - 감지가 풀리면 자동으로 다시 켜짐
use crate::store::{Settings, normalize_exe};
use crate::sys;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 소문자, .exe 제외
const ANTI_CHEAT: &[(&str, &str)] = &[
    ("vgc", "Riot Vanguard"),
    ("easyanticheat", "EasyAntiCheat"), ("easyanticheat_eos", "EasyAntiCheat"), ("eac_launcher", "EasyAntiCheat"),
    ("beservice", "BattlEye"), ("beservice_x64", "BattlEye"),
    ("faceitservice", "FACEIT"), ("faceit", "FACEIT"),
    ("eaanticheat.gameservice", "EA AntiCheat"), ("eaanticheat.gameservicelauncher", "EA AntiCheat"),
    ("gamemon", "nProtect GameGuard"), ("gamemon64", "nProtect GameGuard"), ("gamemon.des", "nProtect GameGuard"), ("gamemon64.des", "nProtect GameGuard"),
    ("blackcipher", "BlackCipher (넥슨)"), ("blackcipher64", "BlackCipher (넥슨)"), ("blackcipher.aes", "BlackCipher (넥슨)"), ("blackcipher64.aes", "BlackCipher (넥슨)"),
    ("sguard64", "ACE (Tencent)"), ("sguardsvc64", "ACE (Tencent)"),
    ("pnkbstra", "PunkBuster"), ("pnkbstrb", "PunkBuster"),
    ("x3.xem", "XIGNCODE3"), ("xxd-0.xem", "XIGNCODE3"),
];

/// 이름만 같은 일반 프로그램이 게임으로 걸리지 않게 뺌
const TOO_GENERIC: &[&str] = &[
    "java", "javaw", "python", "pythonw", "node", "electron", "explorer", "cmd", "powershell", "pwsh", "conhost",
    "chrome", "msedge", "firefox", "brave", "whale", "opera", "steam", "steamwebhelper", "discord", "applicationframehost",
    "dllhost", "rundll32", "game", "launcher", "start", "setup", "unitycrashhandler64", "crashreportclient",
];

#[derive(Default)]
pub struct Guard {
    names: HashMap<u32, String>,
    last_scan: Option<Instant>,
    ac_found: Option<String>,
    /// 전체 화면 판정 캐시: 창, 결과, 확인한 때
    fullscreen: Option<(isize, bool, Instant)>,
    /// "보호 동작 시험" 버튼용
    pub test_until: Option<Instant>,
    win_games: HashSet<String>,
    win_games_read: Option<Instant>,
}

fn older(t: Option<Instant>, sec: u64) -> bool { t.is_none_or(|t| t.elapsed() >= Duration::from_secs(sec)) }

/// 지금 실행 중인 프로세스 (번호, 파일 이름)
pub fn processes() -> Vec<(u32, String)> {
    let mut l = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return l };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut p).is_ok();
        while ok {
            l.push((p.th32ProcessID, sys::from_wide(&p.szExeFile)));
            ok = Process32NextW(s, &mut p).is_ok();
        }
        let _ = CloseHandle(s);
    }
    l
}

impl Guard {
    /// 윈도우가 게임으로 아는 실행 파일 이름 (소문자, .exe 제외). 1분마다 다시 읽음.
    /// 윈도우 게임 바가 HKCU\System\GameConfigStore 에 기억한 것을 읽기만 함. 공식 문서에 나온 키는 아님 → 없거나 모양이 달라도 빈 목록으로 넘어감
    pub fn windows_games(&mut self) -> &HashSet<String> {
        if older(self.win_games_read, 60) {
            self.win_games_read = Some(Instant::now());
            const PATH: &str = r"System\GameConfigStore\Children";
            let subs = sys::Key::open(HKEY_CURRENT_USER, PATH).map(|k| k.subkeys()).unwrap_or_default();
            self.win_games = subs.iter()
                .filter_map(|s| sys::Key::open(HKEY_CURRENT_USER, &format!("{PATH}\\{s}"))?.string("MatchedExeFullPath"))
                .map(|p| normalize_exe(p.rsplit(['\\', '/']).next().unwrap_or("")))
                .filter(|n| !n.is_empty() && !TOO_GENERIC.contains(&n.as_str())).collect();
        }
        &self.win_games
    }

    fn scan(&mut self) {
        self.last_scan = Some(Instant::now());
        self.names = processes().into_iter().map(|(id, n)| (id, normalize_exe(&n))).collect();
        self.ac_found = self.names.values().find_map(|n| ANTI_CHEAT.iter().find(|a| a.0 == n).map(|a| format!("{} ({n})", a.1)));
    }

    /// 멈춰야 하는 이유. 문제 없으면 None
    pub fn check(&mut self, s: &Settings) -> Option<String> {
        if let Some(left) = self.test_until.and_then(|t| t.checked_duration_since(Instant::now())).filter(|d| !d.is_zero()) {
            return Some(format!("보호 동작 시험 중 ({}초 뒤 자동으로 다시 켜짐)", left.as_secs_f64().ceil()));
        }
        // 프로세스 목록은 필요할 때만, 3초마다 읽음 (한 번에 약 3ms)
        let need_names = !s.games.is_empty() || s.win_games;
        if (s.ac_guard || need_names) && older(self.last_scan, 3) { self.scan(); }
        if s.ac_guard && let Some(a) = &self.ac_found { return Some(format!("안티치트 감지: {a}")); }

        let fg = unsafe { GetForegroundWindow() };
        if fg.is_invalid() { return None; }
        let pid = sys::pid_of(fg);
        if pid == sys::own_pid() { return None; }

        if need_names && !self.names.contains_key(&pid) { self.scan(); }   // 방금 실행된 게임이면 바로 다시 읽음
        let name = if s.ac_guard || need_names { self.names.get(&pid).cloned() } else { None };
        if let Some(n) = &name {
            if s.games.contains(n) { return Some(format!("지정한 프로그램 실행 중: {n}.exe")); }
            if s.win_games && self.windows_games().contains(n) { return Some(format!("게임 실행 중 (윈도우가 게임으로 앎): {n}.exe")); }
        }

        if s.fullscreen_guard {
            let h = fg.0 as isize;
            let full = match self.fullscreen {   // 같은 창이면 1초에 한 번만 다시 계산
                Some((w, r, t)) if w == h && t.elapsed() < Duration::from_secs(1) => r,
                _ => { let r = is_fullscreen(fg); self.fullscreen = Some((h, r, Instant::now())); r }
            };
            if full { return Some(format!("전체 화면 프로그램{}", name.map(|n| format!(": {n}.exe")).unwrap_or_default())); }
        }
        None
    }
}

fn is_fullscreen(h: HWND) -> bool {
    if matches!(sys::class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") { return false; }
    unsafe {
        if GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 { return false; }   // 제목 표시줄이 있는 일반 창
        let Some(r) = sys::window_rect(h) else { return false };
        let m = sys::monitor_areas(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)).0;
        r.x <= m.x && r.y <= m.y && r.right() >= m.right() && r.bottom() >= m.bottom()
    }
}
