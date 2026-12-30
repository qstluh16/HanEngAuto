// 한/영 자동 전환 - 트레이 앱, 설정, 키보드 후킹, IME 제어
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Text;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("한영 자동 전환")]
[assembly: AssemblyProduct("한영 자동 전환")]
[assembly: AssemblyDescription("한/영 모드를 잘못 두고 친 단어를 자동으로 고쳐 주는 입력 보조 프로그램")]
[assembly: AssemblyVersion("1.6.2.0")]
[assembly: AssemblyFileVersion("1.6.2.0")]
[assembly: AssemblyInformationalVersion("1.6.2")]

namespace HanEngAuto
{
    static class AppInfo
    {
        public const string Name = "한영 자동 전환";
        public const string Version = "1.6.2";
        public const string Title = Name + " v" + Version;
    }

    static class Program
    {
        [STAThread]
        static void Main(string[] args)
        {
            Updater.AfterUpdate(args);
            bool tray = Array.Exists(args, a => a.Equals("/tray", StringComparison.OrdinalIgnoreCase));
            bool restart = Array.Exists(args, a => a.Equals("/restart", StringComparison.OrdinalIgnoreCase));
            // '관리자 권한으로 실행'이 켜져 있으면 관리자 권한으로 다시 띄우고 이 실행은 끝냄 (Windows 확인 창에서 '아니요'면 일반 권한으로 계속)
            var boot = new Settings(); boot.Load();
            if (boot.RunAsAdmin && !Elevation.IsAdmin && Elevation.Relaunch(string.Join(" ", args))) return;
            if (Elevation.IsAdmin) Native.ChangeWindowMessageFilter(Native.ShowMeMessage, 1 /*MSGFLT_ADD*/);   // 일반 권한으로 다시 실행한 쪽이 '창 띄워 줘'를 보낼 수 있게

            Mutex mutex;
            bool owned;
            try
            {
                mutex = new Mutex(false, "HanEngAuto_SingleInstance");
                try { owned = mutex.WaitOne(restart ? 8000 : 0); }   // 다시 시작: 앞 실행이 끝날 때까지 잠깐 기다림
                catch (AbandonedMutexException) { owned = true; }
            }
            catch (UnauthorizedAccessException) { mutex = null; owned = false; }   // 관리자 권한으로 실행 중인 것이 이미 있음
            if (!owned)
            {
                // 이미 실행 중이면 기존 창을 띄워 달라고 알림 (로그인 때 자동 실행이면 조용히 끝냄)
                if (!tray) Native.PostMessage((IntPtr)0xFFFF, Native.ShowMeMessage, IntPtr.Zero, IntPtr.Zero);
                if (mutex != null) mutex.Dispose();
                return;
            }
            using (mutex)
            {

                // 이전 실행이 비정상 종료돼 커서가 숨겨진 채라면 되살림
                CursorHider.Restore();
                // 메모리 정리(GC)가 길게 멈추지 않는 모드: 키보드·마우스 처리가 끊기지 않게 (마우스를 따라가는 표시가 버벅이지 않게)
                System.Runtime.GCSettings.LatencyMode = System.Runtime.GCLatencyMode.SustainedLowLatency;
                Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
                Application.ThreadException += delegate (object s, ThreadExceptionEventArgs e) { Paths.Write("ui: " + e.Exception); };
                AppDomain.CurrentDomain.UnhandledException += delegate { CursorHider.Restore(); };

                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                try { Application.Run(new TrayApp(!tray)); }
                finally { CursorHider.Restore(); mutex.ReleaseMutex(); }
            }
        }
    }

    static class Elevation
    {
        public static readonly bool IsAdmin = new System.Security.Principal.WindowsPrincipal(System.Security.Principal.WindowsIdentity.GetCurrent())
            .IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator);

        /// <summary>이 exe 를 관리자 권한으로 실행. Windows 확인 창에서 '아니요'를 누르면 false</summary>
        public static bool Relaunch(string args)
        {
            try
            {
                System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(Application.ExecutablePath, args) { UseShellExecute = true, Verb = "runas" });
                return true;
            }
            catch (System.ComponentModel.Win32Exception) { return false; }
        }
    }

    static class Paths
    {
        public static readonly string Dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "HanEngAuto");
        public static readonly string Ignore = Path.Combine(Dir, "ignore.txt");
        public static readonly string UndoCounts = Path.Combine(Dir, "undo_counts.txt");
        public static readonly string Force = Path.Combine(Dir, "force.txt");
        public static readonly string Settings = Path.Combine(Dir, "settings.ini");
        public static readonly string Log = Path.Combine(Dir, "log.txt");

        /// <summary>다 쓴 새 파일로 바꿔 끼움 (쓰는 도중 컴퓨터가 꺼져도 설정·단어 파일이 비지 않게)</summary>
        public static void Save(string path, string text)
        {
            string tmp = path + ".tmp";
            File.WriteAllText(tmp, text, Encoding.UTF8);
            try { if (File.Exists(path)) File.Replace(tmp, path, null); else File.Move(tmp, path); }
            catch (IOException) { File.WriteAllText(path, text, Encoding.UTF8); File.Delete(tmp); }   // 바꿔 끼우기를 못 하는 드라이브
        }

        public static void Write(string msg)
        {
            try { File.AppendAllText(Log, DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss ") + msg + Environment.NewLine); }
            catch { }
        }
    }

    // ───────────────────────── 설정 ─────────────────────────
    sealed class Settings
    {
        public bool Enabled = true, AutoConvert = true, AcGuard = true, FullscreenGuard = true;
        public bool CapsAuto = false;       // Caps Lock 이 켜진 뒤 n초 동안 대문자 입력이 없으면 끄기
        public int CapsSec = 5;
        public bool CapsTimer = true;       // Caps Lock 자동 끄기 중: 정한 시간이 지나면 끄기
        public bool CapsHangul = true;      // Caps Lock 자동 끄기 중: 한글 상태에서 글자를 치면 바로 끄기
        public bool WinGames = true;        // 자동 일시 정지: 윈도우가 게임으로 아는 프로그램이 앞에 있으면 멈추기
        public int Notify = 0;              // 변환 알림 0: 끄기, 1~3: 모양 (Toast.Names)
        // 단축키: 기능마다 여러 개 (Ctrl/Alt/Shift 조합 가능)
        public List<HotKey> UndoKeys = HotKey.Of(HotKey.Backspace);   // 변환 직후 누르면 되돌리기
        public List<HotKey> ConvertKeys = new List<HotKey>();         // 판단 없이 지금 바로 변환
        public List<HotKey> SelKeys = new List<HotKey>();             // 선택한 글 통째로 변환
        public List<HotKey> TriggerKeys = HotKey.Of(new HotKey(0x20, false, false, false), new HotKey(0x0D, false, false, false));   // 자동 변환 키 (Space, Enter)
        public List<HotKey> CancelKeys = HotKey.Of(new HotKey(0x1B, false, false, false));   // 지금 치는 단어는 자동 변환 안 함 (Esc)
        public List<HotKey> PunctKeys = DefaultPunctKeys();          // 문장부호·Tab 에서도 변환 (비우면 끔)

        public int KeysOff = 0;              // 스위치로 끈 단축키 (비트 번호 = UndoKey 등). 꺼도 등록한 키는 남음
        public const int UndoKey = 0, ConvertKey = 1, SelKey = 2, CancelKey = 4, PunctKey = 5;
        static readonly List<HotKey> NoKeys = new List<HotKey>();

        public bool KeyOn(int which) { return (KeysOff >> which & 1) == 0; }
        public void SetKeyOn(int which, bool on) { KeysOff = on ? KeysOff & ~(1 << which) : KeysOff | 1 << which; }

        /// <summary>지금 동작하는 키 (스위치를 껐으면 없음)</summary>
        public List<HotKey> Active(int which)
        {
            if (!KeyOn(which)) return NoKeys;
            return which == UndoKey ? UndoKeys : which == ConvertKey ? ConvertKeys : which == SelKey ? SelKeys : which == CancelKey ? CancelKeys : PunctKeys;
        }

        /// <summary>단축키를 모두 처음 상태로</summary>
        public void ResetKeys()
        {
            var d = new Settings();
            UndoKeys = d.UndoKeys; ConvertKeys = d.ConvertKeys; SelKeys = d.SelKeys;
            TriggerKeys = d.TriggerKeys; CancelKeys = d.CancelKeys; PunctKeys = d.PunctKeys;
            KeysOff = d.KeysOff;
        }

        public static List<HotKey> DefaultPunctKeys()
        {
            return HotKey.Of(new HotKey(0xBE, false, false, false), new HotKey(0xBC, false, false, false), new HotKey(0xBF, false, false, true),   // . , ?
                             new HotKey(0x31, false, false, true), new HotKey(0xBA, false, false, false), new HotKey(0xBA, false, false, true),  // ! ; :
                             new HotKey(0x30, false, false, true), new HotKey(0xDD, false, false, false), new HotKey(0xDD, false, false, true),  // ) ] }
                             new HotKey(0x09, false, false, false),                                                                              // Tab
                             new HotKey(0xDE, false, false, true), new HotKey(0xBD, false, false, false), new HotKey(0xBF, false, false, false),  // " - /
                             new HotKey(0x39, false, false, true));                                                                              // (
        }
        const string OldPunctKeys = "BE:,BC:,BF:s,31:s,BA:,BA:s,30:s,DD:,DD:s,09:";   // v1.4.3 까지의 기본값
        public int Level = 1;               // 판단 민감도 0: 신중, 1: 보통, 2: 적극
        public int Preview = 1;             // 입력 중 미리보기 0: 끄기, 1~3: 모양 (전 버전의 켬 = 1)
        public int ImeGuard = 1;            // 한국어 입력기 지키기 0: 끄기, 1: 알려 주기, 2: 자동으로 되돌리기
        public int CaretMark = 0;           // 글자 입력 위치(캐럿) 아래 한/영 표시 0: 끄기, 나머지는 Marks 의 모양 번호
        public bool LearnUndo = false;      // 되돌린 단어 자동 예외 추가
        public int LearnCount = 3;          // 몇 번 되돌리면 영구 저장할지
        public bool HideIdle = false;       // 마우스를 멈추면 커서 숨기기
        public int HideIdleSec = 3;
        public bool HideTyping = false;     // 키보드 입력 시 커서 숨기기
        public bool KeepMode = false;       // 창/입력칸을 옮겨도 한/영 상태 유지
        public bool RunAsAdmin = false;     // 관리자 권한으로 실행 (관리자 권한 창에서도 동작)
        public int ThemeMode = 0;           // 설정 창 색 0: 윈도우 설정 따름, 1: 밝게, 2: 어둡게
        public int WinW = 820, WinH = 620;  // 설정 창 안쪽 크기 (배율 100% 기준)
        public bool CloseToTray = true;     // 설정 창을 닫아도 트레이에서 계속 실행 (끄면 창을 닫을 때 종료)
        public readonly HashSet<string> Games = new HashSet<string>();

        public void Load()
        {
            try
            {
                if (!File.Exists(Paths.Settings)) return;
                string[] lines = File.ReadAllLines(Paths.Settings, Encoding.UTF8);
                bool sawUndoHotkey = Array.Exists(lines, l => l.StartsWith("undohotkey=") || l.StartsWith("undokeys="));
                bool sawPunctKeys = Array.Exists(lines, l => l.StartsWith("punctkeys="));
                foreach (string line in lines)
                {
                    int eq = line.IndexOf('=');
                    if (eq < 0) continue;
                    string k = line.Substring(0, eq).Trim(), v = line.Substring(eq + 1).Trim();
                    bool b = v == "1";
                    int n; int.TryParse(v, out n);
                    switch (k)
                    {
                        case "enabled": Enabled = b; break;
                        case "autoconvert": AutoConvert = b; break;
                        case "capsauto": CapsAuto = b; break;
                        case "capssec": CapsSec = Math.Max(1, Math.Min(120, n)); break;
                        case "capstimer": CapsTimer = b; break;
                        case "capshangul": CapsHangul = b; break;
                        case "wingames": WinGames = b; break;
                        case "acguard": AcGuard = b; break;
                        case "fullscreenguard": FullscreenGuard = b; break;
                        case "punct": if (!b && !sawPunctKeys) PunctKeys.Clear(); break;   // v1.1 이하: 문장부호 변환 끔 → 목록 비움
                        case "notify": Notify = Math.Max(0, Math.Min(3, n)); break;
                        case "undokey":   // v1.4 이하 설정 → 새 단축키 형식으로 옮김
                            if (!sawUndoHotkey) UndoKeys = n == 2 ? HotKey.Of(new HotKey(0x08, true, false, false)) : n == 0 ? new List<HotKey>() : HotKey.Of(HotKey.Backspace);
                            break;
                        // v1.1 이하: 기능마다 키 하나 → 목록으로 옮김 (새 형식 줄이 있으면 그쪽이 뒤에서 덮어씀)
                        case "undohotkey": UndoKeys = HotKey.ParseList(v); break;
                        case "converthotkey": ConvertKeys = HotKey.ParseList(v); break;
                        case "selhotkey": SelKeys = HotKey.ParseList(v); break;
                        case "undokeys": UndoKeys = HotKey.ParseList(v); break;
                        case "convertkeys": ConvertKeys = HotKey.ParseList(v); break;
                        case "selkeys": SelKeys = HotKey.ParseList(v); break;
                        case "triggerkeys": TriggerKeys = HotKey.ParseList(v); break;
                        case "cancelkeys": CancelKeys = HotKey.ParseList(v); break;
                        case "punctkeys":   // 기본값 그대로 쓰던 사람은 새 기본값으로 (한 번만: 그 뒤로는 punct2 줄이 있음)
                            PunctKeys = v == OldPunctKeys && !Array.Exists(lines, l => l.StartsWith("punct2=")) ? DefaultPunctKeys() : HotKey.ParseList(v);
                            break;
                        case "keysoff": KeysOff = n; break;
                        case "level": Level = Math.Max(0, Math.Min(2, n)); break;
                        case "preview": Preview = Math.Max(0, Math.Min(3, n)); break;
                        case "imeguard": ImeGuard = Math.Max(0, Math.Min(2, n)); break;
                        case "caretmark": CaretMark = n == 3 ? 1 : Array.IndexOf(Marks.Ids, n) < 0 ? 0 : n; break;   // 3 은 없어진 맥 스타일 → 1
                        case "learn": LearnUndo = b; break;
                        case "learncount": LearnCount = Math.Max(1, Math.Min(10, n)); break;
                        case "hideidle": HideIdle = b; break;
                        case "hideidlesec": HideIdleSec = Math.Max(1, Math.Min(60, n)); break;
                        case "hidetyping": HideTyping = b; break;
                        case "keepmode": KeepMode = b; break;
                        case "runasadmin": RunAsAdmin = b; break;
                        case "theme": ThemeMode = Math.Max(0, Math.Min(2, n)); break;
                        case "closetotray": CloseToTray = b; break;
                        case "winw": WinW = Math.Max(660, Math.Min(10000, n)); break;
                        case "winh": WinH = Math.Max(420, Math.Min(10000, n)); break;
                        case "games":
                            Games.Clear();
                            foreach (string g in v.Split(';')) { string nm = Guard.Normalize(g); if (nm.Length > 0) Games.Add(nm); }
                            break;
                    }
                }
            }
            catch (Exception ex) { Paths.Write("settings: " + ex.Message); }
        }

        public void Save()
        {
            try
            {
                var sb = new StringBuilder();
                sb.Append("enabled=").Append(B(Enabled)).Append("\r\n");
                sb.Append("autoconvert=").Append(B(AutoConvert)).Append("\r\n");
                sb.Append("capsauto=").Append(B(CapsAuto)).Append("\r\n");
                sb.Append("capssec=").Append(CapsSec).Append("\r\n");
                sb.Append("capstimer=").Append(B(CapsTimer)).Append("\r\n");
                sb.Append("capshangul=").Append(B(CapsHangul)).Append("\r\n");
                sb.Append("wingames=").Append(B(WinGames)).Append("\r\n");
                sb.Append("acguard=").Append(B(AcGuard)).Append("\r\n");
                sb.Append("fullscreenguard=").Append(B(FullscreenGuard)).Append("\r\n");
                sb.Append("notify=").Append(Notify).Append("\r\n");
                sb.Append("undokeys=").Append(HotKey.Join(UndoKeys)).Append("\r\n");
                sb.Append("convertkeys=").Append(HotKey.Join(ConvertKeys)).Append("\r\n");
                sb.Append("selkeys=").Append(HotKey.Join(SelKeys)).Append("\r\n");
                sb.Append("triggerkeys=").Append(HotKey.Join(TriggerKeys)).Append("\r\n");
                sb.Append("cancelkeys=").Append(HotKey.Join(CancelKeys)).Append("\r\n");
                sb.Append("punctkeys=").Append(HotKey.Join(PunctKeys)).Append("\r\n");
                sb.Append("punct2=1\r\n");
                sb.Append("keysoff=").Append(KeysOff).Append("\r\n");
                sb.Append("level=").Append(Level).Append("\r\n");
                sb.Append("preview=").Append(Preview).Append("\r\n");
                sb.Append("imeguard=").Append(ImeGuard).Append("\r\n");
                sb.Append("caretmark=").Append(CaretMark).Append("\r\n");
                sb.Append("learn=").Append(B(LearnUndo)).Append("\r\n");
                sb.Append("learncount=").Append(LearnCount).Append("\r\n");
                sb.Append("hideidle=").Append(B(HideIdle)).Append("\r\n");
                sb.Append("hideidlesec=").Append(HideIdleSec).Append("\r\n");
                sb.Append("hidetyping=").Append(B(HideTyping)).Append("\r\n");
                sb.Append("keepmode=").Append(B(KeepMode)).Append("\r\n");
                sb.Append("runasadmin=").Append(B(RunAsAdmin)).Append("\r\n");
                sb.Append("theme=").Append(ThemeMode).Append("\r\n");
                sb.Append("closetotray=").Append(B(CloseToTray)).Append("\r\n");
                sb.Append("winw=").Append(WinW).Append("\r\n");
                sb.Append("winh=").Append(WinH).Append("\r\n");
                sb.Append("games=").Append(string.Join(";", Games)).Append("\r\n");
                Paths.Save(Paths.Settings, sb.ToString());
            }
            catch (Exception ex) { Paths.Write("settings save: " + ex.Message); }
        }

        static string B(bool b) { return b ? "1" : "0"; }
    }

    // ───────────────────────── 예외 단어 ─────────────────────────
    sealed class IgnoreStore
    {
        readonly HashSet<string> set;
        readonly Dictionary<string, string> written = new Dictionary<string, string>();   // 키 → 사용자가 적은 모습 (목록에 '딮기 ⥇ elvrl' 처럼 보이려고)
        DateTime stamp = DateTime.MinValue;

        public IgnoreStore(HashSet<string> set) { this.set = set; }

        public bool ReloadIfChanged()
        {
            try
            {
                if (!File.Exists(Paths.Ignore)) { Save(); return true; }
                DateTime t = File.GetLastWriteTimeUtc(Paths.Ignore);
                if (t == stamp) return false;
                stamp = t;
                lock (set)
                {
                    set.Clear(); written.Clear();
                    foreach (string line in File.ReadAllLines(Paths.Ignore, Encoding.UTF8))
                    {
                        string w = line.Trim();
                        if (w.Length > 0 && !w.StartsWith("#")) { string k = Normalize(w); set.Add(k); written[k] = w; }
                    }
                }
                return true;
            }
            catch (Exception ex) { Paths.Write("ignore: " + ex.Message); return false; }
        }

        /// <summary>한글로 적었으면 자판 키로 바꿔서 저장 (안녕 → dkssud)</summary>
        public static string Normalize(string w)
        {
            return Hangul.ToKeys((w ?? "").Trim()).ToLowerInvariant();
        }

        public List<string> List()
        {
            lock (set)
            {
                var l = new List<string>(set);
                l.Sort(StringComparer.Ordinal);
                return l;
            }
        }

        /// <summary>그 키로 사용자가 적었던 모습 (예전 파일처럼 키로만 적혀 있으면 키 그대로)</summary>
        public string Written(string k) { lock (set) { string w; return written.TryGetValue(k, out w) ? w : k; } }

        public void Add(string w)
        {
            string k = Normalize(w);
            if (k.Length == 0) return;
            lock (set) { set.Add(k); written[k] = w.Trim(); }
            Save();
        }

        public void Remove(string w)
        {
            lock (set) { set.Remove(w); written.Remove(w); }
            Save();
        }

        void Save()
        {
            try
            {
                var sb = new StringBuilder();
                sb.Append("# 자동 변환하지 않을 단어 (한 줄에 하나). 한글로 적어도 됩니다. 예: rock, 안녕\r\n");
                foreach (string w in List()) sb.Append(Written(w)).Append("\r\n");   // 적은 모습 그대로 (읽을 때 키로 바꾸므로 동작은 같음)
                Paths.Save(Paths.Ignore, sb.ToString());
                stamp = File.GetLastWriteTimeUtc(Paths.Ignore);
            }
            catch (Exception ex) { Paths.Write("ignore save: " + ex.Message); }
        }
    }

    // ───────────────────────── 항상 바꿀 단어 ─────────────────────────
    /// <summary>
    /// 바뀐 뒤의 모습으로 저장. "해" → 영문 상태에서 go 를 치면 해로, "dot" → 한글 상태에서 앳을 치면 dot 으로.
    /// </summary>
    sealed class ForceStore
    {
        readonly Detector d;
        readonly List<string> items = new List<string>();
        DateTime stamp = DateTime.MinValue;

        public ForceStore(Detector d) { this.d = d; }

        public static bool IsHangulTarget(string w)
        {
            foreach (char c in w) if ((c >= 0xAC00 && c <= 0xD7A3) || (c >= 0x3131 && c <= 0x318E)) return true;
            return false;
        }

        public static string Keys(string w) { return Hangul.ToKeys(w).ToLowerInvariant(); }

        public bool ReloadIfChanged()
        {
            try
            {
                if (!File.Exists(Paths.Force)) { if (stamp == DateTime.MinValue) { stamp = DateTime.MaxValue; Apply(); } return false; }
                DateTime t = File.GetLastWriteTimeUtc(Paths.Force);
                if (t == stamp) return false;
                stamp = t;
                items.Clear();
                foreach (string line in File.ReadAllLines(Paths.Force, Encoding.UTF8))
                {
                    string w = line.Trim();
                    if (w.Length > 0 && !w.StartsWith("#") && Keys(w).Length > 0 && !items.Contains(w)) items.Add(w);
                }
                Apply();
                return true;
            }
            catch (Exception ex) { Paths.Write("force: " + ex.Message); return false; }
        }

        void Apply()
        {
            lock (d.Ignore)
            {
                d.ForceHangul.Clear();
                d.ForceEnglish.Clear();
                foreach (string w in items)
                {
                    if (IsHangulTarget(w)) d.ForceHangul.Add(Keys(w));
                    else d.ForceEnglish.Add(Keys(w));
                }
            }
        }

        public List<string> List() { var l = new List<string>(items); l.Sort(StringComparer.Ordinal); return l; }

        public void Add(string w)
        {
            w = (w ?? "").Trim();
            if (!IsHangulTarget(w)) w = w.ToLowerInvariant();
            if (Keys(w).Length == 0 || items.Contains(w)) return;
            items.Add(w);
            Save();
        }

        public void Remove(string w) { items.Remove(w); Save(); }

        public bool ContainsKeys(string keys)
        {
            foreach (string w in items) if (Keys(w) == keys) return true;
            return false;
        }

        public void RemoveKeys(string keys)
        {
            if (items.RemoveAll(w => Keys(w) == keys) > 0) Save();
        }

        void Save()
        {
            try
            {
                var sb = new StringBuilder("# 항상 바꿀 단어 (바뀐 뒤의 모습으로 한 줄에 하나). 예: 해  → 영문 상태 go 를 해로 / dot → 한글 상태 앳을 dot 으로\r\n");
                foreach (string w in List()) sb.Append(w).Append("\r\n");
                Paths.Save(Paths.Force, sb.ToString());
                stamp = File.GetLastWriteTimeUtc(Paths.Force);
            }
            catch (Exception ex) { Paths.Write("force save: " + ex.Message); }
            Apply();
        }
    }

    /// <summary>단어별 되돌린 횟수 (자동 예외 추가용)</summary>
    sealed class UndoCounter
    {
        readonly Dictionary<string, int> counts = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);

        public UndoCounter() { Load(); }

        public void Load()
        {
            counts.Clear();
            try
            {
                if (!File.Exists(Paths.UndoCounts)) return;
                foreach (string line in File.ReadAllLines(Paths.UndoCounts, Encoding.UTF8))
                {
                    string[] p = line.Split('\t');
                    int n;
                    if (p.Length == 2 && int.TryParse(p[1], out n)) counts[p[0]] = n;
                }
            }
            catch { }
        }

        public int Increment(string key)
        {
            int n;
            counts.TryGetValue(key, out n);
            counts[key] = ++n;
            Save();
            return n;
        }

        public void Remove(string key) { if (counts.Remove(key)) Save(); }

        void Save()
        {
            try
            {
                var sb = new StringBuilder();
                foreach (var kv in counts) sb.Append(kv.Key).Append('\t').Append(kv.Value).Append("\r\n");
                Paths.Save(Paths.UndoCounts, sb.ToString());
            }
            catch { }
        }
    }

    public enum AppState { Hangul, English, NotKorean, Paused, Guarded }

    // ───────────────────────── 아이콘 그리기 ─────────────────────────
    static class Art
    {
        public static readonly Color Blue = Color.FromArgb(37, 99, 235);
        public static readonly Color Slate = Color.FromArgb(51, 65, 85);
        public static readonly Color Amber = Color.FromArgb(217, 119, 6);
        public static readonly Color Red = Color.FromArgb(220, 38, 38);
        public static readonly Color Gray = Color.FromArgb(148, 163, 184);

        public static Color StateColor(AppState s)
        {
            switch (s)
            {
                case AppState.Hangul: return Blue;
                case AppState.English: return Slate;
                case AppState.Paused: return Red;
                case AppState.Guarded: return Amber;
                default: return Gray;
            }
        }

        public static GraphicsPath RoundRect(RectangleF r, float radius)
        {
            var p = new GraphicsPath();
            float d = radius * 2;
            p.AddArc(r.X, r.Y, d, d, 180, 90);
            p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
            p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
            p.CloseFigure();
            return p;
        }

        /// <summary>글자 외곽선을 상자 가운데에 정확히 맞춰서 채움</summary>
        public static void FillGlyph(Graphics g, string text, string font, FontStyle style, RectangleF box, float heightRatio, Brush brush, Pen outline = null)
        {
            using (var ff = new FontFamily(font))
            using (var path = new GraphicsPath())
            {
                path.AddString(text, ff, (int)style, 100f, PointF.Empty, StringFormat.GenericTypographic);
                RectangleF bb = path.GetBounds();
                if (bb.Width <= 0 || bb.Height <= 0) return;
                float s = Math.Min(box.Height * heightRatio / bb.Height, box.Width * 0.8f / bb.Width);
                using (var m = new Matrix())
                {
                    m.Translate(box.X + box.Width / 2 - (bb.X + bb.Width / 2) * s, box.Y + box.Height / 2 - (bb.Y + bb.Height / 2) * s);
                    m.Scale(s, s);
                    path.Transform(m);
                }
                if (outline != null) g.DrawPath(outline, path);
                g.FillPath(brush, path);
            }
        }

        /// <summary>키보드 키 모양 (앱 아이콘과 같은 모양). white 면 흰 키 + 회색 옆면. 글자를 놓을 윗면을 돌려줌</summary>
        public static RectangleF Key(Graphics g, RectangleF r, Color c, bool white)
        {
            float h = (float)Math.Round(r.Height * 0.87f), rad = r.Width * 0.26f, e = white ? r.Width * 0.042f : 0;   // 윗면 높이는 온전한 픽셀로: 작은 아이콘에서도 옆면이 또렷하게
            var top = new RectangleF(r.X, r.Y, r.Width, h);
            using (var p = RoundRect(r, rad)) using (var b = new SolidBrush(white ? Color.FromArgb(120, 128, 142) : Color.FromArgb(c.R * 7 / 10, c.G * 7 / 10, c.B * 3 / 4))) g.FillPath(b, p);
            using (var p = RoundRect(RectangleF.Inflate(top, -e, -e), rad - e)) using (var b = new SolidBrush(white ? Color.White : c)) g.FillPath(b, p);
            return top;
        }

        /// <summary>상태 아이콘 (트레이, 설정 창 상단에 사용)</summary>
        public static void StateIcon(Graphics g, RectangleF r, AppState state)
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
            bool en = state == AppState.English;
            r = Key(g, r, StateColor(state), en);

            using (var fg = new SolidBrush(en ? Marks.Ink : Color.White))
            {
                float w = r.Width, h = r.Height;
                switch (state)
                {
                    case AppState.Hangul:
                        FillGlyph(g, "한", "Malgun Gothic", FontStyle.Bold, r, 0.68f, fg); break;
                    case AppState.English:
                        FillGlyph(g, "A", "Segoe UI", FontStyle.Bold, r, 0.62f, fg); break;
                    case AppState.Paused:
                    {
                        float bw = w * 0.16f, bh = h * 0.50f, gap = w * 0.12f, y = r.Y + (h - bh) / 2;
                        using (var p1 = RoundRect(new RectangleF(r.X + w / 2 - gap / 2 - bw, y, bw, bh), bw * 0.3f)) g.FillPath(fg, p1);
                        using (var p2 = RoundRect(new RectangleF(r.X + w / 2 + gap / 2, y, bw, bh), bw * 0.3f)) g.FillPath(fg, p2);
                        break;
                    }
                    case AppState.Guarded:
                    {
                        float bw = w * 0.16f;
                        using (var p1 = RoundRect(new RectangleF(r.X + (w - bw) / 2, r.Y + h * 0.20f, bw, h * 0.38f), bw * 0.4f)) g.FillPath(fg, p1);
                        g.FillEllipse(fg, r.X + (w - bw * 1.1f) / 2, r.Y + h * 0.66f, bw * 1.1f, bw * 1.1f);
                        break;
                    }
                    default:
                        using (var p1 = RoundRect(new RectangleF(r.X + w * 0.28f, r.Y + h * 0.44f, w * 0.44f, h * 0.12f), h * 0.05f)) g.FillPath(fg, p1);
                        break;
                }
            }
        }
    }

    /// <summary>입력 위치 한/영 표시의 모양. 한글과 영문은 색만이 아니라 밝기나 모양도 다르게 (작은 화살표만 색으로 구분)</summary>
    static class Marks
    {
        // 설정에 저장되는 번호 (화면에 보이는 순서). 1·2 는 v1.5 까지의 기본(한/A)·간소화(색 점)를 잇는 모양이고, 3 은 옛 맥 스타일이라 비워 둠
        public static readonly int[] Ids = { 0, 1, 4, 5, 6, 2, 7 };
        public static readonly string[] Names = { "끄기", "기본형: 키보드 키", "기본형: 말풍선", "기본형: 글자만", "간소화: 밑줄", "간소화: 점과 고리", "간소화: 작은 화살표" };

        static readonly Color Gray = Color.FromArgb(120, 128, 142), Dark = Color.FromArgb(75, 85, 102);
        public static readonly Color Ink = Color.FromArgb(21, 24, 30);

        /// <summary>96dpi 기준 크기. 한글·영문이 같은 크기라 바뀔 때 창이 움직이지 않음</summary>
        public static SizeF Box(int id)
        {
            switch (id)
            {
                case 1: return new SizeF(19, 19);
                case 4: return new SizeF(24, 18);
                case 5: return new SizeF(18, 16);
                case 6: return new SizeF(18, 5);
                case 7: return new SizeF(13, 9);
                default: return new SizeF(10, 10);
            }
        }

        static void Round(Graphics g, float x, float y, float w, float h, float r, Color c)
        {
            using (var p = Art.RoundRect(new RectangleF(x, y, w, h), Math.Min(r, Math.Min(w, h) / 2 - 0.01f))) using (var b = new SolidBrush(c)) g.FillPath(b, p);
        }
        static void Dot(Graphics g, float cx, float cy, float r, Color c) { using (var b = new SolidBrush(c)) g.FillEllipse(b, cx - r, cy - r, r * 2, r * 2); }
        static void Tri(Graphics g, float cx, float top, float half, float h, Color c) { using (var b = new SolidBrush(c)) g.FillPolygon(b, new[] { new PointF(cx, top), new PointF(cx - half, top + h), new PointF(cx + half, top + h) }); }
        static void Glyph(Graphics g, bool ko, float cx, float cy, float h, Color c, Pen outline = null)
        {
            string text = ko ? "한" : "A", font = ko ? "Malgun Gothic" : "Segoe UI";
            using (var b = new SolidBrush(c))
            {
                if (outline != null) { Art.FillGlyph(g, text, font, FontStyle.Bold, new RectangleF(cx - h, cy - h / 2, h * 2, h), 1f, b, outline); return; }
                // 바탕이 있으면 외곽선을 채우지 않고 글자로 그림: 획이 픽셀에 맞아 작은 크기·어떤 배율에서도 또렷함
                using (var ff = new FontFamily(font))
                using (var path = new GraphicsPath())
                {
                    path.AddString(text, ff, (int)FontStyle.Bold, 100f, PointF.Empty, StringFormat.GenericTypographic);
                    RectangleF bb = path.GetBounds();
                    float px = (float)Math.Round(h * 100 / bb.Height), half;
                    using (Matrix m = g.Transform) half = m.OffsetX;   // 창을 반 픽셀 옮겨 그릴 때도 글자는 온전한 픽셀에
                    g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.SystemDefault;
                    using (var f = new Font(ff, px, FontStyle.Bold, GraphicsUnit.Pixel))
                    {
                        RectangleF ink = InkBox(text, f);
                        g.DrawString(text, f, b, (float)Math.Round(cx - ink.X - ink.Width / 2 + half) - half, (float)Math.Round(cy - ink.Y - ink.Height / 2), StringFormat.GenericTypographic);
                    }
                }
            }
        }

        /// <summary>실제로 찍히는 픽셀 범위 (그릴 자리 기준). 픽셀에 맞춰 다듬은 글자는 외곽선 계산과 1픽셀쯤 달라서 직접 잼</summary>
        static RectangleF InkBox(string text, Font f)
        {
            int n = (int)f.Size, l = n * 3, t = n * 3, r = 0, d = 0;
            using (var bmp = new Bitmap(n * 3, n * 3))
            {
                using (Graphics g = Graphics.FromImage(bmp))
                {
                    g.Clear(Color.Black);
                    g.PixelOffsetMode = PixelOffsetMode.Half;
                    g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.SystemDefault;
                    g.DrawString(text, f, Brushes.White, n, n, StringFormat.GenericTypographic);
                }
                for (int y = 0; y < bmp.Height; y++)
                    for (int x = 0; x < bmp.Width; x++)
                        if (bmp.GetPixel(x, y).G > 90) { l = Math.Min(l, x); r = Math.Max(r, x + 1); t = Math.Min(t, y); d = Math.Max(d, y + 1); }
            }
            return RectangleF.FromLTRB(l - n, t - n, r - n, d - n);
        }

        /// <summary>납작한 알약에 꼬리를 한 줄로 이은 말풍선. 꼬리 끝은 위 가운데 (0 높이), top 은 몸통 윗끝</summary>
        static GraphicsPath Pill(float w, float h, float top, float k)
        {
            var p = new GraphicsPath();
            float cx = w / 2, d = h - top - 0.02f, tip = 0.8f * k, side = 3.3f * k, root = 5.4f * k, sy = top * 0.84f;
            p.AddArc(0, top, d, d, 180, 90);
            p.AddBezier(cx - root, top, cx - 4.2f * k, top, cx - 3.9f * k, top, cx - side, sy);
            p.AddBezier(cx - tip, tip * 0.8f, cx - tip * 0.4f, 0, cx + tip * 0.4f, 0, cx + tip, tip * 0.8f);
            p.AddBezier(cx + side, sy, cx + 3.9f * k, top, cx + 4.2f * k, top, cx + root, top);
            p.AddArc(w - d, top, d, d, 270, 90);
            p.AddArc(w - d, h - d, d, d, 0, 90);
            p.AddArc(0, h - d, d, d, 90, 90);
            p.CloseFigure();
            return p;
        }

        /// <param name="width">그릴 칸의 폭 (픽셀). 가운데가 캐럿 자리</param>
        /// <param name="above">캐럿 위에 놓임: 꼬리와 화살표를 아래로 뒤집음</param>
        public static void Paint(Graphics g, int id, bool ko, float width, float k, bool above = false)
        {
            float cx = width / 2, height = (float)Math.Round(Box(id).Height * k);
            GraphicsState was = g.Save();
            if (above && (id == 4 || id == 7)) { g.TranslateTransform(0, height); g.ScaleTransform(1, -1); }
            Color main = ko ? Art.Blue : Dark;
            switch (id)
            {
                case 1:   // 키보드 키: 한글은 파란 키, 영문은 흰 키
                    RectangleF top = Art.Key(g, new RectangleF(0, 0, width, (float)Math.Round(19 * k)), Art.Blue, !ko);   // 트레이 아이콘과 같은 모양
                    Glyph(g, ko, cx, top.Height / 2, (ko ? 10.8f : 9.8f) * k, ko ? Color.White : Ink);
                    break;
                case 4:   // 말풍선: 꼬리가 캐럿을 가리킴
                    float bodyTop = (float)Math.Round(3.5f * k), mid = (bodyTop + height) / 2;
                    using (var p = Pill(width, height, bodyTop, k)) using (var b = new SolidBrush(ko ? Art.Blue : Art.Slate)) g.FillPath(b, p);
                    g.Restore(was); was = g.Save();   // 글자는 뒤집지 않음
                    Glyph(g, ko, cx, above ? height - mid : mid, (ko ? 9.6f : 8.6f) * k, Color.White);
                    break;
                case 5:   // 글자만: 어떤 바탕에서도 보이게 흰 테두리
                    using (var pen = new Pen(Color.White, 3 * k) { LineJoin = LineJoin.Round }) Glyph(g, ko, cx, 8 * k, 12 * k, main, pen);
                    break;
                case 6:   // 밑줄: 한글은 길고 파랑, 영문은 짧고 회색
                    float w = ko ? width - 1.6f * k : 7 * k;
                    Round(g, cx - w / 2 - 0.8f * k, 0, w + 1.6f * k, 5 * k, 2.5f * k, Color.White);
                    Round(g, cx - w / 2, 0.8f * k, w, 3.4f * k, 1.7f * k, ko ? Art.Blue : Gray);
                    break;
                case 7:   // 작은 화살표
                    Tri(g, cx, 0, 6.4f * k, 9 * k, Color.White);
                    Tri(g, cx, 1.6f * k, 4.7f * k, 6.5f * k, ko ? Art.Blue : Gray);
                    break;
                default:   // 점과 고리: 한글은 꽉 찬 점, 영문은 빈 고리
                    Dot(g, cx, 5 * k, width / 2, Color.White);
                    Dot(g, cx, 5 * k, width / 2 - 0.8f * k, main);
                    if (!ko) Dot(g, cx, 5 * k, 2.1f * k, Color.White);
                    break;
            }
            g.Restore(was);
        }
    }

    sealed class ConvRecord
    {
        public Decision D;
        public string Tail = "";      // 끝에 붙은 숫자/기호
        public string Trigger = "";   // 변환을 일으킨 키가 입력한 글자
        public bool Undoable;
        public bool Undone;
        public bool Manual;           // "지금 바로 변환" 단축키로 바뀜
        public string Before { get { return D.Original + Tail; } }
        public string After { get { return D.Converted + Tail; } }
    }

    // ───────────────────────── 트레이 앱 ─────────────────────────
    sealed class TrayApp : ApplicationContext
    {
        public readonly Settings S = new Settings();
        public readonly Detector Detector = Words.NewDetector();
        public readonly IgnoreStore Ignore;
        public readonly ForceStore Force;
        public readonly Engine Engine;
        public readonly List<ConvRecord> Recent = new List<ConvRecord>();
        public string GuardReason;
        public int RecentVersion, IgnoreVersion;
        public readonly Guard guard = new Guard();
        public bool CursorFeatureRunning { get { return running && (S.HideIdle || S.HideTyping); } }
        readonly CursorHider cursor = new CursorHider();
        readonly NotifyIcon tray = new NotifyIcon();
        readonly System.Windows.Forms.Timer timer = new System.Windows.Forms.Timer();
        readonly MessageWindow msgWindow;
        readonly Control invoker = new Control();
        Toast toast, previewTip;
        readonly UndoCounter undoCounter = new UndoCounter();
        CaretMark caretMark;
        volatile bool caretMoved;   // 지난 확인 이후 키를 치거나 클릭함 (캐럿을 접근성 정보로 다시 찾을 때)
        MainForm form;
        HelpForm help;
        ToolStripMenuItem miPause;
        IntPtr iconHandle = IntPtr.Zero;
        AppState iconState = (AppState)(-1);
        string trayText;
        int tick;
        bool running, cursorPending, selBusy;

        // 화면에 뭔가 띄우는 일은 "나중에" 처리: 타이머 메시지는 키 입력보다 늦게 처리되므로
        // 이 프로그램이 보낸 키 입력(변환)이 먼저 끝난 뒤에 알림 창이 뜸 (연습장처럼 이 프로그램 창에서 칠 때 중요)
        readonly Queue<MethodInvoker> later = new Queue<MethodInvoker>();
        readonly System.Windows.Forms.Timer laterTimer = new System.Windows.Forms.Timer { Interval = 15 };
        readonly System.Windows.Forms.Timer keepTimer = new System.Windows.Forms.Timer { Interval = 80 };
        readonly System.Windows.Forms.Timer caretTimer = new System.Windows.Forms.Timer { Interval = 15 };
        string pendingPreview;
        bool previewQueued;

        const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        const string AppName = "HanEngAuto";

        public TrayApp(bool showWindow)
        {
            Directory.CreateDirectory(Paths.Dir);
            FixStartupPath();
            invoker.CreateControl();
            IntPtr dummy = invoker.Handle;
            S.Load();
            Detector.Level = S.Level;
            Ignore = new IgnoreStore(Detector.Ignore);
            Ignore.ReloadIfChanged();
            Force = new ForceStore(Detector);
            Force.ReloadIfChanged();
            WordCheck.Warm();
            Engine = new Engine(S, Detector, Ignore, undoCounter);

            laterTimer.Tick += delegate
            {
                laterTimer.Stop();
                while (later.Count > 0)
                {
                    MethodInvoker a = later.Dequeue();
                    try { a(); } catch (Exception ex) { Paths.Write("later: " + ex); }
                }
            };

            // 후킹 콜백 안에서는 무거운 일을 하지 않도록 UI 작업은 나중으로 미룸
            Engine.Converted += delegate (ConvRecord r) { Later(delegate { OnConverted(r); }); };
            Engine.PreviewChanged += delegate (string p)
            {
                pendingPreview = p;
                if (previewQueued) return;
                previewQueued = true;
                Later(delegate { previewQueued = false; ShowPreview(pendingPreview); });
            };
            Engine.ImeWarning += delegate
            {
                Later(delegate
                {
                    Toasts();
                    Say("한국어 입력기가 아니에요", "Win + Space 로 '한국어'를 고르면 자동 변환이 동작합니다", 3500);
                });
            };
            Engine.SelectionRequested += delegate (bool toggleIfEmpty) { Later(delegate { ConvertSelection(toggleIfEmpty); }); };
            // 클릭하고 0.08초 뒤에 바로 한/영 맞추기 확인 (0.15초 주기 타이머를 기다리지 않음)
            keepTimer.Tick += delegate { keepTimer.Stop(); if (running) { try { Engine.Tick(); } catch (Exception ex) { Paths.Write("keep: " + ex); } } };
            Engine.Clicked += delegate { keepTimer.Stop(); keepTimer.Start(); };
            Engine.OwnPopupAt = OwnPopupAt;
            Engine.Clicked += delegate { caretMoved = true; };
            Engine.Typed += delegate
            {
                caretMoved = true;
                if (S.HideTyping && running && !cursor.IsHidden && !cursorPending)
                {
                    cursorPending = true;
                    invoker.BeginInvoke((MethodInvoker)delegate { cursorPending = false; cursor.Hide(); });
                }
            };
            Engine.MouseMoved += delegate (int x, int y)
            {
                if (cursor.IsHidden && !cursorPending)
                {
                    cursorPending = true;
                    invoker.BeginInvoke((MethodInvoker)delegate { cursorPending = false; cursor.Moved(); });
                }
            };

            var menu = new ContextMenuStrip();
            menu.Items.Add(new ToolStripMenuItem(AppInfo.Title) { Enabled = false });
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add(new ToolStripMenuItem("설정 열기", null, delegate { ShowWindow(); }) { Font = new Font(menu.Font, FontStyle.Bold) });
            menu.Items.Add(new ToolStripMenuItem("사용 설명서", null, delegate { ShowHelp(null); }));
            miPause = new ToolStripMenuItem("일시 정지", null, delegate { SetEnabled(!S.Enabled); });
            menu.Items.Add(miPause);
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add(new ToolStripMenuItem("문제 진단 저장...", null, delegate { SaveDiagnosis(null); }));
            menu.Items.Add(new ToolStripMenuItem("종료", null, delegate { ExitThread(); }));
            menu.Opening += delegate { miPause.Checked = !S.Enabled; };

            tray.ContextMenuStrip = menu;
            tray.MouseClick += delegate (object s, MouseEventArgs e) { if (e.Button == MouseButtons.Left) ShowWindow(); };
            tray.Visible = true;

            msgWindow = new MessageWindow(delegate { ShowWindow(); });
            SystemEvents.SessionEnding += delegate { CursorHider.Restore(); };

            timer.Interval = 150;
            timer.Tick += delegate { OnTick(); };
            timer.Start();
            OnTick();
            caretTimer.Tick += delegate { CaretTick(); };

            if (showWindow) ShowWindow();

        }

        /// <summary>입력 위치 표시는 빨리 따라가야 해서 0.015초마다 (기본 캐럿 읽기는 가벼움, 접근성 조회는 키를 칠 때만)</summary>
        void CaretTick()
        {
            try
            {
                if (running && S.CaretMark > 0)
                {
                    if (caretMark == null || caretMark.IsDisposed) caretMark = CaretMark.Create();
                    bool moved = caretMoved; caretMoved = false;
                    Engine.RefreshModeAfterKey();
                    var avoid = new List<Rectangle>(2);
                    if (toast != null && !toast.IsDisposed && toast.IsShowing) avoid.Add(toast.Placed);
                    if (previewTip != null && !previewTip.IsDisposed && previewTip.IsShowing) avoid.Add(previewTip.Placed);
                    caretMark.Update(S.CaretMark, Engine.CachedMode, invoker, moved, avoid);
                }
                else
                {
                    if (caretMark != null && !caretMark.IsDisposed) caretMark.HideNow();
                    caretTimer.Stop();   // 다시 필요해지면 OnTick 이 켬
                }
            }
            catch (Exception ex) { Paths.Write("caretmark: " + ex); }
        }

        void Later(MethodInvoker a)
        {
            later.Enqueue(a);
            laterTimer.Start();
        }

        /// <summary>창을 닫은 뒤 쓰지 않는 메모리를 Windows 에 돌려줌</summary>
        static void TrimMemory()
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
        }

        public void AddIgnore(string w)
        {
            Force.RemoveKeys(IgnoreStore.Normalize(w));
            Ignore.Add(w);
            IgnoreVersion++;
        }

        public void AddForce(string w)
        {
            Ignore.Remove(ForceStore.Keys(w));
            Force.Add(w);
            IgnoreVersion++;
        }

        public AppState State
        {
            get
            {
                if (!S.Enabled) return AppState.Paused;
                if (GuardReason != null) return AppState.Guarded;
                if (!Engine.Active) return AppState.NotKorean;   // 후킹이 막힘: 한/영을 알아도 아무것도 못 함
                return Engine.CachedMode == 1 ? AppState.Hangul : Engine.CachedMode == 0 ? AppState.English : AppState.NotKorean;
            }
        }

        /// <summary>지금 동작하는지, 아니면 왜 안 하는지 (설정 창 위쪽·트레이·진단 파일이 같이 씀)</summary>
        public string StatusText
        {
            get
            {
                if (!S.Enabled) return "일시 정지됨";
                if (GuardReason != null) return "자동 일시 정지됨 · " + GuardReason;
                if (!Engine.Active) return "동작 못 함 · 보안 프로그램 등이 키보드 감시를 막고 있음";
                if (Engine.CachedMode == 1) return "동작 중 · 지금 한글 모드";
                if (Engine.CachedMode == 0) return "동작 중 · 지금 영문 모드";
                return "대기 중 · " + (Ime.Why ?? "확인 중");
            }
        }

        // 상태가 바뀐 기록 (진단 파일용, 메모리에만). 설정 창을 여는 순간 원래 창의 상태는 안 보이게 되므로 남겨 둠. 창 종류만 적고 제목·친 글자는 적지 않음
        readonly List<string> statusLog = new List<string>();
        string lastStatus;

        void LogStatus()
        {
            var cls = new StringBuilder(64);
            Native.GetClassName(Native.GetForegroundWindow(), cls, cls.Capacity);
            string s = StatusText + "  [창 종류: " + cls + "]";
            if (s == lastStatus) return;
            lastStatus = s;
            statusLog.Add(DateTime.Now.ToString("HH:mm:ss ") + s);
            if (statusLog.Count > 60) statusLog.RemoveAt(0);
        }

        string DiagnosisText()
        {
            var sb = new StringBuilder();
            sb.Append(AppInfo.Title).Append(" 문제 진단 ").Append(DateTime.Now.ToString("yyyy-MM-dd HH:mm")).Append("\r\n");
            object build = Registry.GetValue(@"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber", null);
            object net = Registry.GetValue(@"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full", "Release", null);
            sb.Append("Windows 빌드 ").Append(build).Append(", .NET ").Append(net).Append(", ").Append(IntPtr.Size * 8).Append("비트, 관리자 권한: ").Append(Elevation.IsAdmin ? "예" : "아니요").Append("\r\n");
            sb.Append("설치된 키보드: ").Append(Ime.Layouts()).Append("\r\n");
            sb.Append("키보드 감시: ").Append(Engine.Active ? "켜짐" : "꺼짐").Append(", 끊겨서 다시 연결한 횟수: ").Append(Engine.Rehooks).Append("\r\n");
            sb.Append("화면 글자로 한/영을 바로잡은 횟수: ").Append(Engine.ModeFixes).Append("\r\n");
            sb.Append("이번 실행에서 바꾼 단어 수: ").Append(RecentVersion).Append("\r\n");
            sb.Append("자동 변환: ").Append(S.AutoConvert).Append(", 안티치트 멈춤: ").Append(S.AcGuard).Append(", 전체 화면 멈춤: ").Append(S.FullscreenGuard).Append(", 게임 멈춤: ").Append(S.WinGames).Append("\r\n");
            sb.Append("\r\n[상태 기록]\r\n").Append(string.Join("\r\n", statusLog)).Append("\r\n");
            return sb.ToString();
        }

        public void SaveDiagnosis(IWin32Window owner)
        {
            using (var dlg = new SaveFileDialog { Filter = "진단 파일 (*.txt)|*.txt", FileName = "한영자동전환_진단_" + DateTime.Now.ToString("yyyyMMdd_HHmm") + ".txt" })
            {
                if (dlg.ShowDialog(owner) != DialogResult.OK) return;
                try { File.WriteAllText(dlg.FileName, DiagnosisText(), Encoding.UTF8); }
                catch (Exception ex) { MessageBox.Show(owner, "저장하지 못했습니다.\n" + ex.Message, "문제 진단", MessageBoxButtons.OK, MessageBoxIcon.Warning); }
            }
        }

        void OnTick()
        {
            try
            {
                Detector.Level = S.Level;
                GuardReason = guard.Check(S);
                running = S.Enabled && GuardReason == null;
                Engine.SetActive(running);
                if (running && S.CaretMark > 0) caretTimer.Start();
                if (running) Engine.Tick();
                else { HidePopups(); }
                cursor.Tick(S, running);
                PasswordWatch.Watch(running);
                UpdateIcon();
                LogStatus();
                if (++tick % 20 == 0)
                {
                    bool a = Ignore.ReloadIfChanged(), b = Force.ReloadIfChanged();
                    if (a || b) IgnoreVersion++;
                }
                if (form != null && !form.IsDisposed && form.Visible) form.RefreshAll();
            }
            catch (Exception ex) { Paths.Write("tick: " + ex); }
        }

        void HidePopups()
        {
            if (previewTip != null && !previewTip.IsDisposed) previewTip.HideNow();
            if (toast != null && !toast.IsDisposed) toast.HideNow();   // 멈춘 동안에는 되돌릴 수 없음
        }

        // ── 입력 위치 (팝업을 바꿀 단어 바로 아래에 띄우기 위함) ──
        Rectangle? anchor;
        IntPtr anchorFocus;
        DateTime anchorTime;
        string shownPreview;

        /// <summary>입력 위치를 구해서 use 호출. fresh 가 아니면 같은 입력칸에서 최근에 구한 위치를 다시 씀 (단어 시작 위치 유지)</summary>
        void WithAnchor(bool fresh, Action<Rectangle?> use)
        {
            IntPtr focus = CaretFinder.FocusWindow();
            if (!fresh && anchorFocus == focus && (DateTime.Now - anchorTime).TotalSeconds < 8) { use(anchor); return; }
            CaretFinder.Find(invoker, delegate (Rectangle? r)
            {
                anchor = r; anchorFocus = focus; anchorTime = DateTime.Now;
                use(r);
            });
        }

        void OnConverted(ConvRecord r)
        {
            if (r.Undone) IgnoreVersion++;
            else
            {
                Recent.Insert(0, r);
                if (Recent.Count > 50) Recent.RemoveAt(Recent.Count - 1);
            }
            RecentVersion++;
            ShowPreview(null);

            if (S.Notify == 0) return;
            string small = r.Undone ? "되돌림" + (Engine.LastLearnText != null ? " · " + Engine.LastLearnText : "") : r.Before;
            // 미리보기를 띄울 때 구한 위치(단어 시작) 바로 아래에 띄움
            WithAnchor(false, delegate (Rectangle? at)
            {
                if (!running) return;   // 위치를 찾는 사이에 멈췄음
                Toasts();
                Action undo = r.Undone ? (Action)null : delegate
                {
                    if (!running || !Engine.UndoRecord(r))
                    {
                        Toasts();
                        Say("되돌릴 수 없어요", "그 뒤로 글자를 더 쳤거나 다른 곳을 눌렀어요", 2200, at);
                    }
                };
                toast.Popup(S.Notify, Theme.WantDark(S.ThemeMode), r.Undone ? Pop.Undone : Pop.Done, r.Undone ? r.Before : r.After, small, 1600, at, undo);
            });
        }

        /// <summary>안내 두 줄. 쓰고 있는 모양을 따름</summary>
        void Say(string main, string small, int ms, Rectangle? at = null)
        {
            toast.Popup(S.Notify > 0 ? S.Notify : S.Preview, Theme.WantDark(S.ThemeMode), Pop.Message, main, small, ms, at);
        }

        /// <summary>알림·미리보기 창을 (없으면) 만들고, 서로 겹치지 않게 짝지음</summary>
        void Toasts()
        {
            if (toast == null || toast.IsDisposed) toast = new Toast { Text = "변환 알림" };       // 제목은 화면에 안 보임 (자동 시험이 창을 찾는 데 씀)
            if (previewTip == null || previewTip.IsDisposed) previewTip = new Toast { Text = "미리보기" };
            toast.Avoid = previewTip;
            previewTip.Avoid = toast;
        }

        /// <summary>엔진의 마우스 후킹용: 이 화면 좌표(실제 픽셀)가 떠 있는 알림·미리보기 위인지</summary>
        bool OwnPopupAt(int x, int y)
        {
            var pt = new Point(x, y);
            return (toast != null && !toast.IsDisposed && toast.IsShowing && toast.Placed.Contains(pt))
                || (previewTip != null && !previewTip.IsDisposed && previewTip.IsShowing && previewTip.Placed.Contains(pt));
        }

        void ShowPreview(string p)
        {
            if (p == null || S.Preview == 0 || !running)
            {
                shownPreview = null;
                if (previewTip != null && !previewTip.IsDisposed) previewTip.HideNow();
                return;
            }
            bool first = shownPreview == null;   // 새 단어의 첫 미리보기면 입력 위치를 새로 구함
            shownPreview = p;
            WithAnchor(first, delegate (Rectangle? at)
            {
                if (shownPreview == null) return;   // 위치를 찾는 사이에 단어가 끝났음
                Toasts();
                previewTip.Popup(S.Preview, Theme.WantDark(S.ThemeMode), Pop.Preview, shownPreview, S.TriggerKeys.Count > 0 ? S.TriggerKeys[0].ToString() : null, 0, at,
                    delegate { if (running) Engine.SkipWord(); },      // ×: 이 단어는 안 바꿈
                    delegate { if (running) Engine.ConvertNow(); });   // 본문: 지금 바로 바꿈
            });
        }

        // ── 선택한 글 통째로 변환 (클립보드 이용, 끝나면 원래 클립보드로 되돌림) ──
        void ConvertSelection(bool toggleIfEmpty = false)
        {
            if (selBusy || !running) return;
            selBusy = true;
            try
            {
                bool savedOk;
                DataObject saved = SaveClipboard(out savedOk);
                uint seq0 = Native.GetClipboardSequenceNumber();

                var copy = new Input();
                List<int> held = Engine.ReleaseModifiers(copy);
                copy.Down(0xA2); copy.Key(0x43); copy.Up(0xA2);   // Ctrl+C
                Engine.RestoreModifiers(copy, held);
                copy.Send();

                string text = null;
                var sw = Stopwatch.StartNew();
                // 한/영 키로 부른 경우: 선택한 글이 없으면 빨리 한/영 전환으로 넘어가야 해서 짧게 기다림 (복사는 보통 0.1초 안에 끝남)
                while (sw.ElapsedMilliseconds < (toggleIfEmpty ? 250 : 800))
                {
                    Application.DoEvents();   // 이 프로그램 창(연습장)에서 복사하는 경우도 처리되도록
                    Thread.Sleep(15);
                    if (Native.GetClipboardSequenceNumber() != seq0)
                    {
                        Thread.Sleep(30);
                        try { if (Clipboard.ContainsText()) text = Clipboard.GetText(); } catch { }
                        break;
                    }
                }

                if (Engine.TestMode) Paths.Write("sel toggleIfEmpty=" + toggleIfEmpty + " text=" + (text == null ? "null" : "'" + text + "'") + " seqChanged=" + (Native.GetClipboardSequenceNumber() != seq0));
                if (string.IsNullOrEmpty(text))
                {
                    if (savedOk) RestoreClipboard(saved);
                    if (toggleIfEmpty)
                    {
                        // 한/영 키로 불렀는데 선택한 글이 없음 → 원래 한/영 키처럼 전환만
                        Engine.UserToggledMode();   // 직접 한/영을 누른 것과 같게 처리
                        var toggle = new Input();
                        toggle.Key(0x15);
                        toggle.Send();
                        return;
                    }
                    Toasts();
                    Say("선택한 글이 없어요", "글을 드래그로 선택한 뒤 단축키를 누르세요", 2200);
                    return;
                }

                bool toHangul;
                string converted;
                lock (Detector.Ignore) converted = Detector.ConvertSelection(text, out toHangul);
                if (converted == text) { if (savedOk) RestoreClipboard(saved); return; }

                try { Clipboard.SetDataObject(new DataObject(DataFormats.UnicodeText, converted), true, 5, 40); }
                catch (Exception ex) { Paths.Write("clipboard: " + ex.Message); if (savedOk) RestoreClipboard(saved); return; }

                uint ours = Native.GetClipboardSequenceNumber();
                var paste = new Input();
                List<int> held2 = Engine.ReleaseModifiers(paste);
                paste.Down(0xA2); paste.Key(0x56); paste.Up(0xA2);   // Ctrl+V
                int mode = Ime.GetMode(), target = toHangul ? 1 : 0;
                if (mode >= 0 && mode != target) paste.Key(0x15);    // 바꾼 언어로 한/영 전환
                Engine.RestoreModifiers(paste, held2);
                paste.Send();

                if (savedOk)
                {
                    // 붙여넣기가 끝날 시간을 준 뒤 원래 클립보드로 되돌림
                    var t = new System.Windows.Forms.Timer { Interval = 600 };
                    t.Tick += delegate { t.Stop(); t.Dispose(); if (Native.GetClipboardSequenceNumber() == ours) RestoreClipboard(saved); };   // 그 사이 사용자가 새로 복사했으면 그대로 둠
                    t.Start();
                }

                if (S.Notify > 0)
                {
                    WithAnchor(true, delegate (Rectangle? at)
                    {
                        Toasts();
                        toast.Popup(S.Notify, Theme.WantDark(S.ThemeMode), Pop.Done, Shorten(converted), Shorten(text), 1800, at);
                    });
                }
            }
            catch (Exception ex) { Paths.Write("selection: " + ex); }
            finally { selBusy = false; }
        }

        static string Shorten(string s)
        {
            s = s.Replace("\r", " ").Replace("\n", " ");
            return s.Length > 24 ? s.Substring(0, 24) + "…" : s;
        }

        static DataObject SaveClipboard(out bool ok)
        {
            ok = false;
            try
            {
                IDataObject d = Clipboard.GetDataObject();
                var copy = new DataObject();
                if (d != null)
                {
                    foreach (string f in d.GetFormats(false))
                    {
                        try { object o = d.GetData(f, false); if (o != null) copy.SetData(f, false, o); }
                        catch { }
                    }
                }
                ok = true;
                return copy;
            }
            catch { return null; }
        }

        static void RestoreClipboard(DataObject d)
        {
            try
            {
                if (d == null || d.GetFormats().Length == 0) Clipboard.Clear();
                else Clipboard.SetDataObject(d, true, 5, 40);
            }
            catch (Exception ex) { Paths.Write("clipboard restore: " + ex.Message); }
        }

        // ── 설정 백업 / 가져오기 ──
        static readonly string[][] BackupFiles =
        {
            new[] { "settings", Paths.Settings }, new[] { "ignore", Paths.Ignore },
            new[] { "force", Paths.Force }, new[] { "undo_counts", Paths.UndoCounts }
        };

        public void ExportSettings(IWin32Window owner)
        {
            S.Save();
            using (var dlg = new SaveFileDialog { Filter = "설정 백업 파일 (*.txt)|*.txt", FileName = "한영자동전환_설정_" + DateTime.Now.ToString("yyyyMMdd") + ".txt" })
            {
                if (dlg.ShowDialog(owner) != DialogResult.OK) return;
                try
                {
                    var sb = new StringBuilder();
                    sb.Append("# ").Append(AppInfo.Title).Append(" 설정 백업 ").Append(DateTime.Now.ToString("yyyy-MM-dd HH:mm")).Append("\r\n");
                    foreach (string[] f in BackupFiles)
                    {
                        sb.Append('[').Append(f[0]).Append("]\r\n");
                        if (File.Exists(f[1]))
                            foreach (string line in File.ReadAllLines(f[1], Encoding.UTF8))
                                if (!line.StartsWith("[")) sb.Append(line).Append("\r\n");
                    }
                    File.WriteAllText(dlg.FileName, sb.ToString(), Encoding.UTF8);
                    MessageBox.Show(owner, "설정, 단어 목록, 단축키를 저장했습니다.\n" + dlg.FileName, "설정 백업", MessageBoxButtons.OK, MessageBoxIcon.Information);
                }
                catch (Exception ex) { MessageBox.Show(owner, "저장하지 못했습니다.\n" + ex.Message, "설정 백업", MessageBoxButtons.OK, MessageBoxIcon.Warning); }
            }
        }

        public void ImportSettings(IWin32Window owner)
        {
            using (var dlg = new OpenFileDialog { Filter = "설정 백업 파일 (*.txt)|*.txt|모든 파일 (*.*)|*.*" })
            {
                if (dlg.ShowDialog(owner) != DialogResult.OK) return;
                try
                {
                    var sections = new Dictionary<string, StringBuilder>();
                    StringBuilder cur = null;
                    foreach (string line in File.ReadAllLines(dlg.FileName, Encoding.UTF8))
                    {
                        if (line.StartsWith("[") && line.EndsWith("]")) { cur = new StringBuilder(); sections[line.Substring(1, line.Length - 2)] = cur; continue; }
                        if (cur != null) cur.Append(line).Append("\r\n");
                    }
                    if (!sections.ContainsKey("settings"))
                    {
                        MessageBox.Show(owner, "이 프로그램의 설정 백업 파일이 아닙니다.", "설정 가져오기", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                        return;
                    }
                    if (MessageBox.Show(owner, "지금 설정과 단어 목록을 백업 파일 내용으로 바꿉니다. 계속할까요?", "설정 가져오기",
                            MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes) return;
                    foreach (string[] f in BackupFiles)
                    {
                        StringBuilder content;
                        if (sections.TryGetValue(f[0], out content)) Paths.Save(f[1], content.ToString());
                    }
                    S.Load();
                    Detector.Level = S.Level;
                    Ignore.ReloadIfChanged();
                    Force.ReloadIfChanged();
                    undoCounter.Load();
                    IgnoreVersion++;
                    OnTick();
                    MainForm old = form;
                    form = null;   // 먼저 떼어 놓음: '창을 닫아도 계속 실행'이 꺼진 설정이면 창을 닫을 때 프로그램이 끝나 버렸음
                    ShowWindow();
                    if (old != null && !old.IsDisposed) old.Close();
                    MessageBox.Show(form, "설정을 가져왔습니다.", "설정 가져오기", MessageBoxButtons.OK, MessageBoxIcon.Information);
                }
                catch (Exception ex) { Paths.Write("import: " + ex); MessageBox.Show(owner, "설정을 가져오지 못했습니다.\n" + ex.Message, "설정 가져오기", MessageBoxButtons.OK, MessageBoxIcon.Warning); }
            }
        }

        public void ShowWindow() { ShowWindow(0, null); }

        /// <summary>설정 창 열기. 모니터별 배율 창으로 만들어서, 배율이 다른 모니터에서도 선명하게 보임</summary>
        /// <param name="topLeft">창 왼쪽 위를 둘 자리 (null 이면 center 모니터 가운데)</param>
        public void ShowWindow(int page, Point? center, Point? topLeft = null)
        {
            if (form == null || form.IsDisposed)
            {
                using (Dpi.PerMonitor())
                {
                    MainForm f = new MainForm(this, page, center, topLeft);
                    f.FormClosed += delegate
                    {
                        if (form != f) return;   // 배율이 다른 모니터로 옮겨 다시 만든 경우
                        form = null;
                        if (!S.CloseToTray && !exiting) { ExitThread(); return; }   // '창을 닫아도 트레이에서 계속 실행'을 끄면 종료
                        invoker.BeginInvoke((MethodInvoker)TrimMemory);   // 닫으면 창을 완전히 해제
                    };
                    form = f;
                    form.Show();
                }
            }
            else form.Show();
            if (form.WindowState == FormWindowState.Minimized) form.WindowState = FormWindowState.Normal;
            form.Activate();
            Updater.Window = () => form;
            Updater.Args = () => "";
            Updater.Quit = ExitThread;
            Updater.AutoCheck();
        }

        /// <summary>화면 색이 바뀌었을 때: 그 색으로 다시 만듦 (같은 메뉴, 같은 자리)</summary>
        public void ReopenWindow(int page)
        {
            MainForm old = form;
            if (old == null || old.IsDisposed) return;
            bool max = old.WindowState == FormWindowState.Maximized;
            Rectangle r = max ? old.RestoreBounds : old.Bounds;
            form = null;
            ShowWindow(page, new Point(r.Left + r.Width / 2, r.Top + r.Height / 2), r.Location);
            if (max) form.WindowState = FormWindowState.Maximized;
            old.Close();
        }

        public void ShowHelp(Form owner)
        {
            if (help == null || help.IsDisposed)
            {
                using (Dpi.PerMonitor())
                {
                    HelpForm h = new HelpForm(this);
                    h.FormClosed += delegate { if (help == h) help = null; };
                    help = h;
                    help.Show();
                }
            }
            else help.Show();
            if (help.WindowState == FormWindowState.Minimized) help.WindowState = FormWindowState.Normal;
            help.Activate();
        }

        public void SetEnabled(bool on)
        {
            S.Enabled = on;
            S.Save();
            OnTick();
        }

        void UpdateIcon()
        {
            string text = AppInfo.Title + " - " + StatusText;
            if (text.Length > 63) text = text.Substring(0, 62) + "…";   // NotifyIcon.Text 는 64자부터 오류
            if (text != trayText) { trayText = text; tray.Text = text; }

            AppState st = State;
            if (st == iconState) return;
            iconState = st;

            Size sz = SystemInformation.SmallIconSize;
            using (var bmp = new Bitmap(sz.Width, sz.Height))
            {
                using (var g = Graphics.FromImage(bmp))
                    Art.StateIcon(g, new RectangleF(0, 0, sz.Width, sz.Height), st);
                IntPtr h = bmp.GetHicon();
                Icon old = tray.Icon;
                tray.Icon = Icon.FromHandle(h);
                if (old != null) old.Dispose();
                if (iconHandle != IntPtr.Zero) Native.DestroyIcon(iconHandle);
                iconHandle = h;
            }
        }

        /// <summary>"Windows 시작 시 실행" 이 켜져 있으면: exe 를 옮겼거나 이름을 바꿨을 때(새 버전) 경로만 고침</summary>
        static void FixStartupPath()
        {
            try
            {
                string v;
                using (var k = Registry.CurrentUser.OpenSubKey(RunKey))
                    v = k == null ? null : k.GetValue(AppName) as string;
                if (v == null) return;   // 꺼져 있음
                string want = StartupCommand();   // 경로만 고침 (Windows 에서 꺼 둔 상태는 그대로)
                if (!string.Equals(v, want, StringComparison.OrdinalIgnoreCase))
                    using (var k = Registry.CurrentUser.CreateSubKey(RunKey))
                        k.SetValue(AppName, want);
            }
            catch (Exception ex) { Paths.Write("startup path: " + ex.Message); }
        }

        /// <summary>
        /// 로그인 때 Windows 가 실행할 명령: %LOCALAPPDATA%\HanEngAuto 의 고정 사본 (사운드 밸런서와 같은 방식). 실행할 때마다 사본을 새로 고침.
        /// 예전엔 받은 exe 경로를 그대로 등록해서, 새 버전으로 바꾸며 옛 파일을 지우면 다음 로그인 때 실행이 안 됐음
        /// (실측: 11-25~11-30 로그인마다 이미 없는 '옛 버전 .exe' 를 실행하려 함).
        /// </summary>
        static string StartupCommand()
        {
            string exe = Application.ExecutablePath;
            string home = Updater.Home;
            string stable = Path.Combine(home, "HanEngAuto.exe");
            try
            {
                if (!string.Equals(Path.GetFullPath(exe), Path.GetFullPath(stable), StringComparison.OrdinalIgnoreCase))
                {
                    Updater.SaveSource(exe);
                    Directory.CreateDirectory(home);
                    var src = new FileInfo(exe);
                    var cur = new FileInfo(stable);
                    if (!cur.Exists || cur.Length != src.Length || cur.LastWriteTimeUtc != src.LastWriteTimeUtc)
                    {
                        string tmp = stable + ".tmp";
                        File.Copy(exe, tmp, true);
                        File.SetLastWriteTimeUtc(tmp, src.LastWriteTimeUtc);
                        if (cur.Exists) File.Delete(stable);
                        File.Move(tmp, stable);
                    }
                    exe = stable;
                }
            }
            catch (Exception ex) { Paths.Write("startup copy: " + ex.Message); }   // 사본이 실행 중이거나 못 쓰면 이 exe 를 그대로 등록
            return "\"" + exe + "\" /tray";
        }

        /// <summary>
        /// 작업 관리자 → 시작 앱 / 설정 → 앱 → 시작프로그램 에서 끈 상태가 저장되는 곳.
        /// 값의 첫 바이트가 홀수(01, 03)면 꺼짐, 짝수(02, 06)면 켜짐. Run 항목이 있어도 꺼져 있으면 Windows 가 실행하지 않음.
        /// </summary>
        const string ApprovedKey = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

        static bool DisabledByWindows()
        {
            using (var k = Registry.CurrentUser.OpenSubKey(ApprovedKey))
            {
                byte[] b = k == null ? null : k.GetValue(AppName) as byte[];
                return b != null && b.Length > 0 && (b[0] & 1) != 0;
            }
        }

        /// <summary>로그인할 때 실제로 실행되는지 (Run 항목이 있고 Windows 시작 앱 목록에서도 켜져 있음)</summary>
        public static bool IsStartup()
        {
            using (var k = Registry.CurrentUser.OpenSubKey(RunKey))
                if (k == null || k.GetValue(AppName) == null) return false;
            return !DisabledByWindows();
        }

        /// <summary>
        /// 시작 프로그램 등록: 레지스트리 Run 항목 하나만 씀 (일반 트레이 프로그램과 같은 방식).
        /// 사용자가 설정 창에서 켜면 Windows 시작 앱 목록의 '사용 안 함'도 '사용'으로 되돌림 (사용자가 직접 켠 것이므로).
        /// v0.10.8 까지는 예약 작업도 숨은 schtasks.exe 로 만들었는데, 키보드 후킹과 합쳐져서
        /// Windows Defender 가 악성 행동(Behavior:Win32/Execution.A!ml)으로 보고 exe 를 삭제했음 → 쓰지 않음.
        /// </summary>
        public static void SetStartup(bool on)
        {
            using (var k = Registry.CurrentUser.CreateSubKey(RunKey))
            {
                if (on) k.SetValue(AppName, StartupCommand());
                else k.DeleteValue(AppName, false);
            }
            using (var k = Registry.CurrentUser.CreateSubKey(ApprovedKey))
            {
                if (on) { if (DisabledByWindows()) k.SetValue(AppName, new byte[] { 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 }, RegistryValueKind.Binary); }
                else k.DeleteValue(AppName, false);
            }
        }

        bool exiting;

        /// <summary>관리자 권한으로 다시 시작 (Windows 확인 창에서 '아니요'면 false, 그대로 계속 실행)</summary>
        public bool RestartElevated()
        {
            if (!Elevation.Relaunch("/restart")) return false;
            ExitThread();
            return true;
        }

        protected override void ExitThreadCore()
        {
            exiting = true;
            timer.Stop();
            caretTimer.Stop();
            laterTimer.Stop();
            Engine.SetActive(false);
            CursorHider.Restore();
            tray.Visible = false;
            tray.Dispose();
            msgWindow.DestroyHandle();
            if (toast != null && !toast.IsDisposed) toast.Dispose();
            if (previewTip != null && !previewTip.IsDisposed) previewTip.Dispose();
            if (caretMark != null && !caretMark.IsDisposed) caretMark.Dispose();
            if (help != null && !help.IsDisposed) help.Close();
            if (form != null && !form.IsDisposed) form.Close();
            if (iconHandle != IntPtr.Zero) Native.DestroyIcon(iconHandle);
            base.ExitThreadCore();
        }
    }

    /// <summary>두 번째 실행 시 "창 띄워줘" 메시지를 받는 보이지 않는 창</summary>
    sealed class MessageWindow : NativeWindow
    {
        readonly MethodInvoker onShow;
        public MessageWindow(MethodInvoker onShow)
        {
            this.onShow = onShow;
            CreateHandle(new CreateParams { Caption = "HanEngAuto_Msg" });
        }
        protected override void WndProc(ref Message m)
        {
            if (m.Msg == Native.ShowMeMessage) onShow();
            base.WndProc(ref m);
        }
    }

    /// <summary>지금 입력 중인 프로그램의 글자 커서(캐럿) 위치</summary>
    static class Caret
    {
        /// <param name="visibleOnly">화면에 보이는 캐럿만 (Qt 등은 입력기 위치용으로 안 보이는 캐럿을 만들어 둠)</param>
        public static bool TryGet(out Rectangle screen, bool visibleOnly = false)
        {
            screen = Rectangle.Empty;
            IntPtr fg = Native.GetForegroundWindow();
            if (fg == IntPtr.Zero) return false;
            uint pid;
            uint tid = Native.GetWindowThreadProcessId(fg, out pid);
            var gti = new Native.GUITHREADINFO();
            gti.cbSize = Marshal.SizeOf(gti);
            if (!Native.GetGUIThreadInfo(tid, ref gti) || gti.hwndCaret == IntPtr.Zero) return false;
            if (visibleOnly && (gti.flags & 1 /*GUI_CARETBLINKING: 보이는 캐럿*/) == 0) return false;   // 측정: 보이는 캐럿은 깜빡임과 상관없이 늘 1, 숨긴 캐럿은 0
            var o = new Native.POINT();
            Native.ClientToScreen(gti.hwndCaret, ref o);
            screen = CaretMath.Stretch(Rectangle.FromLTRB(gti.rcCaret.Left, gti.rcCaret.Top, gti.rcCaret.Right, gti.rcCaret.Bottom), new Point(o.X, o.Y), Dpi.Stretch(gti.hwndCaret));
            if (visibleOnly && !Unclipped(gti.hwndCaret, screen)) return false;
            return true;
        }

        /// <summary>
        /// 캐럿이 입력칸과 그 바깥 창들 안에 실제로 보이는지. 스크롤로 가려진 칸에 포커스가 남아 있으면
        /// (예: 사운드 밸런서의 숫자 칸) 창 아래쪽 엉뚱한 자리에 한/A 표시가 떴음
        /// </summary>
        static bool Unclipped(IntPtr hwnd, Rectangle caret)
        {
            var mid = new Point(caret.Left, caret.Top + caret.Height / 2);
            IntPtr desk = Native.GetDesktopWindow();
            // 입력칸 자신은 빼고 바깥 창들만 (오른쪽 정렬 숫자 칸은 캐럿이 칸 오른쪽 끝 바로 밖에 있음, 실측 +10px)
            for (IntPtr h = Native.GetAncestor(hwnd, 1 /*GA_PARENT*/); h != IntPtr.Zero && h != desk; h = Native.GetAncestor(h, 1))
            {
                Native.RECT r;
                if (!Native.GetWindowRect(h, out r)) return true;
                Rectangle box = Rectangle.FromLTRB(r.Left, r.Top, r.Right, r.Bottom);
                box.Inflate(4, 4);
                if (!box.Contains(mid)) return false;
            }
            return true;
        }

        /// <summary>팝업 위치: 캐럿 아래(위가 넓으면 위), 모르면 화면 오른쪽 아래</summary>
        /// <summary>
        /// 팝업 위치: 입력 중인 글자 바로 아래(아래가 모자라면 위). 입력 위치를 모르면 마우스 커서 옆.
        /// </summary>
        /// <summary>팝업을 붙일 기준: 입력 위치(주어진 것 → 기본 캐럿), 모르면 마우스 커서 (아래쪽에 약간 여유)</summary>
        public static Rectangle Anchor(Rectangle? at)
        {
            Rectangle c;
            if (at.HasValue) return at.Value;
            if (TryGet(out c)) return c;
            Point m = Cursor.Position;
            return new Rectangle(m.X + 12, m.Y, 1, 22);
        }

        /// <summary>
        /// 팝업 위치: 기준(입력 중인 글자) 바로 아래, 아래가 모자라면 위. 그 모니터 안에서만.
        /// 반드시 Dpi.PerMonitor() 안에서 부를 것 (보조 모니터 좌표가 어긋나지 않게)
        /// </summary>
        public static Point Place(Size sz, float k, Rectangle c)
        {
            int gap = (int)(6 * k);
            var p = new Point(c.Left - (int)(10 * k), c.Bottom + gap);
            Rectangle wa = Screen.FromPoint(new Point(c.Left, c.Top)).WorkingArea;
            if (p.Y + sz.Height > wa.Bottom) p.Y = c.Top - sz.Height - gap;
            p.X = Math.Max(wa.Left, Math.Min(p.X, wa.Right - sz.Width));
            p.Y = Math.Max(wa.Top, Math.Min(p.Y, wa.Bottom - sz.Height));
            return p;
        }
    }

    /// <summary>
    /// 모니터마다 배율(DPI)이 다를 때를 위한 도우미.
    /// 이 프로그램은 "시스템 배율" 기준으로 동작해서, 배율이 다른 보조 모니터의 좌표는 Windows 가 환산해 버림 →
    /// 팝업 위치 계산은 잠깐 "모니터별 배율" 모드로 바꿔서 실제 픽셀 좌표로 함.
    /// </summary>
    static class Dpi
    {
        [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
        [DllImport("user32.dll")] static extern IntPtr MonitorFromPoint(Native.POINT pt, uint flags);
        [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr hwnd);
        [DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr mon, int type, out uint x, out uint y);
        static bool supported = true;

        sealed class Scope : IDisposable
        {
            readonly IntPtr old;
            public Scope(IntPtr old) { this.old = old; }
            public void Dispose() { if (old != IntPtr.Zero) try { SetThreadDpiAwarenessContext(old); } catch { } }
        }

        /// <summary>using (Dpi.PerMonitor()) { ... } 안에서는 모든 좌표가 실제 픽셀 기준</summary>
        public static IDisposable PerMonitor()
        {
            IntPtr old = IntPtr.Zero;
            if (supported)
            {
                try { old = SetThreadDpiAwarenessContext((IntPtr)(-4) /*PER_MONITOR_AWARE_V2*/); }
                catch { supported = false; }   // Windows 10 1607 이전
            }
            return new Scope(old);
        }

        /// <summary>배율을 직접 처리하지 않는 창을 Windows 가 늘리거나 줄여 그리는 비율 (직접 처리하는 창은 1)</summary>
        public static double Stretch(IntPtr hwnd)
        {
            try
            {
                uint x, y, own = GetDpiForWindow(hwnd);
                if (own > 0 && GetDpiForMonitor(Native.MonitorFromWindow(Native.GetAncestor(hwnd, 2 /*GA_ROOT*/), 2), 0, out x, out y) == 0 && x > 0) return x / (double)own;
            }
            catch { }   // Windows 10 1607 이전
            return 1;
        }

        /// <summary>
        /// WM_DPICHANGED 처리: 창을 Windows 가 정해 준 자리와 크기로 옮기면서 안의 크기를 바꿈. 다 바뀐 뒤 한 번만 그려서 깜빡이지 않음.
        /// 정해 준 자리를 그대로 써야 끌고 있는 마우스가 제목 표시줄 위에 그대로 있음.
        /// </summary>
        /// <param name="before">창 크기를 바꾸기 전에 할 일 (새 배율을 받음)</param>
        /// <param name="after">바꾼 뒤에 할 일</param>
        public static void Change(Form f, Message m, Action<float> before, Action after)
        {
            Rectangle r = ((Native.RECT)Marshal.PtrToStructure(m.LParam, typeof(Native.RECT))).ToRectangle();
            Theme.DrawOnce(f, delegate
            {
                before((m.WParam.ToInt64() & 0xFFFF) / 96f);
                Native.SetWindowPos(f.Handle, IntPtr.Zero, r.X, r.Y, r.Width, r.Height, 0x14 /*NOZORDER | NOACTIVATE*/);
                after();
            });
        }

        /// <summary>그 점이 있는 모니터의 배율 (1.0 = 100%)</summary>
        public static float ScaleAt(Point p)
        {
            try
            {
                IntPtr mon = MonitorFromPoint(new Native.POINT { X = p.X, Y = p.Y }, 2 /*NEAREST*/);
                uint x, y;
                if (GetDpiForMonitor(mon, 0 /*EFFECTIVE*/, out x, out y) == 0 && x > 0) return x / 96f;
            }
            catch { }
            using (Graphics g = Graphics.FromHwnd(IntPtr.Zero)) return g.DpiX / 96f;
        }

        /// <summary>
        /// 새로 띄우는 창의 자리. topLeft 가 없으면 작업 영역 가운데.
        /// 있으면 그 자리 그대로 (다시 만든 창 — 사용자가 놓은 곳에 둠).
        /// 화면 밖으로 완전히 나가 버리지만 않게 제목 표시줄이 보일 만큼만 맞춤 (작업 영역 안으로 억지로 밀어 넣으면 그것도 '순간이동'처럼 보임)
        /// </summary>
        public static Point Place(Rectangle wa, Size size, Point? topLeft = null)
        {
            if (topLeft == null) return new Point(wa.Left + Math.Max(0, (wa.Width - size.Width) / 2), wa.Top + Math.Max(0, (wa.Height - size.Height) / 2));
            Rectangle vs = SystemInformation.VirtualScreen;
            int keep = Math.Min(120, size.Width);
            int x = Math.Max(vs.Left - size.Width + keep, Math.Min(topLeft.Value.X, vs.Right - keep));
            int y = Math.Max(vs.Top, Math.Min(topLeft.Value.Y, vs.Bottom - 60));
            return new Point(x, y);
        }
    }

    // ───────────────────────── 알림 / 미리보기 팝업 ─────────────────────────
    /// <summary>
    /// 절대 포커스를 가져가지 않는 팝업.
    /// WinForms 의 Show()/TopMost 는 이 프로그램이 앞에 있을 때(연습장 등) 팝업을 활성화해 버려서,
    /// 변환용 키 입력이 팝업으로 가 버리는 문제가 있었음 → Windows 함수로 "활성화 없이" 직접 띄움
    /// </summary>
    class PopupForm : Form
    {
        bool shown;
        public bool IsShowing { get { return shown; } }

        protected override bool ShowWithoutActivation { get { return true; } }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams cp = base.CreateParams;
                cp.ExStyle |= 0x08000000 /*NOACTIVATE*/ | 0x80 /*TOOLWINDOW*/ | 0x8 /*TOPMOST*/ | 0x80000 /*LAYERED: 모서리와 그림자가 반투명*/;
                if (ClickThrough) cp.ExStyle |= 0x20 /*TRANSPARENT: 클릭이 아래 창으로 통과*/;
                return cp;
            }
        }

        /// <summary>true 면 마우스 클릭이 팝업을 통과해 아래 창으로 감 (한/영 표시). 알림·미리보기는 버튼을 눌러야 해서 false</summary>
        protected virtual bool ClickThrough { get { return true; } }

        protected override void WndProc(ref Message m)
        {
            if (m.Msg == 0x21 /*WM_MOUSEACTIVATE*/) { m.Result = (IntPtr)3 /*MA_NOACTIVATE: 눌러도 입력 중인 창의 포커스를 안 뺏음*/; return; }
            base.WndProc(ref m);
        }

        /// <summary>반투명한 그림을 at 자리에 그대로 올림 (at: 실제 픽셀)</summary>
        protected void Layer(Bitmap bmp, Point at)
        {
            IntPtr screen = Native.GetDC(IntPtr.Zero), mem = Native.CreateCompatibleDC(screen), hbmp = bmp.GetHbitmap(Color.FromArgb(0));
            IntPtr old = Native.SelectObject(mem, hbmp);
            try
            {
                var size = new Native.SIZE { cx = bmp.Width, cy = bmp.Height };
                var src = new Native.POINT();
                var dst = new Native.POINT { X = at.X, Y = at.Y };
                var blend = new Native.BLENDFUNCTION { BlendOp = 0, SourceConstantAlpha = 255, AlphaFormat = 1 };
                Native.UpdateLayeredWindow(Handle, screen, ref dst, ref size, mem, ref src, 0, ref blend, 2 /*ULW_ALPHA*/);
            }
            finally { Native.SelectObject(mem, old); Native.DeleteObject(hbmp); Native.DeleteDC(mem); Native.ReleaseDC(IntPtr.Zero, screen); }
        }

        /// <summary>at 위치에 띄움. 창을 직접 옮기는 경우(한/영 표시) WinForms 가 기억한 Location 은 옛 값일 수 있어서 위치를 직접 받음</summary>
        protected void ShowNoActivate(Point at)
        {
            IntPtr h = Handle;   // 창 핸들만 만들고 보이지는 않음
            Native.SetWindowPos(h, (IntPtr)(-1), at.X, at.Y, Width, Height, 0x10 /*NOACTIVATE*/ | 0x40 /*SHOWWINDOW*/);
            Native.ShowWindow(h, 4 /*SW_SHOWNOACTIVATE*/);
            shown = true;
        }

        public void HideNow()
        {
            if (!shown || !IsHandleCreated) return;
            Native.ShowWindow(Handle, 0 /*SW_HIDE*/);
            shown = false;
        }
    }

    enum Pop { Preview, Done, Undone, Message }

    /// <summary>
    /// 변환 알림 / 입력 중 미리보기. 모양 1: 키 카드, 2: 작은 알약, 3: 말풍선. 아이콘 버튼(onIcon: 미리보기는 ×, 알림은 되돌리기 화살표), 본문 클릭(onBody) 을 받음.
    /// 클릭해도 입력 중인 창의 포커스는 그대로 (WS_EX_NOACTIVATE + MA_NOACTIVATE).
    /// Avoid: 같이 떠 있을 수 있는 다른 팝업 — 겹치면 그 아래(모자라면 위)로 비켜서 띄움.
    /// </summary>
    sealed class Toast : PopupForm
    {
        public static readonly string[] Names = { "끄기", "키 카드", "작은 알약", "말풍선" };

        /// <summary>가로로 놓이는 조각 하나. Small 이 있으면 두 줄</summary>
        sealed class Part { public char Kind = 't'; public string Text, Small; public bool Bold, SmallBelow; public Color Ink, SmallInk; public float W; }   // t 글자, k 키, l 세로줄, x ×, u 되돌리기

        readonly System.Windows.Forms.Timer timer = new System.Windows.Forms.Timer();
        readonly List<Part> parts = new List<Part>();
        Font fMain, fBold, fSmall;
        Color fill, line, soft;
        float k = 0f;   // 지금 띄운 모니터의 배율 (모니터마다 다를 수 있음)
        int style, tail, tailX;   // tail: 말풍선 꼬리 높이
        bool tailDown, hoverIcon, hovering;
        Rectangle body;           // 창 안에서 그림자를 뺀 부분 (꼬리 포함)
        RectangleF icon;          // 아이콘 버튼이 눌리는 자리
        Action onIcon, onBody;
        int hideMs;     // 0 이면 계속 보임

        /// <summary>겹치지 않게 비켜 줄 다른 팝업</summary>
        public Toast Avoid;
        /// <summary>마지막으로 띄운 자리 (실제 픽셀 좌표, 그림자 제외)</summary>
        public Rectangle Placed { get; private set; }

        protected override bool ClickThrough { get { return false; } }

        public Toast()
        {
            FormBorderStyle = FormBorderStyle.None;
            ShowInTaskbar = false;
            StartPosition = FormStartPosition.Manual;
            timer.Tick += delegate { timer.Stop(); HideNow(); };
        }

        static float Snap(float v) { return (float)Math.Floor(v + 0.5f); }

        /// <summary>모니터 배율에 맞춰 글꼴을 픽셀 단위로 다시 만듦</summary>
        void UseScale(float scale, float size)
        {
            float px = Snap(size * scale);   // 17.5px 처럼 반 픽셀 크기면 획이 두 픽셀에 걸쳐 번짐 (배율 125% 모니터에서 흐리게 보이던 원인)
            if (Math.Abs(scale - k) < 0.01f && fMain != null && fMain.Size == px) return;
            k = scale;
            DropFonts();
            fMain = new Font("Malgun Gothic", px, GraphicsUnit.Pixel);
            fBold = new Font("Malgun Gothic", px, FontStyle.Bold, GraphicsUnit.Pixel);
            fSmall = new Font("Malgun Gothic", Snap(11 * k), GraphicsUnit.Pixel);
        }

        void DropFonts() { if (fMain != null) { fMain.Dispose(); fBold.Dispose(); fSmall.Dispose(); fMain = null; } }
        protected override void Dispose(bool disposing) { if (disposing) { timer.Dispose(); DropFonts(); } base.Dispose(disposing); }

        static Color C(int rgb) { return Color.FromArgb(unchecked((int)0xFF000000) | rgb); }

        /// <summary>모양과 종류에 맞는 조각들</summary>
        void Build(Pop kind, bool dark, string main, string small, bool button)
        {
            Color ink = C(dark ? 0xF3F5F8 : 0x15181E), muted = C(dark ? 0xA5ADBB : 0x5F6978), accent = C(dark ? 0x8DB4FF : 0x2563EB);
            fill = C(dark ? 0x2B2E36 : 0xFFFFFF); line = C(dark ? 0x474C58 : 0xD3D9E3); soft = C(dark ? 0x3A3E49 : 0xF2F4F8);
            Color iconInk = muted;
            parts.Clear();
            if (kind == Pop.Message)
                parts.Add(new Part { Text = main, Bold = true, Ink = ink, Small = small, SmallInk = muted, SmallBelow = true });
            else if (style == 1)
            {
                if (kind == Pop.Done && small != null) { parts.Add(new Part { Text = small, Ink = muted }); parts.Add(new Part { Text = "→", Bold = true, Ink = accent }); }
                if (kind == Pop.Undone) parts.Add(new Part { Text = small, Ink = muted });
                parts.Add(new Part { Text = main, Bold = true, Ink = ink });
                if (kind == Pop.Preview && small != null) parts.Add(new Part { Kind = 'k', Text = small, Ink = ink });
                if (button) parts.Add(new Part { Kind = 'l' });
                if (kind == Pop.Done) iconInk = accent;
            }
            else
            {
                bool full = kind == Pop.Done || (style == 2 && kind == Pop.Undone);   // 색으로 꽉 채움
                if (full) { fill = line = C(kind == Pop.Done ? 0x2563EB : 0x5B6677); soft = C(kind == Pop.Done ? 0x4B80F0 : 0x76808F); ink = iconInk = Color.White; muted = C(0xE6EDFF); }
                else if (style == 2) { line = ink = accent; }
                var p = new Part { Text = main, Bold = true, Ink = ink };
                if (style == 3) { p.Small = small; p.SmallInk = muted; }
                parts.Add(p);
                int learn = style == 2 && kind == Pop.Undone && small != null ? small.IndexOf(" · ") : -1;
                if (learn >= 0) parts.Add(new Part { Text = small.Substring(learn + 3), Ink = muted });   // 알약은 '되돌림'은 빼고 학습 결과만
            }
            if (button) parts.Add(new Part { Kind = kind == Pop.Preview ? 'x' : 'u', Ink = iconInk });
        }

        static StringFormat Fmt() { return new StringFormat(StringFormat.GenericTypographic) { FormatFlags = StringFormatFlags.NoWrap | StringFormatFlags.MeasureTrailingSpaces | StringFormatFlags.NoClip }; }

        /// <summary>조각 너비를 재고 몸통 크기(꼬리 제외)를 구함</summary>
        Size Measure()
        {
            float w = 0, h = 0;
            using (var bmp = new Bitmap(1, 1))
            using (Graphics g = Graphics.FromImage(bmp))
            using (StringFormat f = Fmt())
                foreach (Part p in parts)
                {
                    if (p.Kind == 'l') p.W = 1;
                    else if (p.Kind == 'x' || p.Kind == 'u') p.W = 16 * k;
                    else if (p.Kind == 'k') p.W = g.MeasureString(p.Text, fSmall, PointF.Empty, f).Width + 12 * k;
                    else
                    {
                        p.W = g.MeasureString(p.Text, p.Bold ? fBold : fMain, PointF.Empty, f).Width;
                        if (p.Small != null) p.W = Math.Max(p.W, g.MeasureString(p.Small, fSmall, PointF.Empty, f).Width);
                        h = Math.Max(h, fMain.Height + (p.Small != null ? fSmall.Height : 0));
                    }
                    w += (float)Math.Ceiling(p.W);
                }
            w += (parts.Count - 1) * Gap + PadX * 2;
            return new Size((int)Math.Ceiling(w), (int)Math.Ceiling(h + (style == 2 ? 6 : 10) * k));
        }
        float Gap { get { return Snap(7 * k); } }
        float PadX { get { return Snap((style == 1 ? 9 : 11) * k); } }

        /// <param name="look">모양 1~3</param>
        /// <param name="small">미리보기: 누를 키, 알림: 원래 글자, 되돌림·안내: 덧붙일 말 (없으면 null)</param>
        /// <param name="ms">보여줄 시간. 0 이면 HideNow() 할 때까지 계속</param>
        /// <param name="at">입력 위치 (null 이면 기본 캐럿 → 마우스 옆)</param>
        /// <param name="iconClick">× · 되돌리기를 눌렀을 때 할 일 (null 이면 버튼이 없음)</param>
        /// <param name="bodyClick">본문을 눌렀을 때 할 일 (둘 다 null 이면 누르면 닫힘)</param>
        public void Popup(int look, bool dark, Pop kind, string main, string small, int ms, Rectangle? at = null, Action iconClick = null, Action bodyClick = null)
        {
            using (Dpi.PerMonitor())   // 보조 모니터에서도 좌표가 어긋나지 않게 실제 픽셀 좌표로 계산
            {
                style = Math.Max(1, look); onIcon = iconClick; onBody = bodyClick;
                Rectangle anchor = Caret.Anchor(at);
                UseScale(Dpi.ScaleAt(anchor.Location), style == 2 && kind != Pop.Message ? 13 : 14);
                Build(kind, dark, main, small, iconClick != null);
                Size box = Measure();
                tail = style == 3 ? (int)(6 * k) : 0;
                var sz = new Size(box.Width, box.Height + tail);
                Point p = Caret.Place(sz, k, anchor);
                tailDown = p.Y < anchor.Top;
                // 다른 팝업(변환 알림 ↔ 미리보기)과 겹치면 그 아래로, 아래가 모자라면 위로 비킴
                if (Avoid != null && !Avoid.IsDisposed && Avoid.IsShowing && Avoid.Placed.IntersectsWith(new Rectangle(p, sz)))
                {
                    if (tail > 0) { tail = 0; sz = box; }   // 단어 바로 옆이 아니므로 꼬리는 없앰
                    Rectangle o = Avoid.Placed;
                    int gap = (int)(4 * k);
                    Rectangle wa = Screen.FromPoint(o.Location).WorkingArea;
                    if (o.Bottom + gap + sz.Height <= wa.Bottom) p.Y = o.Bottom + gap;
                    else if (o.Top - gap - sz.Height >= wa.Top) p.Y = o.Top - gap - sz.Height;
                    else p.X = o.Right + gap <= wa.Right - sz.Width ? o.Right + gap : Math.Max(wa.Left, o.Left - gap - sz.Width);   // 위아래 다 모자라면 옆으로
                }
                int edge = (int)(16 * k);
                tailX = Math.Max(edge, Math.Min(anchor.Left + (int)(6 * k) - p.X, sz.Width - edge));
                Placed = new Rectangle(p, sz);
                int shade = (int)Math.Ceiling(8 * k);
                body = new Rectangle(new Point(shade, shade), sz);
                hoverIcon = false;
                Cursor = onBody != null ? Cursors.Hand : Cursors.Default;
                // 그림보다 먼저: UpdateLayeredWindow 가 창 크기를 바꾸면 WinForms 가 모르고 옛 크기를 기억함
                Bounds = new Rectangle(p.X - shade, p.Y - shade, sz.Width + shade * 2, sz.Height + shade * 2);
                Render();
                ShowNoActivate(Location);
                hideMs = ms;
                timer.Stop();
                if (ms > 0 && !hovering) { timer.Interval = ms; timer.Start(); }
            }
        }

        public new void HideNow()
        {
            timer.Stop();
            hovering = false;
            base.HideNow();
        }

        protected override void OnMouseEnter(EventArgs e)
        {
            hovering = true;
            timer.Stop();   // 마우스를 올려 둔 동안은 사라지지 않음 (버튼을 누를 시간)
            base.OnMouseEnter(e);
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            hovering = false;
            Hover(false);
            if (hideMs > 0 && IsShowing) { timer.Interval = 1200; timer.Start(); }
            base.OnMouseLeave(e);
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            Hover(OnIcon(e.Location));
            Cursor = hoverIcon || onBody != null ? Cursors.Hand : Cursors.Default;
            base.OnMouseMove(e);
        }

        bool OnIcon(Point p) { return onIcon != null && icon.Contains(p); }
        void Hover(bool on) { if (on != hoverIcon) { hoverIcon = on; if (IsShowing) using (Dpi.PerMonitor()) Render(); } }

        protected override void OnMouseClick(MouseEventArgs e)
        {
            base.OnMouseClick(e);
            if (e.Button != MouseButtons.Left || !body.Contains(e.Location)) return;
            Action a = OnIcon(e.Location) ? onIcon : onBody;
            if (a == null && onIcon != null) return;   // 본문 클릭에 할 일이 없으면 그대로 둠
            HideNow();
            if (a != null) a();
        }

        void Render()
        {
            using (var bmp = new Bitmap(body.Right + body.X, body.Bottom + body.Y, System.Drawing.Imaging.PixelFormat.Format32bppArgb))
            {
                using (Graphics g = Graphics.FromImage(bmp)) Paint(g);
                Layer(bmp, new Point(Placed.X - body.X, Placed.Y - body.Y));
            }
        }

        new void Paint(Graphics g)
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.Half;   // 좌표 = 픽셀 경계
            g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.SystemDefault;   // Windows 의 글자 설정(ClearType)대로. 글자는 늘 불투명한 몸통 위에만 그림
            var box = new RectangleF(body.X, body.Y + (tailDown ? 0 : tail), body.Width, body.Height - tail);
            float pen = style == 2 ? Math.Max(1f, Snap(1.5f * k)) : Math.Max(1f, (float)Math.Floor(k));
            float round = style == 2 ? Math.Min(box.Height / 2 - pen, 14 * k) : (style == 1 ? 8 : 10) * k;
            for (int i = 6; i > 0; i--)   // 부드러운 그림자: 조금씩 작은 옅은 네모를 겹침
            {
                RectangleF s = box; s.Inflate(i * k, i * k); s.Offset(0, 1.5f * k);
                using (var b = new SolidBrush(Color.FromArgb(7, 10, 20, 45))) using (var p = Art.RoundRect(s, round + i * k)) g.FillPath(b, p);
            }
            RectangleF inner = box; inner.Inflate(-pen / 2, -pen / 2);
            using (var path = Outline(inner, round))
            {
                using (var b = new SolidBrush(fill)) g.FillPath(b, path);
                using (var p = new Pen(line, pen) { LineJoin = LineJoin.Round }) g.DrawPath(p, path);
            }

            float x = box.X + PadX, mid = box.Y + box.Height / 2;
            using (StringFormat f = Fmt())
                foreach (Part p in parts)
                {
                    float w = (float)Math.Ceiling(p.W);
                    if (p.Kind == 'l') using (var b = new SolidBrush(line)) g.FillRectangle(b, x, Snap(mid - 8 * k), Math.Max(1, (int)k), Snap(16 * k));
                    else if (p.Kind == 'k') Key(g, p, new RectangleF(x, Snap(mid - 9 * k), w, Snap(18 * k)), f);
                    else if (p.Kind != 't')
                    {
                        icon = new RectangleF(x - 3 * k, box.Y, w + 3 * k + PadX, box.Height);   // 누르기 쉽게 끝까지
                        Icon1(g, p, new RectangleF(x, Snap(mid - w / 2), w, w));
                    }
                    else
                    {
                        float y = Snap(mid - (fMain.Height + (p.Small != null ? fSmall.Height : 0)) / 2f);
                        float top = p.Small != null && !p.SmallBelow ? y + fSmall.Height : y;
                        using (var b = new SolidBrush(p.Ink)) g.DrawString(p.Text, p.Bold ? fBold : fMain, b, x, top, f);
                        if (p.Small != null) using (var b = new SolidBrush(p.SmallInk)) g.DrawString(p.Small, fSmall, b, x, p.SmallBelow ? y + fMain.Height : y, f);
                    }
                    x += w + Gap;
                }
        }

        /// <summary>둥근 네모, 말풍선이면 꼬리까지 한 줄로 이은 테두리</summary>
        GraphicsPath Outline(RectangleF r, float round)
        {
            if (tail == 0) return Art.RoundRect(r, round);
            var p = new GraphicsPath();
            float d = round * 2, t = body.X + tailX, half = tail;
            p.AddArc(r.X, r.Y, d, d, 180, 90);
            if (!tailDown) p.AddLines(new[] { new PointF(t - half, r.Y), new PointF(t, r.Y - tail + 1), new PointF(t + half, r.Y) });
            p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
            if (tailDown) p.AddLines(new[] { new PointF(t + half, r.Bottom), new PointF(t, r.Bottom + tail - 1), new PointF(t - half, r.Bottom) });
            p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
            p.CloseFigure();
            return p;
        }

        void Key(Graphics g, Part p, RectangleF r, StringFormat f)
        {
            float low = Snap(2 * k);   // 키 아래쪽 두께
            using (var a = Art.RoundRect(r, 4 * k)) using (var b = new SolidBrush(line)) g.FillPath(b, a);
            var top = new RectangleF(r.X + 1, r.Y + 1, r.Width - 2, r.Height - 1 - low);
            using (var a = Art.RoundRect(top, 3.4f * k)) using (var b = new SolidBrush(soft)) g.FillPath(b, a);
            using (var b = new SolidBrush(p.Ink)) g.DrawString(p.Text, fSmall, b, Snap(r.X + 6 * k), Snap(top.Y + (top.Height - fSmall.Height) / 2), f);
        }

        /// <summary>× 와 되돌리기 화살표를 선으로 그림 (글자로 쓰면 글꼴에 따라 위아래로 치우침)</summary>
        void Icon1(Graphics g, Part p, RectangleF r)
        {
            if (hoverIcon) using (var b = new SolidBrush(soft)) { RectangleF h = r; h.Inflate(1.5f * k, 1.5f * k); g.FillEllipse(b, h); }
            GraphicsState was = g.Save();
            g.TranslateTransform(r.X, r.Y);
            g.ScaleTransform(r.Width / 16, r.Width / 16);
            using (var pen = new Pen(p.Ink, 1.6f) { StartCap = LineCap.Round, EndCap = LineCap.Round, LineJoin = LineJoin.Round })
            {
                if (p.Kind == 'x') { g.DrawLine(pen, 4.2f, 4.2f, 11.8f, 11.8f); g.DrawLine(pen, 11.8f, 4.2f, 4.2f, 11.8f); }
                else
                {
                    g.DrawLines(pen, new[] { new PointF(6, 3), new PointF(3, 6), new PointF(6, 9) });
                    using (var path = new GraphicsPath()) { path.AddLine(3.4f, 6, 9.5f, 6); path.AddArc(6, 6, 7, 7, 270, 180); path.AddLine(9.5f, 13, 7, 13); g.DrawPath(pen, path); }
                }
            }
            g.Restore(was);
        }
    }

    /// <summary>
    /// 글자 입력 위치(캐럿) 바로 아래에 붙는 작은 한/영 표시. 모양은 Marks 에 있음.
    /// 클릭이 통과하고 포커스를 안 가져감. 0.015초마다 캐럿을 따라감.
    /// 캐럿 위치는 기본 캐럿 → 접근성 정보(MSAA/UIA) 순으로 찾고, 못 찾는 앱에서는 숨김.
    /// </summary>
    sealed class CaretMark : PopupForm
    {
        int style = -1, mode = -1;
        float scale;
        bool finding;            // 접근성 정보로 캐럿을 찾는 중 (겹쳐서 묻지 않음)
        int findId;              // 마지막으로 물어본 번호 (늦게 온 옛 답은 버림)
        bool want;               // 키를 치거나 칸이 바뀌어서 다시 찾아야 함 (찾는 중에 친 키도 잊지 않게)
        bool fromSys;            // caret 이 기본 캐럿에서 온 값
        DateTime asked;          // 마지막으로 접근성 정보에 물어본 때
        DateTime burstUntil;     // 클릭·입력 직후 자주 다시 확인하는 기간의 끝
        IntPtr fieldFocus;       // field 를 물어본 창
        Rectangle? field;        // 그 창에서 포커스된 입력칸 영역 (Qt 캐럿 높이 계산용)
        bool oddCaret;           // 캐럿 폭이 홀수 픽셀 (표시 폭의 짝·홀을 맞춰야 정확히 가운데)
        bool above;              // 캐럿 위에 놓임 (꼬리가 아래를 가리켜야 함)
        int pad;                 // 1 이면 반 픽셀 옮겨 그림 (표시와 캐럿 폭의 짝·홀이 다를 때 크기를 안 바꾸고 가운데를 맞춤)
        Rectangle? caret;        // 마지막으로 찾은 캐럿 (실제 픽셀)
        IntPtr caretFocus;
        DateTime logged;   // 자동 시험(HANENG_TEST=1)일 때만 상태를 기록
        // 맥처럼 끌려가듯 따라가기: 새 자리로 바로 뛰지 않고, 남은 거리를 시간에 따라 지수적으로 줄임
        readonly System.Windows.Forms.Timer anim = new System.Windows.Forms.Timer { Interval = 10 };   // Windows 타이머 한계로 실제로는 약 15.6ms(64Hz)
        readonly Stopwatch clock = Stopwatch.StartNew();
        PointF cur;              // 지금 그려진 자리 (소수점까지)
        Point target;            // 가야 할 자리
        double lastT;
        const double Tau = 0.02;    // 남은 거리가 0.02초마다 37% 로 줄어듦 → 0.06초면 거의 도착 (0.045 는 빨리 칠 때 늘 뒤처져 보였음)

        CaretMark()
        {
            FormBorderStyle = FormBorderStyle.None;
            ShowInTaskbar = false;
            StartPosition = FormStartPosition.Manual;
            anim.Tick += delegate { Glide(); };
        }

        /// <summary>dt 초 동안 from 에서 to 쪽으로 이동한 위치 (프레임 간격이 들쭉날쭉해도 같은 속도)</summary>
        void Glide()
        {
            if (IsDisposed || !IsShowing) { anim.Stop(); return; }
            double t = clock.Elapsed.TotalSeconds, dt = Math.Min(0.05, t - lastT);   // 잠깐 멈췄다 와도 한 번에 순간이동하지 않게
            lastT = t;
            cur = new PointF(CaretMath.Ease(cur.X, target.X, dt, Tau), CaretMath.Ease(cur.Y, target.Y, dt, Tau));
            if (Math.Abs(cur.X - target.X) < 0.5f && Math.Abs(cur.Y - target.Y) < 0.5f) { cur = target; anim.Stop(); }
            Point np = Point.Round(cur);
            if (np != Location) using (Dpi.PerMonitor()) Location = np;   // 실제 픽셀 좌표로 옮김 (보조 모니터 배율이 달라도)
        }

        public static CaretMark Create()
        {
            using (Dpi.PerMonitor()) { var m = new CaretMark(); IntPtr h = m.Handle; return m; }   // 모니터별 배율 창으로 만들어 실제 픽셀 좌표를 그대로 씀
        }

        /// <param name="st">0 이면 숨김, 나머지는 Marks 의 모양 번호</param>
        /// <param name="typed">지난 확인 이후 키를 치거나 클릭함</param>
        /// <param name="avoid">겹치면 안 되는 다른 팝업 자리 (알림·미리보기, 실제 픽셀)</param>
        public void Update(int st, int md, Control invoker, bool typed, IList<Rectangle> avoid)
        {
            if (st == 0 || md < 0 || PasswordWatch.InPassword) { HideNow(); caret = null; return; }
            IntPtr focus = CaretFinder.FocusWindow();
            bool newField = focus != caretFocus;
            if (newField) { caret = null; caretFocus = focus; }
            DateTime now = DateTime.Now;
            if (typed || newField) { want = true; burstUntil = now.AddMilliseconds(1000); }
            double since = (now - asked).TotalMilliseconds;
            // 클릭 직후엔 앱이 캐럿을 아직 안 옮겼을 수 있어서 (빠르게 번갈아 클릭하면 "없음"을 받고 끝났음) 1초 동안 0.1초마다 다시 확인
            // 키를 친 순간엔 앱이 아직 글자를 안 그려서 옛 자리를 받음 → 처음 0.2초는 더 자주 (0.1초 주기면 브라우저 등에서 그만큼 늦게 따라감)
            if (!fromSys && now < burstUntil && since > ((burstUntil - now).TotalMilliseconds > 800 ? 35 : 100)) want = true;
            // 접근성 정보로 찾은 캐럿은 키 없이 사라질 수 있어서 떠 있는 동안 0.5초마다 다시 확인
            if (caret != null && !fromSys && since > 500) want = true;
            Rectangle sys;
            bool found;
            using (Dpi.PerMonitor()) found = Caret.TryGet(out sys, true);   // 기본 캐럿(보이는 것만): 바로 읽힘 (메모장·워드 등)
            if (found)
            {
                if (sys.Height < 6)
                {
                    // Qt: 보이는 기본 캐럿을 2×2 로, 그것도 폭 10 논리px '캐럿 상자'의 왼쪽 끝으로 알려 줌 (윗끝은 맞음).
                    // 측정(배율 1.75): 실제 캐럿 선 가운데 = 알려 준 x + 9~10px(약 5.2 논리px).
                    // 높이: 한 줄 입력칸은 글자 줄을 세로 가운데에 두므로 아래 끝 = 칸 위 + 칸 아래 - 캐럿 윗끝
                    float kk = Dpi.ScaleAt(sys.Location);
                    if (focus != fieldFocus || typed)   // Qt 는 창 하나에 칸이 여럿이라 클릭·입력 때도 다시 물음
                    {
                        if (focus != fieldFocus) field = null;
                        fieldFocus = focus;
                        IntPtr asking = focus;
                        CaretFinder.FocusBounds(invoker, delegate (Rectangle? r) { if (fieldFocus == asking) field = r; });
                    }
                    int hgt = field.HasValue ? field.Value.Top + field.Value.Bottom - 2 * sys.Y + (int)Math.Round(2 * kk) : 0; // Qt 는 글자 줄을 칸 가운데보다 약 1논리px 아래에 둠 (실측 4px@175%)
                    if (hgt < 10 * kk || hgt > 60 * kk) hgt = (int)Math.Round(17 * kk);   // 칸을 모르거나 여러 줄 칸이면 9pt 글자 한 줄 높이로
                    sys = new Rectangle(sys.X + (int)Math.Round(5.2f * kk), sys.Y, 1, hgt);
                }
                // 한글 조합 중에는 캐럿이 글자를 덮는 네모가 됨 → 글자 오른쪽 끝(다음 글자를 칠 자리)을 캐럿으로 봄
                if (Engine.Composing && sys.Width > sys.Height / 4) sys = new Rectangle(sys.Right, sys.Top, 1, sys.Height);
                caret = sys; fromSys = true;
            }
            else
            {
                if (fromSys) { caret = null; fromSys = false; }   // 기본 캐럿이 사라졌으면 옛 위치에 남기지 않음
                if (finding && since > 700) finding = false;   // 창이 닫히거나 멈춰서 답이 안 오면 버리고 다시 물음 (계속 기다려 표시가 안 떴음)
                if (want && !finding)
                {
                    // 기본 캐럿이 없는 앱(브라우저 등)은 접근성 정보로 찾음 — 느리고 상대 앱을 무겁게 할 수 있어서 키를 치거나 칸이 바뀔 때만
                    want = false; finding = true; asked = DateTime.Now;
                    int id = ++findId;
                    CaretFinder.Find(invoker, delegate (Rectangle? r) { if (id != findId) return; finding = false; if (CaretFinder.FocusWindow() == caretFocus && !fromSys) caret = r; }, true);
                }
            }
            if (Engine.TestMode && (DateTime.Now - logged).TotalMilliseconds > 500) { logged = DateTime.Now; Paths.Write("caretmark st=" + st + " md=" + md + " sys=" + found + " caret=" + caret + " finding=" + finding); }
            if (caret == null) { HideNow(); return; }
            using (Dpi.PerMonitor())
            {
                Rectangle c = caret.Value;
                float k = Dpi.ScaleAt(new Point(c.Left, c.Top));
                bool odd = (c.Width & 1) == 1;
                if (st != style || md != mode || odd != oddCaret || Math.Abs(k - scale) > 0.01f) { style = st; mode = md; oddCaret = odd; scale = k; Draw(); }
                Rectangle wa = Screen.FromPoint(new Point(c.Left, c.Top)).WorkingArea;
                // 캐럿 정중앙 바로 아래: 창 폭의 짝·홀을 캐럿 폭과 맞춰서 (캐럿 폭 - 창 폭) / 2 가 딱 나눠떨어짐
                int gap = (int)(3 * k);
                var p = new Point(c.Left + (c.Width - Width) / 2, c.Bottom + gap);
                if (p.Y + Height > wa.Bottom || Hits(new Rectangle(p, Size), avoid)) p.Y = c.Top - Height - gap;   // 화면 아래 끝이거나 알림·미리보기와 겹치면 캐럿 위로
                bool up = p.Y < c.Top;
                if (up != above) { above = up; Draw(); }
                if (Hits(new Rectangle(p, Size), avoid)) { HideNow(); return; }   // 위도 겹치면 잠깐 숨김
                p.Y = Math.Max(wa.Top, p.Y);   // 좌우로는 밀지 않음: 화면 끝에서도 늘 캐럿 정중앙 (조금 잘리더라도)
                // 줄이 바뀌거나 멀리 옮기면 화면을 가로질러 미끄러지지 않고 바로 감
                bool far = Math.Abs(p.Y - target.Y) > Math.Max(Height / 2, 5 * k) || Math.Abs(p.X - target.X) > 160 * k;
                if (!IsShowing || newField || far)   // 새로 뜰 때·칸이 바뀔 때는 바로 그 자리에, 맨 위로 다시 올림 (나중에 뜬 '항상 위' 창에 가려지지 않게)
                {
                    anim.Stop(); cur = p; target = p;
                    Location = p;
                    ShowNoActivate(p);
                }
                else if (p != target)   // 타자를 치는 동안은 끌려가듯 따라감
                {
                    target = p;
                    if (!anim.Enabled) { lastT = clock.Elapsed.TotalSeconds; anim.Start(); }
                }
            }
        }

        static bool Hits(Rectangle r, IList<Rectangle> avoid)
        {
            if (avoid != null) foreach (Rectangle a in avoid) if (a.IntersectsWith(r)) return true;
            return false;
        }

        void Draw()
        {
            SizeF box = Marks.Box(style);
            int w = (int)Math.Round(box.Width * scale), h = (int)Math.Round(box.Height * scale);
            // 캐럿 폭과 짝·홀이 다르면 한 칸 넓힌 창에 반 픽셀 옮겨 그림 → 크기는 늘 같고 정확히 가운데 (전에는 1px 키워서 크기가 달라 보였음)
            pad = ((w & 1) == 1) != oddCaret ? 1 : 0;
            Size = new Size(w + pad, h);   // 반 픽셀 옮길 때는 한 칸 넓혀서 테두리가 잘리지 않게
            using (var bmp = new Bitmap(w + pad, h, System.Drawing.Imaging.PixelFormat.Format32bppArgb))
            {
                using (Graphics g = Graphics.FromImage(bmp))
                {
                    g.Clear(Color.Transparent);
                    g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
                    g.PixelOffsetMode = System.Drawing.Drawing2D.PixelOffsetMode.Half;   // 좌표 = 픽셀 경계 → 좌우 대칭 (기본값은 반 칸 어긋나서 측정상 0.5px 오른쪽으로 보였음)
                    if (pad == 1) g.TranslateTransform(0.5f, 0);
                    Marks.Paint(g, style, mode == 1, w, scale, above);
                }
                Layer(bmp, Location);
            }
        }

    }

    // ───────────────────────── 마우스 커서 숨기기 ─────────────────────────
    sealed class CursorHider
    {
        static readonly uint[] Ids = { 32512, 32513, 32514, 32515, 32516, 32642, 32643, 32644, 32645, 32646, 32648, 32649, 32650, 32651, 32671, 32672 };
        bool hidden;
        public bool IsHidden { get { return hidden; } }
        Native.POINT lastPos;
        DateTime lastMove = DateTime.Now;

        public void Tick(Settings s, bool allowed)
        {
            // 일시 정지 / 자동 일시 정지 중이거나 기능이 꺼져 있으면 커서를 되살리고 아무것도 하지 않음
            if (!allowed || (!s.HideIdle && !s.HideTyping)) { if (hidden) Show(); return; }

            Native.POINT p;
            Native.GetCursorPos(out p);
            if (p.X != lastPos.X || p.Y != lastPos.Y) { lastPos = p; Moved(); }
            if (s.HideIdle && !hidden && (DateTime.Now - lastMove).TotalSeconds >= s.HideIdleSec) Hide();
        }

        public void Moved()
        {
            lastMove = DateTime.Now;
            if (hidden) Show();
        }

        public void Hide()
        {
            if (hidden) return;
            int w = Native.GetSystemMetrics(13), h = Native.GetSystemMetrics(14);
            int bytes = ((w + 15) / 16) * 2 * h;
            byte[] and = new byte[bytes], xor = new byte[bytes];
            for (int i = 0; i < bytes; i++) and[i] = 0xFF;   // 완전 투명
            IntPtr inst = Native.GetModuleHandle(null);
            foreach (uint id in Ids)
            {
                IntPtr c = Native.CreateCursor(inst, 0, 0, w, h, and, xor);   // SetSystemCursor 가 핸들을 가져가므로 매번 새로 만듦
                if (c != IntPtr.Zero && !Native.SetSystemCursor(c, id)) Native.DestroyCursor(c);
            }
            hidden = true;
        }

        public void Show()
        {
            Restore();
            hidden = false;
        }

        /// <summary>사용자의 원래 커서 테마로 되돌림</summary>
        public static void Restore()
        {
            Native.SystemParametersInfo(0x57 /*SPI_SETCURSORS*/, 0, IntPtr.Zero, 0);
        }
    }

    // ───────────────────────── 입력 처리 엔진 ─────────────────────────
    sealed class Engine
    {
        public int CachedMode = -1;          // -1: 한국어 IME 아님, 0: 영문, 1: 한글
        public string LastLearnText;         // 마지막 되돌리기의 학습 결과 설명
        public event Action<ConvRecord> Converted;
        public event Action Typed;
        public event Action<int, int> MouseMoved;     // 마우스 위치 (모니터별 실제 픽셀 좌표 — 저수준 후킹이 주는 값)
        public event Action<string> PreviewChanged;   // 입력 중 미리보기 (null 이면 숨김)
        public event Action<bool> SelectionRequested; // "선택한 글 변환" 단축키 (true: 한/영 키로 불림 → 선택한 글이 없으면 한/영만 전환)
        public event Action ImeWarning;               // 한국어 입력기가 아닌 창

        readonly Settings S;
        readonly Detector detector;
        readonly IgnoreStore ignore;
        readonly UndoCounter undoCounter;
        readonly List<Stroke> buffer = new List<Stroke>();
        readonly StringBuilder tail = new StringBuilder();
        bool dirty;
        int wordMode = -1;
        ConvRecord last;
        int swallowUpVk;
        int verifyTarget = -1;
        DateTime verifyAt;
        IntPtr lastForeground, lastFocus;
        int lastMode = -1;              // 사용자가 마지막으로 쓰던 한/영 상태
        bool clickPending, hangulKeyPressed;
        DateTime clickAt;
        bool capsWasOn;                 // Caps Lock 자동 끄기용
        DateTime capsActiveAt;
        int tapVk;                      // 지금 눌려 있는 Shift/Ctrl/Alt (다른 키 없이 떼면 "탭")
        readonly List<PrevWord> history = new List<PrevWord>();   // 띄어쓰기로 끝났지만 안 바뀐 바로 앞 단어들 (최대 MaxRecheck 개)
        bool koreanBefore;          // history 바로 앞이 방금 한글로 바꾼 단어임 (띄어쓰기로 이어짐)
        int flow;                   // 문장 흐름: 같은 언어로 이어 친 단어 수 (영어 +, 한국어 -). Enter·클릭·창 전환·한/영 키로 처음부터
        bool afterDigit, wordAfterDigit;   // 방금 숫자를 침 / 지금 단어가 숫자 바로 뒤에 붙음 (29th)
        bool afterCode;                // 지금 단어가 영문으로 친 '영어+숫자' 뒤에 붙음 (gpt4라고) → 조사나 한국어 낱말일 때만 바꿈
        readonly List<PrevWord> glued = new List<PrevWord>();   // 지금 단어의 앞 조각들 (시즌2의 에서 '시즌' + '2')
        PrevWord aposHead;             // ' 앞에 친 말 (don't 의 don). ' 뒤까지 쳐서 줄임말이면 합쳐서 바꿈
        List<PrevWord> aposHistory;    // aposHead 앞의 단어들
        const int MaxRecheck = 4;   // 짧은 단어가 여러 개 이어질 수 있음 (sk sms tjdnfdp tkfdk → 나 는 서울에 살아)
        bool justSpaced;                // 방금 띄어쓰기를 쳤음 ("지금 바로 변환" 으로 앞 단어를 바꿀 수 있음)
        string preview;                 // 지금 보여주는 미리보기
        bool imeGuardDone;              // 이 창에서 한국어 입력기 지키기를 이미 했는지
        volatile bool inputSeen;        // 지난 확인 이후 키보드/클릭 입력이 있었는지 (없으면 한/영 상태를 다시 묻지 않음)
        int idleTicks;

        sealed class PrevWord { public List<Stroke> Keys; public string Tail; public int Mode; public List<int> Segs; public int Flow; public int Punct; public bool Open, AfterDigit; }   // Punct: 뒤에 붙은 문장부호 수, Open: 그 뒤에 아직 띄어쓰기를 안 침
        readonly List<int> segs = new List<int> { 0 };   // 한글 상태: 화면에서 서로 이어지지 않는 글자 조각의 시작 위치
        bool composeClosed;             // 한글 상태: 조합 중인 글자가 없음 (Backspace 로 다 지움) → 다음 자모는 새 글자

        IntPtr kbHook, msHook;
        readonly Native.HookProc kbProc, msProc;       // GC 방지용으로 필드에 보관

        const int VK_BACK = 0x08, VK_TAB = 0x09, VK_RETURN = 0x0D, VK_SPACE = 0x20, VK_CAPITAL = 0x14, VK_HANGUL = 0x15;
        const int VK_LSHIFT = 0xA0, VK_RSHIFT = 0xA1, VK_LCONTROL = 0xA2, VK_RCONTROL = 0xA3;

        public Engine(Settings s, Detector d, IgnoreStore ignore, UndoCounter counter)
        {
            S = s; detector = d; this.ignore = ignore; undoCounter = counter;
            kbProc = KeyboardProc;
            msProc = MouseProc;
        }

        public bool Active { get { return kbHook != IntPtr.Zero; } }
        public static readonly bool TestMode = Environment.GetEnvironmentVariable("HANENG_TEST") == "1";

        [StructLayout(LayoutKind.Sequential)] struct LASTINPUTINFO { public int cbSize; public int dwTime; }
        [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LASTINPUTINFO i);
        int hookSeen;          // 후킹이 마지막으로 불린 때 (Environment.TickCount)
        int hookError;         // 마지막으로 기록한 후킹 실패 번호 (같은 실패를 0.15초마다 적지 않게)
        public int Rehooks;    // 끊긴 후킹을 다시 건 횟수 (진단용)

        void Hook()
        {
            IntPtr mod = Native.GetModuleHandle(null);
            kbHook = Native.SetWindowsHookEx(13 /*WH_KEYBOARD_LL*/, kbProc, mod, 0);
            int err = kbHook == IntPtr.Zero ? Marshal.GetLastWin32Error() : 0;
            if (kbHook != IntPtr.Zero) msHook = Native.SetWindowsHookEx(14 /*WH_MOUSE_LL*/, msProc, mod, 0);
            if (err != hookError) { hookError = err; if (err != 0) Paths.Write("키보드 후킹 실패: " + err); }
            hookSeen = Environment.TickCount;
        }

        void Unhook()
        {
            if (kbHook != IntPtr.Zero) Native.UnhookWindowsHookEx(kbHook);
            if (msHook != IntPtr.Zero) Native.UnhookWindowsHookEx(msHook);
            kbHook = msHook = IntPtr.Zero;
        }

        /// <summary>
        /// 후킹 처리가 0.3초 넘게 늦는 일이 쌓이면 Windows 는 알리지 않고 후킹을 끊음 (실측: 12번째부터 키가 안 옴, 핸들은 그대로라 겉으로는 동작 중).
        /// 느린 컴퓨터에서 켜져 있는데 아무것도 안 바뀌던 원인 → 입력은 있었는데 후킹이 1초 넘게 안 불렸으면 다시 걺.
        /// 터치 입력이나 관리자 권한 창처럼 원래 후킹에 안 오는 입력일 수도 있지만, 다시 걸어도 해가 없음 (많아야 1초에 한 번).
        /// </summary>
        void RehookIfDropped()
        {
            var li = new LASTINPUTINFO { cbSize = 8 };
            if (!GetLastInputInfo(ref li) || unchecked(li.dwTime - hookSeen) < 1000) return;
            Unhook();
            Hook();
            Rehooks++;
            Reset();   // 끊긴 동안 친 글자를 모르므로 치던 단어는 버림
        }

        /// <summary>false 면 후킹을 완전히 해제 (자동 일시 정지/일시 정지)</summary>
        public void SetActive(bool on)
        {
            if (on == Active) return;
            if (on)
            {
                Hook();
            }
            else
            {
                Unhook();
                swallowUpVk = 0;
                verifyTarget = -1;
                CachedMode = -1;
                lastMode = -1;
                clickPending = hangulKeyPressed = false;
            }
            capsWasOn = false;   // 다시 켜지면 Caps Lock 시간을 처음부터 셈 (게임 끝나자마자 꺼지지 않게)
            Reset();
        }

        public void Reset()
        {
            ClearWord();
            tail.Length = 0;
            dirty = false;
            last = null;
            history.Clear();
            koreanBefore = false;
            justSpaced = false;
            flow = 0;
            SetPreview(null);
        }

        void SetPreview(string p)
        {
            if (p == preview) return;
            preview = p;
            if (PreviewChanged != null) PreviewChanged(p);
        }

        /// <summary>지금 치는 말이 ' 앞부분과 합쳐서 영어 줄임말(don't)이면 그 결과, 아니면 null</summary>
        Decision ShortForm() { return aposHead == null ? null : detector.Contraction(aposHead.Keys, aposHead.Segs, buffer, segs); }

        /// <summary>
        /// 숫자 뒤에 글자가 이어짐. 영문으로 친 '영어+숫자'(gpt4) 뒤는 거기서부터 새 단어로 보고,
        /// 그 밖(시즌2의, 별5개, ㅁ4용지)은 앞부분을 조각으로 떼어 두었다가 단어가 끝날 때 같이 판단
        /// </summary>
        bool SplitAfterDigit()
        {
            if (wordMode < 0 || dirty || skipWord || afterCode) return false;
            if (wordMode == 0 && glued.Count == 0)
            {
                bool korean;
                lock (detector.Ignore) korean = detector.KoreanHead(buffer);
                if (!korean) { Reset(); afterCode = true; return true; }
            }
            if (aposHead != null || glued.Count >= 4) return false;
            glued.Add(new PrevWord { Keys = new List<Stroke>(buffer), Tail = tail.ToString(), Mode = wordMode, Segs = new List<int>(segs), AfterDigit = wordAfterDigit });
            buffer.Clear();
            segs.Clear();
            segs.Add(0);
            composeClosed = false;
            tail.Length = 0;
            return true;
        }

        /// <summary>떼어 둔 조각이 있는데 지금 조각을 다 지웠으면 앞 조각으로 돌아감 (시즌2의 → 시즌2)</summary>
        void Unglue()
        {
            if (glued.Count == 0 || buffer.Count > 0 || tail.Length > 0) return;
            PrevWord p = glued[glued.Count - 1];
            glued.RemoveAt(glued.Count - 1);
            buffer.AddRange(p.Keys);
            segs.Clear();
            segs.AddRange(p.Segs);
            tail.Append(p.Tail);
            wordMode = p.Mode;
            wordAfterDigit = p.AfterDigit;
            composeClosed = true;
        }

        Decision DecidePieces(bool hangulMode)
        {
            var l = glued.ConvertAll(p => new Detector.Piece { Keys = p.Keys, Segs = p.Segs, Tail = p.Tail });
            l.Add(new Detector.Piece { Keys = buffer, Segs = segs, Tail = tail.ToString() });
            return detector.DecidePieces(l, hangulMode);
        }

        /// <summary>떼어 둔 조각들이 화면에 찍힌 글자</summary>
        string GluedText(bool hangulMode)
        {
            return string.Concat(glued.ConvertAll(p => (hangulMode ? Hangul.Join(Hangul.Compose(p.Keys, p.Segs)) : Detector.EnglishText(p.Keys)) + p.Tail));
        }

        /// <summary>지금 치는 단어를 바로 앞(숫자, 띄어쓴 영문 단어)까지 보고 판단. detector.Ignore 를 잠근 채로 부름</summary>
        Decision DecideWord(bool hangulMode)
        {
            if (afterCode)
            {
                return hangulMode ? new Decision { Kind = ConvertKind.None } : detector.DecideAfterCode(buffer);
            }
            if (glued.Count > 0) return DecidePieces(hangulMode);
            IList<Stroke> prev = !hangulMode && history.Count > 0 && history[history.Count - 1].Mode == 0 ? history[history.Count - 1].Keys : null;
            Decision d = detector.DecideAfter(prev, wordAfterDigit, buffer, hangulMode, segs);
            if (!wordAfterDigit) d = detector.InFlow(d, buffer, hangulMode, flow);
            return d.Kind == ConvertKind.None && hangulMode && tail.Length > 0 && char.IsDigit(tail[0]) ? DecidePieces(true) : d;   // ㅁ4 → a4
        }

        /// <summary>지금 치는 단어를 Space 로 끝내면 어떻게 바뀔지 미리 계산</summary>
        void UpdatePreview()
        {
            Composing = wordMode == 1 && buffer.Count > 0 && !composeClosed;
            if (S.Preview == 0 || !S.AutoConvert || dirty || skipWord || buffer.Count == 0 || wordMode < 0) { SetPreview(null); return; }
            Decision d;
            lock (detector.Ignore) d = (wordMode == 1 ? ShortForm() : null) ?? DecideWord(wordMode == 1);
            // 한국어를 치는 중일 수 있으면(힘ㅇ = glad, 뭉 = and) 미리 띄우지 않음. 띄어쓰기로 단어가 끝나면 그때 바뀜
            if ((d.Kind == ConvertKind.ToEnglish || buffer.Count == 1) && !d.Forced && Detector.MaybeTypingKorean(buffer, segs) && !Detector.AllShift(buffer)) { SetPreview(null); return; }   // SNS(눈) 는 전부 Shift 로 쳤으니 한국어를 치는 중이 아님
            SetPreview(d.Kind == ConvertKind.None ? null : d.Converted + tail);
        }

        void ForegroundChanged(IntPtr fg)
        {
            lastForeground = fg;
            imeGuardDone = false;
            var cls = new StringBuilder(64);
            Native.GetClassName(fg, cls, cls.Capacity);
            detector.Terminal = Detector.IsTerminal(cls.ToString());
            Reset();
        }

        // 활성 상태일 때 150ms 마다 호출
        public void Tick()
        {
            if (Active) RehookIfDropped();

            // Caps Lock: 켜진 뒤(또는 마지막 대문자 입력 뒤) 정해진 시간이 지나면 자동으로 끔
            bool caps = Native.CapsLockOn();
            if (caps && !capsWasOn) capsActiveAt = DateTime.Now;
            capsWasOn = caps;
            if (S.CapsAuto && S.CapsTimer && caps && (DateTime.Now - capsActiveAt).TotalSeconds >= S.CapsSec)
            {
                Input.PressCapsLock();
                capsWasOn = false;
            }

            IntPtr fg = Native.GetForegroundWindow();
            bool fgChanged = fg != lastForeground;
            if (fgChanged) ForegroundChanged(fg);

            // 최적화: 한/영 상태는 키·클릭·창 전환·변환으로만 바뀜 → 아무 입력도 없으면 다른 프로그램에 묻지 않음 (1초에 한 번만 확인)
            if (!fgChanged && !inputSeen && verifyTarget < 0 && !clickPending && DateTime.Now >= settleUntil && ++idleTicks < 7) return;
            idleTicks = 0;
            inputSeen = false;

            IntPtr focus;
            int mode = Ime.GetMode(out focus);
            if (verifyTarget >= 0 && DateTime.Now >= verifyAt)
            {
                // 한/영 키 주입이 안 먹힌 프로그램이면 IME 메시지로 직접 전환
                if (mode >= 0 && mode != verifyTarget && Ime.SetMode(verifyTarget == 1)) mode = verifyTarget;
                verifyTarget = -1;
            }
            bool moved;
            mode = KeepModeAcrossFields(focus, mode, out moved);
            CachedMode = mode;

            // 한국어 입력기 지키기: 창마다 한 번만 (사용자가 일부러 바꾼 건 다시 건드리지 않음)
            if (S.ImeGuard > 0 && !imeGuardDone && mode < 0 && fg != IntPtr.Zero)
            {
                uint pid;
                uint tid = Native.GetWindowThreadProcessId(fg, out pid);
                if ((Native.GetKeyboardLayout(tid).ToInt64() & 0xFFFF) != 0x0412)
                {
                    IntPtr kor = Ime.KoreanLayout();
                    if (kor != IntPtr.Zero)
                    {
                        imeGuardDone = true;
                        if (S.ImeGuard == 2) Native.PostMessage(focus != IntPtr.Zero ? focus : fg, 0x50 /*WM_INPUTLANGCHANGEREQUEST*/, IntPtr.Zero, kor);
                        else if (ImeWarning != null) ImeWarning();
                    }
                }
            }
        }

        /// <summary>
        /// Windows 는 입력칸마다 한/영 상태를 따로 기억해서, 다른 입력칸을 클릭하거나 창을 바꾸면
        /// 한/영이 바뀐 것처럼 보임. 켜져 있으면 사용자가 마지막으로 쓰던 상태로 맞춰 줌.
        /// </summary>
        int KeepModeAcrossFields(IntPtr focus, int mode, out bool moved)
        {
            moved = false;
            keepInjected = false;
            if (clickPending && (DateTime.Now - clickAt).TotalMilliseconds < 60) return mode;   // 클릭 후 입력칸이 바뀔 시간을 잠깐 기다림

            moved = focus != lastFocus || clickPending;
            if (PasswordWatch.InPassword)
            {
                // 비밀번호 칸은 브라우저 등이 영어로 고정하기도 함 → 건드리지 않고, 그 상태를 "마지막으로 쓰던 모드"로 기억하지도 않음
                lastFocus = focus;
                clickPending = false;
                hangulKeyPressed = false;
                letterTyped = false;
                return mode;
            }
            DateTime now = DateTime.Now;
            bool userToggled = hangulKeyPressed || verifyTarget >= 0;
            if (moved) settleUntil = now.AddMilliseconds(ModeRule.SettleMs);
            if (userToggled) settleUntil = DateTime.MinValue;   // 사용자가 직접 바꿨으면 그 뒤로는 되돌리지 않음
            // 옮긴 순간뿐 아니라 조금 뒤에 창이 스스로 영어로 되돌려도(브라우저·메신저 등) 마지막으로 쓰던 상태로 다시 맞춤
            if (ModeRule.ShouldRestore(S.KeepMode, moved, now < settleUntil, userToggled, lastMode, mode))
            {
                // 메시지가 아예 안 통했을 때만 한/영 키를 대신 누름. 메시지는 받았는데 그대로인 칸은 한/영 입력이 꺼진 곳(버튼 등)이라
                // 키를 보내면 안 됨 — 예전엔 여기서 클릭 중인 버튼에 한/영 키를 계속 보내 '추가'·'삭제' 클릭이 씹혔음 (실측: 버튼은 늘 '영', 바꾸기 메시지는 받고 무시)
                if (!Ime.SetMode(lastMode == 1)) { var seq = new Input(); seq.Key(VK_HANGUL); seq.Send(); keepInjected = true; }
                mode = lastMode;
            }
            lastFocus = focus;
            clickPending = false;
            hangulKeyPressed = false;
            // 실제로 글자를 쳤거나 한/영을 바꾼 곳에서만 '마지막으로 쓰던 상태'로 기억. 버튼·목록·웹 페이지 빈 곳은 늘 '영'으로 읽혀서
            // 거기 1.5초 넘게 머물면 '영'을 기억했다가 원래 한글이던 입력칸으로 돌아갈 때 영어로 바꿔 버렸음 (실측: 버튼 6초 → 입력칸이 영)
            if (ModeRule.ShouldLearn(mode, letterTyped, userToggled, lastMode)) lastMode = mode;
            letterTyped = false;
            return mode;
        }

        bool letterTyped;    // 지난 확인 이후 이 입력칸에서 글자 키를 쳤음
        bool keepInjected;   // 한/영 맞추기를 메시지로 못 해서 한/영 키를 보냈음 (비동기)
        DateTime settleUntil;  // 창을 옮긴 뒤 한/영을 계속 지켜보는 시간

        /// <summary>
        /// 새 단어의 첫 글자를 누른 순간: 다른 입력칸으로 옮겼으면 한/영을 지금 바로 맞춤.
        /// 저수준 후킹은 키가 프로그램에 전달되기 전에 불리므로, 여기서 맞추면 첫 글자부터 맞는 모드로 입력됨.
        /// </summary>
        /// <returns>true 면 한/영 키를 보내서 맞췄음 → 호출한 쪽이 이 글자를 한/영 키 뒤에 다시 보내야 함</returns>
        bool KeepModeNow()
        {
            if (!S.KeepMode || lastMode < 0) return false;
            if (!clickPending && DateTime.Now >= settleUntil && CaretFinder.FocusWindow() == lastFocus) return false;   // 같은 입력칸에서 계속 치는 중
            clickAt = DateTime.MinValue;   // 이미 입력칸이 정해졌으니 기다리지 않음
            IntPtr focus;
            int mode = Ime.GetMode(out focus);
            bool moved;
            CachedMode = KeepModeAcrossFields(focus, mode, out moved);
            return keepInjected;
        }

        /// <summary>클릭 직후 잠깐 뒤에 한/영 맞추기를 바로 확인하도록 트레이 쪽에 알림</summary>
        public event Action Clicked;
        /// <summary>이 화면 좌표(실제 픽셀)가 이 프로그램의 알림·미리보기 위인지 — 그 클릭은 입력 상태를 지우지 않음</summary>
        public Func<int, int, bool> OwnPopupAt;
        bool skipWord;   // 미리보기의 X 를 눌러, 지금 치는 단어는 안 바꿈

        IntPtr KeyboardProc(int nCode, IntPtr wParam, IntPtr lParam)
        {
            hookSeen = Environment.TickCount;
            if (nCode >= 0 && Active)
            {
                // KBDLLHOOKSTRUCT: vkCode(0), scanCode(4), flags(8), time(12), dwExtraInfo(16) — 구조체 복사 없이 바로 읽음
                int msg = wParam.ToInt32();
                int vk = Marshal.ReadInt32(lParam, 0);
                bool injected = (Marshal.ReadInt32(lParam, 8) & 0x10) != 0;
                // 자동 테스트용: HANENG_TEST=1 로 실행하면 이 프로그램이 보낸 것이 아닌 가짜 키 입력도 실제 입력처럼 처리
                if (injected && TestMode && Marshal.ReadIntPtr(lParam, 16) != Input.Tag) injected = false;

                if (!injected && !KeyCapture.Capturing)   // 설정 창에서 단축키를 입력받는 중이면 아무것도 안 함
                {
                    inputSeen = true;
                    if (vk == VK_HANGUL || vk == 0xA5) modeKeyAt = Environment.TickCount | 1;   // 한/영 키는 오른쪽 Alt 로도 들어옴
                    if (vk == VK_HANGUL)
                    {
                        bool eat = false;
                        try { eat = OnHangulKey(msg == 0x100 || msg == 0x104); }
                        catch (Exception ex) { Paths.Write("hangul: " + ex); Reset(); }
                        if (eat) return (IntPtr)1;
                    }
                    if (msg == 0x101 || msg == 0x105)   // key up
                    {
                        if (swallowUpVk == vk) { swallowUpVk = 0; return (IntPtr)1; }
                        if (tapVk == vk)   // Shift/Ctrl/Alt 하나만 눌렀다 뗌 → 그 키로 지정된 단축키
                        {
                            tapVk = 0;
                            bool swallowUp = false;
                            try { swallowUp = OnModifierTap(vk); }
                            catch (Exception ex) { Paths.Write("tap: " + ex); Reset(); }
                            if (swallowUp) return (IntPtr)1;   // Alt 는 위에서 직접 뗐음
                        }
                    }
                    else if (msg == 0x100 || msg == 0x104)   // key down
                    {
                        bool swallow = false;
                        try { swallow = OnKeyDown(vk); }
                        catch (Exception ex) { Paths.Write("key: " + ex); Reset(); }
                        if (swallow) { swallowUpVk = vk; return (IntPtr)1; }
                        if (swallowUpVk == vk) swallowUpVk = 0;
                    }
                }
            }
            return Native.CallNextHookEx(kbHook, nCode, wParam, lParam);
        }

        IntPtr MouseProc(int nCode, IntPtr wParam, IntPtr lParam)
        {
            hookSeen = Environment.TickCount;
            if (nCode >= 0)
            {
                int msg = wParam.ToInt32();
                if ((msg == 0x201 || msg == 0x204 || msg == 0x207)   // 클릭 = 커서 이동
                    && !(OwnPopupAt != null && OwnPopupAt(Marshal.ReadInt32(lParam, 0), Marshal.ReadInt32(lParam, 4))))   // 알림·미리보기 클릭은 입력 위치가 안 바뀜
                {
                    inputSeen = true;
                    Reset();
                    if (!clickPending) { clickPending = true; clickAt = DateTime.Now; }
                    if (Clicked != null) Clicked();
                }
                if (MouseMoved != null && (msg == 0x200 || msg == 0x201 || msg == 0x204 || msg == 0x207 || msg == 0x20A))
                    MouseMoved(Marshal.ReadInt32(lParam, 0), Marshal.ReadInt32(lParam, 4));   // MSLLHOOKSTRUCT.pt
            }
            return Native.CallNextHookEx(msHook, nCode, wParam, lParam);
        }

        static bool Matches(HotKey hk, int vk, bool ctrl, bool alt, bool shift)
        {
            return !hk.IsNone && !hk.IsModifierOnly && !hk.IsHangulKey && hk.Vk == vk && hk.Ctrl == ctrl && hk.Alt == alt && hk.Shift == shift;
        }

        static bool Any(List<HotKey> keys, int vk, bool ctrl, bool alt, bool shift)
        {
            foreach (HotKey hk in keys) if (Matches(hk, vk, ctrl, alt, shift)) return true;
            return false;
        }

        static bool TapAny(List<HotKey> keys, int vk)
        {
            foreach (HotKey hk in keys) if (TapMatches(hk, vk)) return true;
            return false;
        }

        bool CanUndo { get { return buffer.Count == 0 && tail.Length == 0 && last != null && last.Undoable; } }

        /// <param name="toggleIfEmpty">한/영 키로 부른 경우: 선택한 글이 없으면 원래대로 한/영만 전환</param>
        void RequestSelection(bool toggleIfEmpty = false)
        {
            Reset();
            if (SelectionRequested != null) SelectionRequested(toggleIfEmpty);
        }

        /// <summary>단축키가 이 "혼자 누른 키"(Shift/Ctrl/Alt, 한/영)에 해당하는지. 한/영 키는 오른쪽 Alt 로도 들어올 수 있음</summary>
        static bool TapMatches(HotKey hk, int vk)
        {
            if (hk.IsNone) return false;
            if (hk.IsHangulKey) return vk == 0xA5 || vk == VK_HANGUL;
            return hk.IsModifierOnly && hk.Vk == vk;
        }

        /// <summary>
        /// 같은 키에 여러 기능이 지정돼 있을 수 있음 → 지금 할 수 있는 것 하나만: 되돌리기 → 지금 바로 변환 → 선택한 글 변환.
        /// 할 일이 없으면 false (키를 원래대로 통과시킴: 한/영 키면 그냥 한/영 전환).
        /// prefix: 동작 전에 먼저 보낼 키 (Alt 를 혼자 눌렀다 뗀 경우 메뉴가 열리지 않게 하는 키)
        /// </summary>
        bool RunTapHotkeys(int vk, Input prefix)
        {
            bool undo = TapAny(S.Active(Settings.UndoKey), vk) && CanUndo;
            bool conv = !undo && TapAny(S.Active(Settings.ConvertKey), vk) && ManualConvert(true);
            bool sel = !undo && !conv && TapAny(S.Active(Settings.SelKey), vk);
            if (TestMode) Paths.Write("tap " + vk.ToString("X2") + " undo=" + undo + " conv=" + conv + " sel=" + sel + " buf=" + buffer.Count + " justSpaced=" + justSpaced + " hist=" + history.Count + " mode=" + Ime.GetMode() + " wordMode=" + wordMode);
            if (!undo && !conv && !sel) return false;
            if (prefix != null) prefix.Send();
            ignoreHeldVk = vk;   // 지금 떼는 중인 키는 "누르고 있는 키"로 치지 않음 (다시 눌러 놓으면 키가 눌린 채로 남음)
            try
            {
                if (undo) Undo();
                else if (conv) ManualConvert();
                else RequestSelection(vk == VK_HANGUL || vk == 0xA5);
            }
            finally { ignoreHeldVk = 0; }
            return true;
        }

        [ThreadStatic] static int ignoreHeldVk;

        /// <summary>Shift/Ctrl/Alt 하나만 눌렀다 뗀 경우 (예: 오른쪽 Ctrl 을 단축키로 지정). true 면 뗀 키를 삼킴</summary>
        bool OnModifierTap(int vk)
        {
            if (PasswordWatch.InPassword) return false;
            bool isAlt = vk == 0xA4 || vk == 0xA5;
            Input prefix = null;
            if (isAlt)
            {
                // Alt 를 혼자 눌렀다 떼면 프로그램 메뉴가 열려서 뒤에 보내는 키가 메뉴로 감 → 빈 키를 끼우고 Alt 를 직접 뗌
                prefix = new Input();
                prefix.Key(0xE8);
                prefix.Up(vk);
            }
            return RunTapHotkeys(vk, prefix) && isAlt;
        }

        // 한/영 키는 "뗌"이 제대로 오지 않음 (뗄 때도 "누름"으로 오거나 아예 안 옴) → 뗌을 기다리지 않고 시간으로 구분:
        // 단축키로 쓴 누름 직후 0.35초 안에 오는 한/영 신호(뗌, 반복)는 같은 누름으로 보고 삼킴
        bool hangulSwallowing;
        long hangulLastTicks;
        static readonly long HangulGapTicks = Stopwatch.Frequency * 350 / 1000;

        /// <returns>true 면 이 한/영 키 신호를 삼킴</returns>
        bool OnHangulKey(bool down)
        {
            long now = Stopwatch.GetTimestamp();
            bool samePress = hangulSwallowing && now - hangulLastTicks < HangulGapTicks;
            hangulLastTicks = now;
            if (samePress) return true;
            hangulSwallowing = false;
            if (!down || PasswordWatch.InPassword) return false;
            if (Native.Down(0x11) || Native.Down(0x10) || Native.Down(0x5B) || Native.Down(0x5C)) return false;
            hangulSwallowing = RunTapHotkeys(VK_HANGUL, null);
            return hangulSwallowing;
        }

        volatile int modeKeyAt;   // 한/영 키를 누른 때 (0: 없음)

        /// <summary>한/영 키를 누른 뒤 0.25초 동안 상태를 바로바로 읽음 — 표시가 0.15초 주기 확인을 기다리지 않게. 보이는 값만 바꾸고 한/영 유지 판단은 건드리지 않음</summary>
        public void RefreshModeAfterKey()
        {
            if (modeKeyAt == 0) return;
            if (unchecked(Environment.TickCount - modeKeyAt) > 250) { modeKeyAt = 0; return; }
            int m = Ime.GetMode();
            if (m >= 0) CachedMode = m;
        }

        /// <summary>선택한 글이 없어서 한/영 키를 원래대로 전환해 줌 → 사용자가 직접 바꾼 것으로 침 (한/영 유지 기능이 되돌리지 않게)</summary>
        public void UserToggledMode() { hangulKeyPressed = true; verifyTarget = -1; }

        /// <returns>true 면 이 키 입력을 삼킴</returns>
        bool OnKeyDown(int vk)
        {
            // Shift/Ctrl/Alt 만 누른 순간에는 아무것도 지우지 않음 (Ctrl+Backspace 같은 조합을 위해)
            if (vk >= 0xA0 && vk <= 0xA5) { if (tapVk != vk) tapVk = vk; return false; }
            if (vk == 0x10 || vk == 0x11 || vk == 0x12) return false;
            tapVk = 0;

            // 창을 바꾸자마자 치면 0.15초 뒤의 확인(Tick)이 새 창의 첫 글자까지 지웠음 → 첫 키에서 바로 새 단어로 시작
            IntPtr fg = Native.GetForegroundWindow();
            if (fg != lastForeground) ForegroundChanged(fg);

            bool ctrl = Native.Down(0x11), alt = Native.Down(0x12), win = Native.Down(0x5B) || Native.Down(0x5C);
            bool shift = Native.Down(0x10);

            if (vk == VK_HANGUL)
            {
                hangulKeyPressed = true;   // 사용자가 직접 한/영 전환 (단축키로 쓴 경우는 KeyboardProc 에서 이미 처리)
                verifyTarget = -1;         // 변환 직후 0.3초 안에 직접 한/영을 눌렀으면 "변환한 모드로 맞추기" 확인이 그걸 되돌리지 않게
            }

            // 비밀번호 칸: 친 글자를 기억하지도, 바꾸지도, 미리 보여 주지도 않음 (단축키도 원래 키로 통과)
            if (PasswordWatch.InPassword) { Reset(); return false; }

            // 사용자가 지정한 단축키
            if (!win)
            {
                if (Any(S.Active(Settings.UndoKey), vk, ctrl, alt, shift) && CanUndo) { Undo(); return true; }
                if (Any(S.Active(Settings.ConvertKey), vk, ctrl, alt, shift) && ManualConvert()) return true;
                if (Any(S.Active(Settings.SelKey), vk, ctrl, alt, shift)) { RequestSelection(); return true; }
                if (buffer.Count > 0 && Any(S.Active(Settings.CancelKey), vk, ctrl, alt, shift))
                {
                    // 자동 변환 취소: 지금 치는 단어는 친 그대로 둠. Esc 만 누른 경우는 원래 키도 프로그램에 전달 (창 닫기 등)
                    SkipWord();
                    return !(vk == 0x1B && !ctrl && !alt && !shift);
                }
            }
            justSpaced = false;   // "띄어쓴 직후" 상태는 다른 키를 누르면 끝남

            if ((ctrl || alt) && !win)
            {
                string ct = TriggerText(vk, ctrl, alt, shift);   // Ctrl+Enter 처럼 조합으로 지정한 변환 키
                if (ct != null) return OnTrigger(vk, ct);
            }

            if (ctrl || alt || win || vk == 0x5B || vk == 0x5C)
            {
                Reset();
                return false;
            }

            if (Typed != null) Typed();

            if (vk >= 0x41 && vk <= 0x5A)
            {
                if (tail.Length > 0 && !SplitAfterDigit()) { dirty = true; glued.Clear(); history.Clear(); }   // 더 나눌 수 없으면 변환하지 않음. 화면과 기억이 어긋나므로 앞 조각·앞 단어도 잊음
                bool resend = false;
                if (buffer.Count == 0)
                {
                    if (history.Count > 0 && history[history.Count - 1].Open) history.Clear();   // K.you 처럼 띄어쓰지 않고 이어 침
                    wordAfterDigit = afterDigit;
                    resend = KeepModeNow();          // 다른 입력칸으로 옮겼으면 첫 글자가 전달되기 전에 한/영을 맞춤
                    wordMode = resend ? CachedMode : Ime.GetMode();
                    dirty = wordMode < 0 || glued.Count > 0 && glued[0].Mode != wordMode;   // 한 단어 안에서 한/영이 바뀌었으면 화면 글자를 모름
                    if (wordMode >= 0) CachedMode = wordMode;
                }
                bool capsOn = Native.CapsLockOn();
                // 한글 상태에서 Caps Lock 이 켜져 있으면 한글 대신 영어 대문자가 찍힘 → 이 글자를 보내기 전에 Caps Lock 을 끄고 다시 보냄
                bool capsOff = capsOn && S.CapsAuto && S.CapsHangul && wordMode == 1;
                if (capsOff) { capsOn = false; capsWasOn = false; }
                if (capsOn && !shift) capsActiveAt = DateTime.Now;   // 대문자를 치는 중이면 Caps Lock 자동 끄기 시간을 늦춤
                if (wordMode == 1 && composeClosed) { segs.Add(buffer.Count); composeClosed = false; }   // 확정된 글자 뒤의 새 글자
                buffer.Add(new Stroke((char)('a' + vk - 0x41), shift, capsOn));
                afterDigit = false;
                letterTyped = true;
                if (buffer.Count > 100) dirty = true;
                last = null;
                UpdatePreview();
                if (resend || capsOff)
                {
                    // 한/영 키(또는 Caps Lock)를 보냈으므로 이 글자는 그 뒤에 다시 보내야 바뀐 상태로 입력됨
                    var again = new Input();
                    if (capsOff) again.Key(VK_CAPITAL);
                    again.Key(vk);
                    again.Send();
                    return true;
                }
                return false;
            }

            afterDigit = TailChar(vk, shift) >= '0' && TailChar(vk, shift) <= '9';

            if (vk == VK_BACK)
            {
                last = null;
                bool wasTail = tail.Length > 0;
                if (wasTail) tail.Length--;
                else if (buffer.Count > 0) { Backspace(); Unglue(); }   // 숫자 뒤에 잘못 친 글자를 다 지우면 앞 조각으로 돌아감
                else { history.Clear(); koreanBefore = false; aposHead = null; afterCode = false; flow = 0; }   // 띄어쓰기를 지움 → 앞 단어와 이어지지 않음
                UpdatePreview();
                if (wasTail) { Composing = false; composeClosed = true; }   // 숫자 앞의 글자는 이미 확정됨
                return false;
            }

            string trig = TriggerText(vk, false, false, shift);
            if (trig != null) return OnTrigger(vk, trig);

            char tc = TailChar(vk, shift);
            if (tc != '\0' && buffer.Count > 0)
            {
                tail.Append(tc);
                last = null;
                UpdatePreview();
                Composing = false;   // 숫자를 치면 조합이 끝남
                return false;
            }

            // 닫는 따옴표('안녕')나 it's 의 ' 앞에서 바로 바뀌는 말이면 문장부호처럼 바꿈
            if (vk == 0xDE && !shift && buffer.Count > 0 && !dirty && S.AutoConvert && S.Active(Settings.PunctKey).Count > 0 && TryConvert(vk, "'"))
            {
                ClearWord();
                tail.Length = 0;
                return true;
            }

            // ' 도 단어 경계지만, 뒤까지 치면 줄임말(don't)일 수 있어서 앞부분을 기억해 둠
            if (vk == 0xDE && !shift && buffer.Count > 0 && tail.Length == 0 && !dirty && !skipWord && aposHead == null)
            {
                var head = new PrevWord { Keys = new List<Stroke>(buffer), Tail = "", Mode = wordMode, Segs = new List<int>(segs) };
                var before = glued.Count > 0 ? new List<PrevWord>() : new List<PrevWord>(history);   // 숫자 앞 조각이 사이에 있으면 앞 단어까지 같이 지울 수 없음
                int f = Detector.NextFlow(flow, detector.LanguageOf(buffer, wordMode == 1));
                Reset();
                flow = f;
                aposHead = head;
                aposHistory = before;
                return false;
            }

            // 그 밖의 숫자, 기호, 방향키, 한/영 키 등은 단어 경계. 숫자·기호는 문장이 이어지므로 흐름은 남김
            int keep = vk >= 0x30 && vk <= 0x39 || vk >= 0x60 && vk <= 0x6F || vk >= 0xBA && vk <= 0xE2 ? flow : 0;
            Reset();
            flow = keep;
            return false;
        }

        /// <summary>자동 변환 키(Space·Enter·문장부호 등)를 눌렀을 때. true 면 이 키를 삼킴(변환하면서 다시 보냄)</summary>
        bool OnTrigger(int vk, string trig)
        {
            {
                bool converted = false;
                if (S.AutoConvert && buffer.Count > 0 && !dirty) converted = TryConvert(vk, trig);
                if (!converted)
                {
                    last = null;
                    bool whole = glued.Count == 0 && !afterCode;   // 숫자를 낀 말은 조각만 기억하면 엉뚱한 곳을 지우게 됨
                    if (trig == " " && whole && buffer.Count > 0 && !dirty && !skipWord && wordMode >= 0)
                    {
                        // 안 바뀐 단어는 기억: 다음 단어가 바뀔 때 다시 검사하고, "지금 바로 변환" 으로도 바꿀 수 있음
                        history.Add(new PrevWord { Keys = new List<Stroke>(buffer), Tail = tail.ToString(), Mode = wordMode, Segs = new List<int>(segs), Flow = flow });
                        if (history.Count > MaxRecheck) history.RemoveAt(0);
                        justSpaced = true;
                    }
                    else if (!KeepAcrossPunct(trig)) { history.Clear(); koreanBefore = false; }
                    if (buffer.Count > 0 && !dirty) flow = Detector.NextFlow(flow, detector.LanguageOf(buffer, wordMode == 1));
                }
                if (trig == "\r" || trig == "\t") flow = 0;
                ClearWord();
                tail.Length = 0;
                dirty = false;
                SetPreview(null);
                return converted;
            }
        }

        /// <summary>
        /// 안 바뀐 단어 뒤의 . , ? ! 는 두 개까지 단어 끝에 붙은 것으로 기억 (ㅏ. ㅑ → K. I). 그 뒤에 띄어쓰기가 와야 앞 단어로 침.
        /// 세 개부터는 문서 프로그램이 … 한 글자로 바꾸기도 해서 지울 글자 수를 믿을 수 없음
        /// </summary>
        bool KeepAcrossPunct(string trig)
        {
            bool punct = trig.Length == 1 && ".,?!".IndexOf(trig[0]) >= 0;
            if (buffer.Count > 0)
            {
                if (!punct || dirty || skipWord || wordMode < 0 || glued.Count > 0 || afterCode) return false;
                history.Add(new PrevWord { Keys = new List<Stroke>(buffer), Tail = tail + trig, Mode = wordMode, Segs = new List<int>(segs), Flow = flow, Punct = 1, Open = true });
                if (history.Count > MaxRecheck) history.RemoveAt(0);
                koreanBefore = false;
                return true;
            }
            PrevWord p = history.Count > 0 ? history[history.Count - 1] : null;
            if (p == null || !p.Open) return false;
            if (trig == " ") { p.Open = false; return true; }
            if (!punct || p.Punct >= 2) return false;
            p.Tail += trig;
            p.Punct++;
            return true;
        }

        /// <summary>
        /// 이 키가 자동 변환 키(또는 문장부호 변환 키)면 그 키가 입력하는 글자, 아니면 null.
        /// 글자를 입력하지 않는 키(F2, Ctrl+Enter 등)는 "" → 변환한 뒤 그 키를 그대로 다시 보냄.
        /// Space·Enter·Tab 은 Shift 를 누른 채여도 같은 키로 침 (대문자를 치다가 띄어쓰는 경우)
        /// </summary>
        string TriggerText(int vk, bool ctrl, bool alt, bool shift)
        {
            foreach (List<HotKey> keys in new[] { S.TriggerKeys, S.Active(Settings.PunctKey) })
                foreach (HotKey hk in keys)
                {
                    bool loose = !hk.Ctrl && !hk.Alt && (hk.Vk == VK_SPACE || hk.Vk == VK_RETURN || hk.Vk == VK_TAB);
                    if (!Matches(hk, vk, ctrl, alt, loose ? hk.Shift : shift)) continue;
                    if (ctrl || alt) return "";
                    if (vk == VK_SPACE) return " ";
                    if (vk == VK_RETURN) return "\r";
                    if (vk == VK_TAB) return "\t";
                    return Native.KeyChar(vk, shift);
                }
            return null;
        }

        static char TailChar(int vk, bool shift)
        {
            if (vk >= 0x30 && vk <= 0x39 && !shift) return (char)('0' + vk - 0x30);
            if (vk >= 0x60 && vk <= 0x69) return (char)('0' + vk - 0x60);
            if (vk == 0x36 && shift) return '^';
            if (vk == 0xC0 && shift) return '~';
            return '\0';
        }

        void ClearWord()
        {
            buffer.Clear();
            segs.Clear();
            segs.Add(0);
            aposHead = null;
            afterCode = false;
            glued.Clear();
            composeClosed = false;
            skipWord = false;
            Composing = false;
        }

        /// <summary>한글을 조합 중 (WPF 는 이때 I 커서 대신 조합 중인 글자가 통째로 깜빡임)</summary>
        public static volatile bool Composing;

        /// <summary>미리보기의 X: 지금 치는 단어는 Space 를 쳐도 안 바꿈 (앞 단어 다시 검사에도 안 씀)</summary>
        public void SkipWord()
        {
            if (buffer.Count == 0) return;
            skipWord = true;
            SetPreview(null);
        }

        /// <summary>미리보기 본문 클릭: Space 를 기다리지 않고 지금 치는 단어를 미리보기대로 바로 바꿈</summary>
        public bool ConvertNow()
        {
            if (buffer.Count == 0 || dirty || skipWord) return false;
            bool ok = TryConvert(0, "");
            if (!ok) return false;
            ClearWord();
            tail.Length = 0;
            dirty = false;
            justSpaced = false;
            return true;
        }

        /// <summary>변환 알림의 X: 그 변환이 마지막 변환이고 그 뒤로 아무것도 안 쳤으면 되돌림</summary>
        public bool UndoRecord(ConvRecord r)
        {
            if (r == null || r != last || !CanUndo) return false;
            Undo(true);   // X 로 되돌릴 때는 띄어쓰기를 남김 (Backspace 로 되돌릴 때만 지움)
            return true;
        }

        /// <summary>
        /// Backspace 를 한글 입력기와 똑같이 따라감:
        ///  - 조합 중인 글자가 있으면 자모 하나만 지워짐 (안 → 아). 그 앞 글자들은 이때 확정됨
        ///  - 조합 중인 글자가 없으면 확정된 글자 하나가 통째로 지워짐
        ///  - 확정된 글자 뒤에 새로 치는 자모는 앞 글자와 합쳐지지 않음 (segs 로 경계를 기억)
        /// </summary>
        void Backspace()
        {
            if (wordMode == 0) { buffer.RemoveAt(buffer.Count - 1); return; }

            int segStart = segs[segs.Count - 1];
            List<Stroke> seg = buffer.GetRange(segStart, buffer.Count - segStart);
            int last = Hangul.LastSyllableStart(seg);   // 마지막 글자가 시작되는 위치 (조각 안에서)
            if (!composeClosed)
            {
                if (last > 0) { segs.Add(segStart + last); segStart += last; }   // 앞 글자들은 확정됨 → 조각을 나눔
                buffer.RemoveAt(buffer.Count - 1);
                if (buffer.Count == segStart)                                     // 조합 중인 글자를 다 지움
                {
                    if (segs.Count > 1) segs.RemoveAt(segs.Count - 1);
                    composeClosed = true;
                }
            }
            else
            {
                buffer.RemoveRange(segStart + last, seg.Count - last);            // 확정된 글자 하나 통째로
                if (buffer.Count == segStart && segs.Count > 1) segs.RemoveAt(segs.Count - 1);
            }
            if (buffer.Count == 0) { PrevWord head = aposHead; bool code = afterCode; var front = new List<PrevWord>(glued); ClearWord(); aposHead = head; afterCode = code; glued.AddRange(front); dirty = false; }   // don'r 을 지우고 don't 로 다시 쳐도 되게
        }

        /// <summary>
        /// 지금 치는 단어가 실제로 찍힌 한/영. 화면 글자를 읽을 수 있으면 그것을 따르고, 못 읽으면 Windows 가 알려 준 값(처음과 지금이 다르면 -1).
        /// Windows 가 영문 상태를 한글이라고 알려 주면 dkssud 를 이미 안녕으로 친 줄 알고 아무것도 안 바꿨음 (다른 노트북에서 확인)
        /// </summary>
        int WordModeNow(int mode, Decision shortForm = null)
        {
            if (mode < 0) return -1;
            string t = tail.ToString(), eng = GluedText(false) + Detector.EnglishText(buffer) + t, han = GluedText(true) + Hangul.Join(Hangul.Compose(buffer, segs)) + t;
            if (shortForm != null) { eng = shortForm.Converted + t; han = shortForm.Original + t; }
            int want = Math.Max(eng.Length, han.Length);
            foreach (PrevWord p in history) want += p.Keys.Count + p.Tail.Length + 1;
            string text = WordCheck.BeforeCaret(want);
            int seen = ModeRule.FromScreen(text, eng, han);
            if (seen >= 0 && seen != wordMode)
            {
                // 앞 단어들도 잘못 읽은 상태로 기억했을 수 있음 → 화면 글자로 하나씩 다시 확인하고, 모르는 단어부터 그 앞은 잊음
                ModeFixes++;
                if (ModeRule.TakeEnd(ref text, eng, han) < 0) text = text.Substring(0, text.Length - (han.Length - 1));   // 조합 중인 마지막 글자가 빠진 경우
                for (int i = history.Count - 1; i >= 0; i--)
                {
                    int m = ScreenMode(history[i], ref text);
                    if (m < 0) { history.RemoveRange(0, i + 1); break; }
                    history[i].Mode = m;
                }
            }
            return seen >= 0 ? seen : mode == wordMode ? mode : -1;
        }

        /// <summary>띄어쓴 앞 단어가 실제로 찍힌 한/영 (text 끝에서 그 단어를 잘라 냄)</summary>
        static int ScreenMode(PrevWord p, ref string text)
        {
            return ModeRule.TakeEnd(ref text, Detector.EnglishText(p.Keys) + p.Tail + " ", Hangul.Join(Hangul.Compose(p.Keys, p.Segs)) + p.Tail + " ");
        }

        public int ModeFixes;   // 화면 글자로 한/영을 바로잡은 횟수 (진단용)

        bool TryConvert(int triggerVk, string trig)
        {
            if (skipWord) return false;
            int mode = Ime.GetMode();
            if (mode < 0) return false;

            Decision asEng, asHan, shortForm;
            lock (detector.Ignore) { shortForm = ShortForm(); 
                asEng = DecideWord(false);
                asHan = shortForm ?? DecideWord(true);
            }
            if (asEng.Kind == ConvertKind.None && asHan.Kind == ConvertKind.None) return false;   // 어느 쪽이든 바꿀 것이 없으면 화면을 읽지 않음
            if (shortForm != null) { history.Clear(); history.AddRange(aposHistory); }
            mode = WordModeNow(mode, shortForm);
            if (shortForm != null && mode != 1) history.Clear();
            if (mode < 0) return false;
            Decision d = mode == 1 ? asHan : asEng;
            if (d.Kind == ConvertKind.None) return false;

            string t = tail.ToString();

            // 앞 단어 다시 검사: 이 단어가 바뀌었으니 바로 앞의 안 바뀐 단어(최대 4개)도 기준을 낮춰서 다시 봄 (rk dkssud → 가 안녕)
            var before = new StringBuilder();
            var after = new StringBuilder();
            int extraDelete = 0;
            if (!d.Mixed)   // 'ai가' 처럼 일부만 바꾼 단어는 앞 단어를 다시 보지 않음 (앞 단어 판단 기준이 안 맞음)
            {
                var picked = new List<KeyValuePair<PrevWord, Decision>>();
                lock (detector.Ignore)
                {
                    int same = history.Count;
                    while (same > 0 && history[same - 1].Mode == mode) same--;
                    int flips = detector.ContextCount(history.GetRange(same, history.Count - same).ConvertAll(p => p.Keys), d.Kind, koreanBefore && same == 0,
                                                      history.GetRange(same, history.Count - same).ConvertAll(p => p.Flow));
                    for (int i = history.Count - 1; i >= history.Count - flips; i--)
                    {
                        PrevWord p = history[i];
                        if (p.Punct > 0 && detector.Ambiguous(p.Keys, mode == 1)) break;   // 밥 해. Hello: 문장부호 앞의 말이 되는 단어는 그대로
                        Decision pd = detector.Flip(p.Keys, mode == 1, p.Segs);
                        if (pd == null) break;
                        picked.Insert(0, new KeyValuePair<PrevWord, Decision>(p, pd));
                    }
                }
                foreach (var kv in picked)
                {
                    extraDelete += kv.Value.DisplayedLength + kv.Key.Tail.Length + 1;
                    before.Append(kv.Value.Original).Append(kv.Key.Tail).Append(' ');
                    after.Append(kv.Value.Converted).Append(kv.Key.Tail).Append(' ');
                }
            }

            bool combo = trig == "" && triggerVk != 0;       // 글자를 입력하지 않는 변환 키 (F2, Ctrl+Enter 등)
            bool ls = !combo && Native.Down(VK_LSHIFT), rs = !combo && Native.Down(VK_RSHIFT);
            bool keyTrigger = trig == " " || trig == "\r" || trig == "\t";

            var seq = new Input();
            List<int> held = combo ? ReleaseModifiers(seq) : null;
            if (ls) seq.Up(VK_LSHIFT);                       // Shift 를 누른 채면 잠시 뗌 (Shift+Space 한/영 전환 방지)
            if (rs) seq.Up(VK_RSHIFT);
            seq.Key(VK_SPACE);                                // 조합 중인 글자 확정
            seq.Key(VK_BACK, d.DisplayedLength + t.Length + 1 + extraDelete);
            seq.Text(after + d.Converted + t);
            if (keyTrigger) seq.Key(triggerVk); else seq.Text(trig);
            if (!d.SameMode) seq.Key(VK_HANGUL);              // 한/영 전환 (한글 상태에서 친 '먀가' → 'ai가' 는 계속 한글이라 안 바꿈)
            if (combo) { RestoreModifiers(seq, held); seq.Key(triggerVk); }
            if (ls) seq.Down(VK_LSHIFT);
            if (rs) seq.Down(VK_RSHIFT);
            seq.Send();

            if (extraDelete > 0)
                d = new Decision { Kind = d.Kind, Converted = after + d.Converted, Original = before + d.Original, DisplayedLength = d.DisplayedLength, KeyString = d.KeyString, Forced = d.Forced, Mixed = d.Mixed, SameMode = d.SameMode };

            history.Clear();
            koreanBefore = d.Kind == ConvertKind.ToHangul && trig == " ";
            flow = Detector.NextFlow(flow, d.Kind == ConvertKind.ToHangul ? -1 : 1);
            SetPreview(null);
            verifyTarget = d.Kind == ConvertKind.ToHangul ? 1 : 0;
            verifyAt = DateTime.Now.AddMilliseconds(300);
            CachedMode = verifyTarget;
            last = new ConvRecord { D = d, Tail = t, Trigger = trig, Undoable = trig != "\r" && trig != "\t" && !combo };
            if (Converted != null) Converted(last);
            return true;
        }

        static readonly int[] ModifierVks = { VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, 0xA4, 0xA5 };

        /// <summary>
        /// 단축키를 누르느라 Ctrl/Alt/Shift 를 누르고 있으면, 키 주입이 Ctrl+Backspace(단어 지우기)처럼
        /// 다르게 동작하므로 잠시 뗐다가 끝나고 다시 누른 상태로 돌려놓음
        /// </summary>
        public static List<int> ReleaseModifiers(Input seq)
        {
            var held = new List<int>();
            foreach (int m in ModifierVks) if (m != ignoreHeldVk && Native.Down(m)) held.Add(m);
            if (held.Contains(0xA4) || held.Contains(0xA5)) seq.Key(0xE8);   // Alt 를 뗄 때 메뉴가 열리지 않게 빈 키를 끼움
            foreach (int m in held) seq.Up(m);
            return held;
        }

        public static void RestoreModifiers(Input seq, List<int> held) { foreach (int m in held) seq.Down(m); }

        /// <summary>"지금 바로 변환" 단축키: 판단 없이 지금 치던 단어(또는 방금 띄어쓴 단어)를 반대로 바꿈</summary>
        /// <param name="check">true 면 바꿀 수 있는지만 알려 주고 아무것도 안 함</param>
        bool ManualConvert(bool check = false)
        {
            List<Stroke> keys;
            List<int> flipSegs;
            string t, after;
            int mode = Ime.GetMode();
            if (buffer.Count > 0)
            {
                if (dirty || glued.Count > 0 || (mode = WordModeNow(mode)) < 0) return false;
                keys = new List<Stroke>(buffer); t = tail.ToString(); after = ""; flipSegs = new List<int>(segs);
            }
            else if (justSpaced && history.Count > 0)
            {
                PrevWord p = history[history.Count - 1];
                if (mode < 0) return false;
                string text = WordCheck.BeforeCaret(p.Keys.Count + p.Tail.Length + 1);
                int seen = ScreenMode(p, ref text);
                if (seen >= 0) mode = seen; else if (mode != p.Mode) return false;
                keys = p.Keys; t = p.Tail; after = " "; flipSegs = p.Segs;
            }
            else return false;

            Decision d = detector.Flip(keys, mode == 1, flipSegs);
            if (d == null) return false;
            if (check) return true;

            var seq = new Input();
            List<int> held = ReleaseModifiers(seq);
            seq.Key(VK_SPACE);                                                   // 조합 중인 글자 확정
            seq.Key(VK_BACK, d.DisplayedLength + t.Length + after.Length + 1);
            seq.Text(d.Converted + t + after);
            seq.Key(VK_HANGUL);
            RestoreModifiers(seq, held);
            seq.Send();

            ClearWord();
            tail.Length = 0;
            dirty = false;
            history.Clear();
            koreanBefore = false;
            justSpaced = false;
            flow = d.Kind == ConvertKind.ToHangul ? -1 : 1;
            SetPreview(null);
            verifyTarget = d.Kind == ConvertKind.ToHangul ? 1 : 0;
            verifyAt = DateTime.Now.AddMilliseconds(300);
            CachedMode = verifyTarget;
            last = new ConvRecord { D = d, Tail = t, Trigger = after, Undoable = true, Manual = true };
            if (Converted != null) Converted(last);
            return true;
        }

        /// <param name="keepSpace">true 면 변환 뒤 띄어쓰기를 남김 (알림의 X). Backspace 로 되돌릴 땐 그 Backspace 가 띄어쓰기를 지운 셈이라 false</param>
        void Undo(bool keepSpace = false)
        {
            koreanBefore = false;
            flow = 0;
            ConvRecord r = last;
            last = null;

            var seq = new Input();
            List<int> held = ReleaseModifiers(seq);
            seq.Key(VK_BACK, r.D.Converted.Length + r.Tail.Length + r.Trigger.Length);
            seq.Text(r.D.Original + r.Tail + (r.Trigger == " " && !keepSpace ? "" : r.Trigger));
            if (!r.D.SameMode) seq.Key(VK_HANGUL);
            RestoreModifiers(seq, held);
            seq.Send();

            verifyTarget = r.D.SameMode ? 1 : r.D.Kind == ConvertKind.ToHangul ? 0 : 1;
            verifyAt = DateTime.Now.AddMilliseconds(300);
            CachedMode = verifyTarget;

            LastLearnText = null;
            if (S.LearnUndo && !r.D.Forced)   // 직접 바꾼 것/항상 바꿀 단어는 학습하지 않음
            {
                int n = undoCounter.Increment(r.D.KeyString);
                if (n >= S.LearnCount)
                {
                    ignore.Add(r.D.KeyString);
                    undoCounter.Remove(r.D.KeyString);
                    LastLearnText = "예외 단어로 저장됨";
                }
                else
                {
                    lock (detector.Ignore) detector.SessionIgnore.Add(r.D.KeyString);
                    LastLearnText = "이번 실행 동안 안 바꿈 (" + n + "/" + S.LearnCount + ")";
                }
            }

            r.Undone = true;
            if (Converted != null) Converted(r);
        }
    }

    // ───────────────────────── IME 상태 ─────────────────────────
    static class Ime
    {
        const int WM_IME_CONTROL = 0x283;
        const int IMC_GETCONVERSIONMODE = 0x1, IMC_SETCONVERSIONMODE = 0x2;

        static readonly int GtiSize = Marshal.SizeOf(typeof(Native.GUITHREADINFO));

        static IntPtr ImeWindow(out IntPtr focus)
        {
            focus = IntPtr.Zero;
            IntPtr fg = Native.GetForegroundWindow();
            if (fg == IntPtr.Zero) return IntPtr.Zero;
            uint pid;
            uint tid = Native.GetWindowThreadProcessId(fg, out pid);
            long hkl = Native.GetKeyboardLayout(tid).ToInt64();
            focus = fg;
            if ((hkl & 0xFFFF) != 0x0412)   // 한국어 키보드가 아님
            {
                Why = KoreanLayout() == IntPtr.Zero ? "이 컴퓨터에 한국어 키보드가 없음 (Windows 설정 → 언어에서 추가)" : "한국어 입력기가 아님 (Win + Space 로 한국어 선택)";
                return IntPtr.Zero;
            }
            // 설정·계산기 같은 UWP 앱과 시작 메뉴 검색은 바깥 틀만 보여서 늘 "영문"으로 읽힘 → 모름으로 처리 (그 가짜 영문을 기억해 다른 창까지 영어로 바꾸던 문제)
            var cls = new StringBuilder(64);
            Native.GetClassName(fg, cls, cls.Capacity);
            if (cls.ToString() == "ApplicationFrameWindow" || cls.ToString() == "Windows.UI.Core.CoreWindow") { Why = "설정·시작 메뉴 같은 Windows 기본 창에서는 동작하지 않음"; return IntPtr.Zero; }
            Why = "이 창의 한/영 상태를 읽을 수 없음";

            var gti = new Native.GUITHREADINFO();
            gti.cbSize = GtiSize;
            if (Native.GetGUIThreadInfo(tid, ref gti) && gti.hwndFocus != IntPtr.Zero) focus = gti.hwndFocus;
            IntPtr ime = Native.ImmGetDefaultIMEWnd(focus);
            return ime != IntPtr.Zero ? ime : Native.ImmGetDefaultIMEWnd(fg);
        }

        static IntPtr ImeWindow() { IntPtr f; return ImeWindow(out f); }

        public static int GetMode() { IntPtr f; return GetMode(out f); }

        /// <returns>-1: 알 수 없음/한국어 아님, 0: 영문, 1: 한글. focus: 키보드 입력을 받는 창</returns>
        public static int GetMode(out IntPtr focus)
        {
            IntPtr ime = ImeWindow(out focus);
            if (ime == IntPtr.Zero) { AdminWindow = false; return -1; }
            IntPtr result;
            if (Native.SendMessageTimeout(ime, WM_IME_CONTROL, (IntPtr)IMC_GETCONVERSIONMODE, IntPtr.Zero, 0x2 /*SMTO_ABORTIFHUNG*/, 100, out result) == IntPtr.Zero)
            {
                AdminWindow = Marshal.GetLastWin32Error() == 5;   // ERROR_ACCESS_DENIED
                if (AdminWindow) Why = "관리자 권한으로 실행된 창이라 동작할 수 없음";
                return -1;
            }
            AdminWindow = false;
            return (result.ToInt64() & 1) != 0 ? 1 : 0;
        }

        /// <summary>
        /// 마지막으로 확인한 창이 관리자 권한으로 실행된 프로그램이라 Windows 가 막았음 (예: '관리자 권한으로 실행'이 켜진 디스코드).
        /// 이런 창에는 키 입력을 보지도 보내지도 못하므로 이 프로그램도 관리자 권한으로 실행해야 함.
        /// </summary>
        public static volatile bool AdminWindow;

        /// <summary>한/영을 모를 때(-1) 그 이유</summary>
        public static volatile string Why;

        /// <summary>설치된 키보드 번호 목록 (진단용, 0412 = 한국어)</summary>
        public static string Layouts()
        {
            var list = new IntPtr[16];
            int n = Native.GetKeyboardLayoutList(list.Length, list);
            return string.Join(", ", Array.ConvertAll(list, h => (h.ToInt64() & 0xFFFFFFFF).ToString("X8")), 0, n);
        }

        /// <summary>설치된 한국어 키보드 (없으면 0)</summary>
        public static IntPtr KoreanLayout()
        {
            var list = new IntPtr[16];
            int n = Native.GetKeyboardLayoutList(list.Length, list);
            for (int i = 0; i < n; i++) if ((list[i].ToInt64() & 0xFFFF) == 0x0412) return list[i];
            return IntPtr.Zero;
        }

        public static bool SetMode(bool hangul)
        {
            IntPtr ime = ImeWindow();
            if (ime == IntPtr.Zero) return false;
            IntPtr cur;
            if (Native.SendMessageTimeout(ime, WM_IME_CONTROL, (IntPtr)IMC_GETCONVERSIONMODE, IntPtr.Zero, 0x2, 100, out cur) == IntPtr.Zero)
                return false;
            long mode = hangul ? (cur.ToInt64() | 1) : (cur.ToInt64() & ~1L);
            IntPtr r;
            return Native.SendMessageTimeout(ime, WM_IME_CONTROL, (IntPtr)IMC_SETCONVERSIONMODE, (IntPtr)mode, 0x2, 100, out r) != IntPtr.Zero;
        }
    }

    // ───────────────────────── 키 입력 주입 ─────────────────────────
    sealed class Input
    {
        public static readonly IntPtr Tag = (IntPtr)0x48454E47;   // 'HENG'
        readonly List<Native.INPUT> list = new List<Native.INPUT>();

        public void Key(int vk, int times = 1)
        {
            for (int i = 0; i < times; i++) { Down(vk); Up(vk); }
        }

        public void Down(int vk) { list.Add(Make((ushort)vk, (ushort)Native.MapVirtualKey((uint)vk, 0), Ext(vk))); }
        public void Up(int vk) { list.Add(Make((ushort)vk, (ushort)Native.MapVirtualKey((uint)vk, 0), 0x2 /*KEYUP*/ | Ext(vk))); }

        /// <summary>
        /// 오른쪽 Ctrl/Alt, Windows 키, 방향키 등은 "확장 키" 표시가 있어야 그 키로 인식됨.
        /// 없으면 오른쪽 Alt 를 떼는 신호가 왼쪽 Alt 를 떼는 것으로 처리되어 오른쪽 Alt 가 눌린 채로 남았음
        /// </summary>
        static uint Ext(int vk)
        {
            bool ext = vk == 0xA3 || vk == 0xA5 || vk == 0x5B || vk == 0x5C || (vk >= 0x21 && vk <= 0x28) || vk == 0x2D || vk == 0x2E || vk == 0x6F || vk == 0x90;
            return ext ? 0x1u /*EXTENDEDKEY*/ : 0u;
        }

        public void Text(string s)
        {
            foreach (char c in s)
            {
                list.Add(Make(0, c, 0x4 /*UNICODE*/));
                list.Add(Make(0, c, 0x4 | 0x2));
            }
        }

        public void Send()
        {
            Native.INPUT[] arr = list.ToArray();
            Native.SendInput((uint)arr.Length, arr, Marshal.SizeOf(typeof(Native.INPUT)));
        }

        public static void PressCapsLock()
        {
            var i = new Input();
            i.Key(0x14);
            i.Send();
        }

        static Native.INPUT Make(ushort vk, ushort scan, uint flags)
        {
            var inp = new Native.INPUT { type = 1 };
            inp.U.ki = new Native.KEYBDINPUT { wVk = vk, wScan = scan, dwFlags = flags, dwExtraInfo = Tag };
            return inp;
        }
    }

    // ───────────────────────── Win32 ─────────────────────────
    static class Native
    {
        public delegate IntPtr HookProc(int nCode, IntPtr wParam, IntPtr lParam);

        public static readonly int ShowMeMessage = RegisterWindowMessage("HanEngAuto_ShowWindow");
        [DllImport("user32.dll")] public static extern bool ChangeWindowMessageFilter(int msg, int flag);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ToUnicode(uint vk, uint scan, byte[] state, StringBuilder buf, int size, uint flags);

        /// <summary>이 키(+Shift)가 지금 자판에서 입력하는 글자. 없으면 ""</summary>
        public static string KeyChar(int vk, bool shift)
        {
            var state = new byte[256];
            if (shift) state[0x10] = 0x80;
            var sb = new StringBuilder(4);
            int n = ToUnicode((uint)vk, 0, state, sb, sb.Capacity, 4 /*키보드 상태를 바꾸지 않음*/);
            return n == 1 && sb[0] >= ' ' ? sb.ToString(0, 1) : "";
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct KBDLLHOOKSTRUCT { public uint vkCode, scanCode, flags, time; public IntPtr dwExtraInfo; }

        [StructLayout(LayoutKind.Sequential)]
        public struct MOUSEINPUT { public int dx, dy; public uint mouseData, dwFlags, time; public IntPtr dwExtraInfo; }

        [StructLayout(LayoutKind.Sequential)]
        public struct KEYBDINPUT { public ushort wVk, wScan; public uint dwFlags, time; public IntPtr dwExtraInfo; }

        [StructLayout(LayoutKind.Explicit)]
        public struct InputUnion { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }

        [StructLayout(LayoutKind.Sequential)]
        public struct INPUT { public uint type; public InputUnion U; }

        [StructLayout(LayoutKind.Sequential)]
        public struct RECT
        {
            public int Left, Top, Right, Bottom;
            public Rectangle ToRectangle() { return Rectangle.FromLTRB(Left, Top, Right, Bottom); }
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct POINT { public int X, Y; }

        [StructLayout(LayoutKind.Sequential)]
        public struct MONITORINFO { public int cbSize; public RECT rcMonitor, rcWork; public uint dwFlags; }

        [StructLayout(LayoutKind.Sequential)]
        public struct GUITHREADINFO
        {
            public int cbSize; public uint flags;
            public IntPtr hwndActive, hwndFocus, hwndCapture, hwndMenuOwner, hwndMoveSize, hwndCaret;
            public RECT rcCaret;
        }

        [DllImport("user32.dll", SetLastError = true)]
        public static extern IntPtr SetWindowsHookEx(int idHook, HookProc fn, IntPtr hMod, uint threadId);
        [DllImport("user32.dll")] public static extern bool UnhookWindowsHookEx(IntPtr hhk);
        [DllImport("user32.dll")] public static extern IntPtr CallNextHookEx(IntPtr hhk, int nCode, IntPtr wParam, IntPtr lParam);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr GetModuleHandle(string name);
        [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int vk);
        [DllImport("user32.dll")] public static extern short GetKeyState(int vk);
        [DllImport("user32.dll")] public static extern uint SendInput(uint n, Native.INPUT[] inputs, int size);
        [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint code, uint mapType);
        [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll")] public static extern IntPtr GetKeyboardLayout(uint threadId);
        [DllImport("user32.dll")] public static extern bool GetGUIThreadInfo(uint threadId, ref GUITHREADINFO info);
        [DllImport("imm32.dll")] public static extern IntPtr ImmGetDefaultIMEWnd(IntPtr hwnd);
        [DllImport("user32.dll", SetLastError = true)]
        public static extern IntPtr SendMessageTimeout(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, int flags, int timeout, out IntPtr result);
        [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int RegisterWindowMessage(string name);
        [DllImport("user32.dll")] public static extern bool DestroyIcon(IntPtr h);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, StringBuilder sb, int max);
        [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT r);
        [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
        [DllImport("user32.dll")] public static extern IntPtr GetDesktopWindow();
        [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
        [DllImport("user32.dll")] public static extern bool GetMonitorInfo(IntPtr mon, ref MONITORINFO mi);
        [DllImport("user32.dll", EntryPoint = "GetWindowLong")] static extern int GetWindowLong32(IntPtr hwnd, int idx);
        [DllImport("user32.dll", EntryPoint = "GetWindowLongPtr")] static extern IntPtr GetWindowLong64(IntPtr hwnd, int idx);
        [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
        [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref POINT p);
        [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
        [DllImport("user32.dll")] public static extern IntPtr CreateCursor(IntPtr inst, int x, int y, int w, int h, byte[] andPlane, byte[] xorPlane);
        [DllImport("user32.dll")] public static extern bool DestroyCursor(IntPtr c);
        [DllImport("user32.dll")] public static extern bool SetSystemCursor(IntPtr c, uint id);
        [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint param, IntPtr pv, uint winIni);
        [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
        [DllImport("gdi32.dll")] public static extern IntPtr CreateRoundRectRgn(int l, int t, int r, int b, int w, int h);
        [DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr h);
        [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
        [StructLayout(LayoutKind.Sequential)] public struct SIZE { public int cx, cy; }
        [StructLayout(LayoutKind.Sequential, Pack = 1)] public struct BLENDFUNCTION { public byte BlendOp, BlendFlags, SourceConstantAlpha, AlphaFormat; }
        [DllImport("user32.dll")] public static extern bool UpdateLayeredWindow(IntPtr hwnd, IntPtr hdcDst, ref POINT pptDst, ref SIZE psize, IntPtr hdcSrc, ref POINT pptSrc, int crKey, ref BLENDFUNCTION pblend, int flags);
        [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr hwnd);
        [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr hwnd, IntPtr hdc);
        [DllImport("gdi32.dll")] public static extern IntPtr CreateCompatibleDC(IntPtr hdc);
        [DllImport("gdi32.dll")] public static extern bool DeleteDC(IntPtr hdc);
        [DllImport("gdi32.dll")] public static extern IntPtr SelectObject(IntPtr hdc, IntPtr obj);
        [DllImport("kernel32.dll")] public static extern bool SetProcessWorkingSetSize(IntPtr proc, IntPtr min, IntPtr max);
        [DllImport("user32.dll")] public static extern int GetKeyboardLayoutList(int n, [Out] IntPtr[] list);
        [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        public struct PROCESSENTRY32W
        {
            public uint dwSize, cntUsage, th32ProcessID;
            public IntPtr th32DefaultHeapID;
            public uint th32ModuleID, cntThreads, th32ParentProcessID;
            public int pcPriClassBase;
            public uint dwFlags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string szExeFile;
        }
        [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint pid);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern bool Process32FirstW(IntPtr snap, ref PROCESSENTRY32W pe);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern bool Process32NextW(IntPtr snap, ref PROCESSENTRY32W pe);
        [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);

        public static IntPtr GetWindowLongPtr(IntPtr hwnd, int idx)
        {
            return IntPtr.Size == 8 ? GetWindowLong64(hwnd, idx) : (IntPtr)GetWindowLong32(hwnd, idx);
        }

        public static bool Down(int vk) { return (GetAsyncKeyState(vk) & 0x8000) != 0; }
        public static bool CapsLockOn() { return (GetKeyState(0x14) & 1) != 0; }
    }
}
