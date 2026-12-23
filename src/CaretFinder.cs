// 입력 중인 위치(글동 커서) 찾기
//  1) Windows 기본 캐럿 (메모장, 대부분의 일반 프로그램) — 빠름
//  2) 접근성(MSAA) 캐럿 — 크롬/엣지/브레이브 등 브라우저, 화면 확대기가 쓰는 방식
//  3) UI Automation 텍스트 커서 — 화면 읽기 프로그램이 쓰는 방식 (일렉트론 앱 등)
//  4) 지금 입력칸의 아래 왼쪽
// 2~4 는 다른 프로그램에 물어보는 것이라 시간이 걸릴 수 있어서 백그라운드에서 처리
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Automation;
using System.Windows.Automation.Text;
using System.Windows.Forms;

namespace HanEngAuto
{
    /// <summary>
    /// 지금 입력칸이 비밀번호 칸인지 알아 둠 (비밀번호 칸에서는 변환·미리보기·되돌리기를 모두 하지 않음).
    /// 입력칸이 바뀔 때마다 Windows 가 보내는 접근성 알림(EVENT_OBJECT_FOCUS)을 받아서, 그 칸이 "보호된(비밀번호) 칸"인지 물어봄.
    ///  - 일반 Windows 입력칸: ES_PASSWORD 스타일 (바로 확인)
    ///  - 브라우저(크롬/엣지/파이어폭스), WPF, 새 Windows 앱: 접근성 상태 STATE_SYSTEM_PROTECTED
    /// 물어보는 건 다른 프로그램과 통신이라 백그라운드에서. 다른 프로그램에 아무것도 넣지 않는 방식(OUTOFCONTEXT)이고, 임임 보호 중에는 해제됨.
    /// </summary>
    static class PasswordWatch
    {
        /// <summary>지금 입력칸이 비밀번호 칸 (키보드 후킹에서 바로 읽음)</summary>
        public static volatile bool InPassword;

        delegate void WinEventProc(IntPtr hook, uint ev, IntPtr hwnd, int idObject, int idChild, uint thread, uint time);
        [DllImport("user32.dll")] static extern IntPtr SetWinEventHook(uint evMin, uint evMax, IntPtr mod, WinEventProc proc, uint pid, uint tid, uint flags);
        [DllImport("user32.dll")] static extern bool UnhookWinEvent(IntPtr hook);
        [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int index);
        [DllImport("oleacc.dll")] static extern int AccessibleObjectFromEvent(IntPtr hwnd, int idObject, int idChild, [MarshalAs(UnmanagedType.Interface)] out Accessibility.IAccessible acc, [MarshalAs(UnmanagedType.Struct)] out object child);

        static WinEventProc proc;
        static IntPtr hook;
        static int generation;   // 확인하는 사이에 입력칸이 또 바뀌었으면 옛 결과는 버림

        public static void Watch(bool on)
        {
            if (on == (hook != IntPtr.Zero)) return;
            if (on)
            {
                if (proc == null) proc = OnFocus;
                hook = SetWinEventHook(0x8005 /*EVENT_OBJECT_FOCUS*/, 0x8005, IntPtr.Zero, proc, 0, 0, 0 /*OUTOFCONTEXT*/);
                CheckNow();   // 켜는 순간 이미 비밀번호 칸에 있을 수 있음
            }
            else
            {
                UnhookWinEvent(hook);
                hook = IntPtr.Zero;
                Interlocked.Increment(ref generation);
                InPassword = false;
            }
        }

        static void OnFocus(IntPtr h, uint ev, IntPtr hwnd, int idObject, int idChild, uint thread, uint time)
        {
            Check(hwnd, idObject, idChild);
        }

        /// <summary>지금 키보드 입력을 받는 창 기준으로 한 번 확인</summary>
        public static void CheckNow()
        {
            IntPtr f = CaretFinder.FocusWindow();
            if (f != IntPtr.Zero) Check(f, -4 /*OBJID_CLIENT*/, 0);
        }

        static void Check(IntPtr hwnd, int idObject, int idChild)
        {
            int gen = Interlocked.Increment(ref generation);
            // 일반 Windows 입력칸은 창 스타일만 보면 바로 앎 (빠름)
            if (hwnd != IntPtr.Zero && (GetWindowLong(hwnd, -16 /*GWL_STYLE*/) & 0x20 /*ES_PASSWORD*/) != 0 && IsEditClass(hwnd)) { InPassword = true; return; }
            InPassword = false;
            ThreadPool.QueueUserWorkItem(delegate
            {
                bool pw = false;
                try
                {
                    Accessibility.IAccessible acc; object child;
                    if (AccessibleObjectFromEvent(hwnd, idObject, idChild, out acc, out child) == 0 && acc != null)
                    {
                        object state = acc.get_accState(child ?? 0);
                        pw = state is int && (((int)state) & 0x20000000 /*STATE_SYSTEM_PROTECTED*/) != 0;
                        Marshal.ReleaseComObject(acc);
                    }
                }
                catch { }
                if (gen == Volatile.Read(ref generation)) InPassword = pw;
            });
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder sb, int n);

        /// <summary>ES_PASSWORD(0x20) 는 입력칸이 아닌 창에서는 다른 뜻이라 입력칸 종류인지 확인</summary>
        static bool IsEditClass(IntPtr hwnd)
        {
            var sb = new System.Text.StringBuilder(64);
            GetClassName(hwnd, sb, 64);
            string c = sb.ToString();
            return c.IndexOf("Edit", StringComparison.OrdinalIgnoreCase) >= 0;   // Edit, RichEdit20W, WindowsForms10.EDIT... 등
        }
    }

    /// <summary>
    /// 커서 바로 앞에 실제로 찍힌 글자를 읽음. Windows 가 알려 주는 한/영이 실제와 다른 컴퓨터가 있어서(노트북에서 확인) 단어를 바꾸기 전에 대조함.
    /// 읽은 글자는 비교에만 쓰고 저장하지 않음. 비밀번호 칸에서는 부르지 않음.
    /// </summary>
    static class WordCheck
    {
        const int WaitMs = 100;   // 키보드 후킹 안에서 기다리므로 짧게 (후킹 제한 0.3초)
        static int busy;          // 앞의 읽기가 아직 안 끝났으면 (응답 없는 앱) 기다리지 않음

        /// <summary>커서 앞 count 글자. 못 읽으면 null</summary>
        public static string BeforeCaret(int count)
        {
            // 이 프로그램 창(연습장)은 바로 읽음 — UI Automation 으로 물으면 지금 이 스레드의 대답을 기다리게 됨
            IntPtr focus = CaretFinder.FocusWindow();
            var own = Control.FromHandle(focus) as TextBoxBase;
            if (own != null)
            {
                int end = own.SelectionStart + own.SelectionLength, start = Math.Max(0, end - count);
                return own.Text.Substring(start, end - start);
            }
            uint pid;
            Native.GetWindowThreadProcessId(focus, out pid);
            if (pid == CaretFinder.OwnPid || Interlocked.Exchange(ref busy, 1) == 1) return null;

            string text = null;
            // 입력칸은 창 메시지로 바로 읽음 (UI Automation 보다 훨씬 빠름)
            var cls = new System.Text.StringBuilder(64);
            Native.GetClassName(focus, cls, cls.Capacity);
            bool rich = CaretFinder.IsRichEdit(focus);
            if (rich || cls.ToString().IndexOf("Edit", StringComparison.OrdinalIgnoreCase) >= 0)
            {
                text = FromEdit(focus, count, rich);
                if (text != null || rich) { Interlocked.Exchange(ref busy, 0); return text; }
            }

            var done = new ManualResetEvent(false);
            ThreadPool.QueueUserWorkItem(delegate
            {
                try { text = Read(count); } catch { }
                Interlocked.Exchange(ref busy, 0);
                done.Set();
            });
            return done.WaitOne(WaitMs) ? text : null;
        }

        [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW")] static extern IntPtr GetSel(IntPtr h, int msg, out int start, out int end, int flags, int timeout, out IntPtr result);
        [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode)] static extern IntPtr GetText(IntPtr h, int msg, IntPtr size, System.Text.StringBuilder text, int flags, int timeout, out IntPtr result);

        static string FromEdit(IntPtr h, int count, bool rich)
        {
            int start, end; IntPtr r;
            if (GetSel(h, 0xB0 /*EM_GETSEL*/, out start, out end, 2, WaitMs / 2, out r) == IntPtr.Zero || end <= 0 || end > 100000) return null;
            int size = (rich ? end * 2 : end) + 1;
            var sb = new System.Text.StringBuilder(size);
            if (GetText(h, 0xD /*WM_GETTEXT*/, (IntPtr)size, sb, 2, WaitMs / 2, out r) == IntPtr.Zero) return null;
            if (rich) sb.Replace("\r\n", "\r");   // 서식 입력칸은 줄바꿈을 한 글자로 셈
            if (sb.Length < end) return null;
            int from = Math.Max(0, end - count);
            return sb.ToString(from, end - from);
        }

        /// <summary>UI Automation 은 처음 부를 때 느려서 미리 한 번 불러 둠</summary>
        public static void Warm() { ThreadPool.QueueUserWorkItem(delegate { try { Read(1); } catch { } }); }

        static string Read(int count)
        {
            AutomationElement el = AutomationElement.FocusedElement;
            object p;
            if (el == null || !el.TryGetCurrentPattern(TextPattern.Pattern, out p)) return null;
            TextPatternRange[] sel = ((TextPattern)p).GetSelection();
            if (sel == null || sel.Length == 0) return null;
            TextPatternRange r = sel[0].Clone();
            r.MoveEndpointByRange(TextPatternRangeEndpoint.Start, sel[0], TextPatternRangeEndpoint.End);   // 조합 중인 글자가 선택으로 잡혀 있어도 그 끝부터
            r.MoveEndpointByUnit(TextPatternRangeEndpoint.Start, TextUnit.Character, -count);
            return r.GetText(count + 8);
        }
    }

    static class CaretFinder
    {
        [DllImport("oleacc.dll")]
        static extern int AccessibleObjectFromWindow(IntPtr hwnd, uint objectId, ref Guid iid, [Out, MarshalAs(UnmanagedType.IUnknown)] out object obj);
        static Guid IID_IAccessible = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71");

        /// <summary>지금 키보드 입력을 받는 창</summary>
        public static IntPtr FocusWindow()
        {
            IntPtr fg = Native.GetForegroundWindow();
            if (fg == IntPtr.Zero) return IntPtr.Zero;
            uint pid;
            uint tid = Native.GetWindowThreadProcessId(fg, out pid);
            var gti = new Native.GUITHREADINFO();
            gti.cbSize = Marshal.SizeOf(gti);
            if (Native.GetGUIThreadInfo(tid, ref gti) && gti.hwndFocus != IntPtr.Zero) return gti.hwndFocus;
            return fg;
        }

        /// <summary>
        /// 캐럿 위치를 찾아서 done 을 UI 스레드에서 호출 (못 찾으면 null).
        /// 기본 캐럿이 있으면 바로, 아니면 백그라운드에서 접근성 정보로 찾음.
        /// </summary>
        public static readonly uint OwnPid = (uint)System.Diagnostics.Process.GetCurrentProcess().Id;

        /// <summary>
        /// 서식 입력칸(RichEdit)인지. 여기서 한글을 조합하는 중에 UI Automation 으로 물으면 그 창이 통째로 멈춤 (실측: 창을 닫을 때까지 23초) → 창 메시지와 MSAA 만 씀
        /// </summary>
        public static bool IsRichEdit(IntPtr hwnd)
        {
            var cls = new System.Text.StringBuilder(64);
            Native.GetClassName(hwnd, cls, cls.Capacity);
            return cls.ToString().IndexOf("RichEdit", StringComparison.OrdinalIgnoreCase) >= 0;
        }

        static int uiaSince;   // UI Automation 에 묻는 중이면 시작한 때 (0: 안 묻는 중)

        /// <summary>앞의 물음이 아직 안 끝났으면(멈춘 앱) 5초 동안은 더 묻지 않음 — 답 없는 창에 물음이 쌓이지 않게</summary>
        static Rectangle? AskUia(bool strict)
        {
            int since = Volatile.Read(ref uiaSince), now = Environment.TickCount | 1;
            if (since != 0 && unchecked(now - since) < 5000) return null;
            Volatile.Write(ref uiaSince, now);
            try { return Uia.Caret(strict); }
            catch { return null; }
            finally { Interlocked.CompareExchange(ref uiaSince, 0, now); }
        }

        /// <param name="strict">캐럿이 분명할 때만 (입력 위치 표시용): 숨긴 캐럿·입력칸이 아닌 요소·칸 테두리로 짐작한 자리는 버림</param>
        public static void Find(Control invoker, Action<Rectangle?> done, bool strict = false)
        {
            Rectangle r;
            bool found, hiddenSys = false;
            using (Dpi.PerMonitor())
            {
                found = Caret.TryGet(out r, strict);   // 실제 픽셀 좌표 (보조 모니터 대응)
                if (!found && strict) hiddenSys = Caret.TryGet(out r);   // 안 보이는 기본 캐럿만 있음 (Qt 등)
            }
            if (found) { done(r); return; }

            IntPtr focus = FocusWindow();
            bool rich = IsRichEdit(focus);
            if (rich && hiddenSys && Engine.Composing) { done(r.Width > r.Height / 4 ? new Rectangle(r.Right, r.Top, 1, r.Height) : r); return; }   // 조합 중에는 기본 캐럿을 잠깐 숨기지만 자리는 맞음
            uint pid;
            Native.GetWindowThreadProcessId(focus, out pid);
            if (focus == IntPtr.Zero || pid == OwnPid) { done(null); return; }   // 이 프로그램 창은 기본 캐럿으로 충분

            ThreadPool.QueueUserWorkItem(delegate
            {
                Rectangle? res = null;
                using (Dpi.PerMonitor())
                {
                    Rectangle? m = null, u = null;
                    try { m = FromMsaa(focus, strict); } catch { }
                    if (!rich) u = AskUia(strict || (m != null && !hiddenSys));
                    // 숨긴 기본 캐럿이 있으면(Qt·크롬 계열) MSAA 가 그 자리를 줄 수 있어 혼자서는 안 씀 — UIA 와 같은 자리일 때 보정에만
                    if (hiddenSys) res = u.HasValue ? CaretMath.Refine(u.Value, m) : (Rectangle?)null;
                    else res = m.HasValue ? CaretMath.Refine(m.Value, u) : u;
                    if (strict && res.HasValue && res.Value.Width <= 3) try { res = Snap(res.Value); } catch { }
                }
                try { invoker.BeginInvoke(done, res); } catch { }
            });
        }

        /// <param name="strict">안 보이는 캐럿은 버림. 측정: 크롬 계열은 입력칸 밖을 클릭한 뒤에도 옛 캐럿 자리를 주지만 상태에 STATE_SYSTEM_INVISIBLE 이 붙음 (입력칸 안이면 0)</param>
        static Rectangle? FromMsaa(IntPtr hwnd, bool strict)
        {
            object o;
            if (AccessibleObjectFromWindow(hwnd, 0xFFFFFFF8 /*OBJID_CARET*/, ref IID_IAccessible, out o) != 0 || o == null) return null;
            try
            {
                var acc = o as Accessibility.IAccessible;
                if (acc == null) return null;
                if (strict)
                {
                    object st = acc.get_accState(0);
                    if (!(st is int) || (((int)st) & 0x8000 /*STATE_SYSTEM_INVISIBLE*/) != 0) return null;
                }
                int l, t, w, h;
                acc.accLocation(out l, out t, out w, out h, 0 /*CHILDID_SELF*/);
                if ((w <= 0 && h <= 0) || (l == 0 && t == 0)) return null;
                return new Rectangle(l, t, Math.Max(1, w), Math.Max(1, h));
            }
            finally { Marshal.ReleaseComObject(o); }
        }

        static Rectangle snapRaw, snapped;   // 접근성 정보가 준 자리, 그때 실제 픽셀로 찾은 자리

        /// <summary>
        /// 접근성 정보의 캐럿 x 는 소수점을 버린 값이라 0.5~1.5px 왼쪽으로 치우칠 때가 있음 (브레이브 주소창에서 실측).
        /// 그 자리 주변 몇 픽셀에서 실제로 그려진 세로선을 찾아 맞춤. 깜빡여서 안 보일 때는 같은 자리에서 찾았던 값을 씀. 읽은 픽셀은 저장하지 않음.
        /// </summary>
        static Rectangle Snap(Rectangle r)
        {
            const int Pad = 6, Above = 4;
            if (r.Height < 8 || r.Height > 200) return r;
            int w = Pad * 2 + 1, h = r.Height + Above * 2;
            var px = new int[w * h];
            using (var bmp = new Bitmap(w, h, System.Drawing.Imaging.PixelFormat.Format32bppRgb))
            {
                using (Graphics g = Graphics.FromImage(bmp)) g.CopyFromScreen(r.Left - Pad, r.Top - Above, 0, 0, bmp.Size);
                var d = bmp.LockBits(new Rectangle(0, 0, w, h), System.Drawing.Imaging.ImageLockMode.ReadOnly, bmp.PixelFormat);
                Marshal.Copy(d.Scan0, px, 0, px.Length);
                bmp.UnlockBits(d);
            }
            int start, width;
            if (CaretMath.FindLine(px, w, h, Above, Pad, out start, out width))
            {
                snapRaw = r;
                snapped = new Rectangle(r.Left - Pad + start, r.Top, width, r.Height);
                return snapped;
            }
            return r == snapRaw ? snapped : r;
        }

        /// <summary>지금 포커스된 입력칸의 화면 영역(실제 픽셀)을 백그라운드에서 물어서 done 을 UI 스레드에서 호출 (모르면 null)</summary>
        public static void FocusBounds(Control invoker, Action<Rectangle?> done)
        {
            ThreadPool.QueueUserWorkItem(delegate
            {
                Rectangle? r = null;
                using (Dpi.PerMonitor()) { try { r = Uia.FocusBounds(); } catch { } }
                try { invoker.BeginInvoke(done, r); } catch { }
            });
        }

        /// <summary>UI Automation 은 처음 쓸 때만 불러옴 (안 쓰면 메모리를 차지하지 않음)</summary>
        /// <summary>
        /// 옛 WPF(.NET Framework 4.7.2 이하 대상)는 글자 영역을 "창 안쪽 왼쪽 위 + 배율을 곱하지 않은 거리"로 알려 줌
        /// (실측 175%: 실제 1684, 알려 준 값 1565) → 배율을 곱해 바로잡음. 4.8 대상과 .NET 8·10 은 맞게 주므로 건드리지 않음 (글자 높이로 구분).
        /// </summary>
        static class OldWpf
        {
            [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
            struct Module
            {
                public int Size, Id, Pid, A, B; public IntPtr Base; public int BaseSize; public IntPtr Handle;
                [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Name;
                [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Path;
            }
            [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr CreateToolhelp32Snapshot(int flags, uint pid);
            [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool Module32FirstW(IntPtr snap, ref Module m);
            [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool Module32NextW(IntPtr snap, ref Module m);
            [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
            [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);
            static readonly object gate = new object();
            static IntPtr last;
            static bool lastOld;

            public static System.Windows.Rect Fix(IntPtr hwnd, System.Windows.Rect r, TextPatternRange at)
            {
                if (!IsOld(hwnd)) return r;
                double k;
                try { k = GetDpiForWindow(hwnd) / 96.0; } catch (EntryPointNotFoundException) { return r; }   // Windows 10 1607 이전
                var o = new Native.POINT();
                object size = at.GetAttributeValue(TextPattern.FontSizeAttribute);   // pt. 글꼴이 섞여 있으면 숫자가 아님
                if (k <= 1 || !(size is double) || (double)size <= 0) return r;
                double line = 1.33;   // 글꼴 크기 대비 한 줄 높이
                try { using (var f = new FontFamily(at.GetAttributeValue(TextPattern.FontNameAttribute) as string)) line = (double)f.GetLineSpacing(FontStyle.Regular) / f.GetEmHeight(FontStyle.Regular); } catch (ArgumentException) { }
                if (!CaretMath.Unscaled(r.Height, (double)size * 96 / 72 * line, k) || !Native.ClientToScreen(hwnd, ref o)) return r;
                return new System.Windows.Rect(Math.Round(o.X + (r.Left - o.X) * k), Math.Round(o.Y + (r.Top - o.Y) * k), r.Width * k, r.Height * k);
            }

            static bool IsOld(IntPtr hwnd)
            {
                lock (gate)
                {
                    if (hwnd == last) return lastOld;
                    last = hwnd; lastOld = false;
                    var cls = new System.Text.StringBuilder(64);
                    Native.GetClassName(hwnd, cls, cls.Capacity);
                    if (!cls.ToString().StartsWith("HwndWrapper[", StringComparison.Ordinal)) return false;
                    uint pid;
                    Native.GetWindowThreadProcessId(hwnd, out pid);
                    IntPtr snap = CreateToolhelp32Snapshot(0x18 /*MODULE | MODULE32*/, pid);
                    if (snap == (IntPtr)(-1)) return false;
                    try
                    {
                        var m = new Module(); m.Size = Marshal.SizeOf(typeof(Module));
                        for (bool ok = Module32FirstW(snap, ref m); ok && !lastOld; ok = Module32NextW(snap, ref m))
                            lastOld = string.Equals(m.Name, "wpfgfx_v0400.dll", StringComparison.OrdinalIgnoreCase);
                    }
                    finally { CloseHandle(snap); }
                    return lastOld;
                }
            }
        }

        static class Uia
        {
            public static Rectangle? FocusBounds()
            {
                AutomationElement el = AutomationElement.FocusedElement;
                if (el == null) return null;
                System.Windows.Rect b = el.Current.BoundingRectangle;   // (Qt 는 글꼴 크기 정보를 주지 않아서 칸 영역을 씀)
                if (b.IsEmpty || b.Width <= 0 || b.Height <= 0) return null;
                return new Rectangle((int)b.Left, (int)b.Top, (int)b.Width, (int)b.Height);
            }

            public static Rectangle? Caret(bool strict)
            {
                AutomationElement el = AutomationElement.FocusedElement;
                if (el == null || (strict && !Editable(el))) return null;   // 버튼·목록·카드·읽기 전용 페이지 등 글을 칠 수 없는 곳엔 캐럿이 없음
                object p;
                if (el.TryGetCurrentPattern(TextPattern.Pattern, out p))
                {
                    TextPatternRange[] sel = ((TextPattern)p).GetSelection();
                    if (sel != null && sel.Length > 0)
                    {
                        TextPatternRange src = sel[0];   // rects 를 준 범위
                        System.Windows.Rect[] rects = Valid(src.GetBoundingRectangles());
                        if (rects.Length == 0)
                        {
                            // 글동 커서는 폭이 0 이라 영역이 안 나옴 → 바로 앞 글동의 오른쪽 끝을 캐럿으로 봄
                            TextPatternRange c = sel[0].Clone();
                            c.MoveEndpointByUnit(TextPatternRangeEndpoint.Start, TextUnit.Character, -1);
                            rects = Valid(c.GetBoundingRectangles());
                            src = c;
                            if (rects.Length == 0)
                            {
                                // 줄 맨 앞이라 앞 글자가 없음 → 바로 뒤 글자의 왼쪽 끝
                                c = sel[0].Clone();
                                c.MoveEndpointByUnit(TextPatternRangeEndpoint.End, TextUnit.Character, 1);
                                rects = Valid(c.GetBoundingRectangles());
                                if (rects.Length > 0)
                                {
                                    System.Windows.Rect f = OldWpf.Fix(FocusWindow(), rects[0], c);
                                    return new Rectangle((int)Math.Round(f.Left), (int)f.Top, 1, (int)Math.Max(1, f.Height));
                                }
                            }
                        }
                        if (rects.Length > 0)
                        {
                            System.Windows.Rect rr = OldWpf.Fix(FocusWindow(), rects[rects.Length - 1], sel[0]);
                            return new Rectangle(CaretMath.RangeX(rr.Left, rr.Right, src.GetText(1).Length == 0), (int)rr.Top, 1, (int)Math.Max(1, rr.Height));
                        }
                    }
                }
                if (strict) return null;   // 글자 위치를 모르면 짐작해서 표시하지 않음
                // 글동 위치를 못 주는 입력칸이면 그 칸의 아래 왼쪽
                System.Windows.Rect b = el.Current.BoundingRectangle;
                if (!b.IsEmpty && b.Width > 0 && b.Height > 0 && b.Height < 400)
                    return new Rectangle((int)b.Left + 6, (int)b.Top, 1, (int)b.Height);
                return null;
            }

            /// <summary>egui(크래프트 애니띵 등)는 캐럿 영역을 NaN 으로 줄 때가 많음 → 정수로 바꾸면 화면 밖 좌표가 되어 표시가 사라지거나 깜빡였음</summary>
            static System.Windows.Rect[] Valid(System.Windows.Rect[] rs)
            {
                return Array.FindAll(rs ?? new System.Windows.Rect[0], r => !r.IsEmpty
                    && !double.IsNaN(r.Left) && !double.IsNaN(r.Top) && !double.IsNaN(r.Width) && !double.IsNaN(r.Height)
                    && !double.IsInfinity(r.Left) && !double.IsInfinity(r.Top) && !double.IsInfinity(r.Width) && !double.IsInfinity(r.Height)
                    && Math.Abs(r.Left) < 100000 && Math.Abs(r.Top) < 100000);
            }

            /// <summary>
            /// 글을 칠 수 있는 칸: 입력칸·문서 종류이고 읽기 전용이 아님.
            /// (Qt 는 목록 항목·카드도 '값 바꿀 수 있음'으로 알려서 그것만으로는 판단하지 않음)
            /// </summary>
            static bool Editable(AutomationElement el)
            {
                ControlType t = el.Current.ControlType;
                if (t != ControlType.Edit && t != ControlType.Document) return false;
                object v;
                return !el.TryGetCurrentPattern(ValuePattern.Pattern, out v) || !((ValuePattern)v).Current.IsReadOnly;
            }
        }
    }
}
