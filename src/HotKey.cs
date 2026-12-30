// 단축키: 저장 형식, 이름 표시, "클릭한 뒤 키를 누르면 저장" 방식의 입력 컨트롤
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace HanEngAuto
{
    /// <summary>키 하나 + Ctrl/Alt/Shift 조합. Vk 가 왼쪽/오른쪽 Shift·Ctrl·Alt 이면 "그 키만 눌렀다 떼기"</summary>
    public struct HotKey
    {
        public int Vk;
        public bool Ctrl, Alt, Shift;

        public static readonly HotKey None = new HotKey();
        public static readonly HotKey Backspace = new HotKey(0x08, false, false, false);

        public HotKey(int vk, bool ctrl, bool alt, bool shift) { Vk = vk; Ctrl = ctrl; Alt = alt; Shift = shift; }

        public bool IsNone { get { return Vk == 0; } }
        /// <summary>한/영 키 (오른쪽 Alt 가 한/영 키인 자판에서는 오른쪽 Alt 로도 들어옴). 혼자 눌렀을 때 동작</summary>
        public bool IsHangulKey { get { return Vk == 0x15; } }
        public bool IsModifierOnly { get { return IsModifierVk(Vk); } }
        public static bool IsModifierVk(int vk) { return vk >= 0xA0 && vk <= 0xA5; }

        public bool Same(HotKey o) { return Vk == o.Vk && Ctrl == o.Ctrl && Alt == o.Alt && Shift == o.Shift; }

        public string Serialize()
        {
            if (IsNone) return "";
            return Vk.ToString("X2") + ":" + (Ctrl ? "c" : "") + (Alt ? "a" : "") + (Shift ? "s" : "");
        }

        public static HotKey Parse(string s)
        {
            if (string.IsNullOrEmpty(s)) return None;
            string[] p = s.Split(':');
            int vk;
            if (!int.TryParse(p[0], System.Globalization.NumberStyles.HexNumber, null, out vk) || vk <= 0 || vk > 0xFE) return None;
            string m = p.Length > 1 ? p[1] : "";
            if (vk == 0xA5 || vk == 0x15) return new HotKey(0x15, false, false, false);   // 오른쪽 Alt = 한/영 키로 통일
            return new HotKey(vk, m.Contains("c"), m.Contains("a"), m.Contains("s"));
        }

        /// <summary>여러 단축키를 쉼표로 이어 저장 (한 기능에 여러 키)</summary>
        public static string Join(List<HotKey> keys)
        {
            return string.Join(",", keys.ConvertAll(k => k.Serialize()).ToArray());
        }

        public static List<HotKey> ParseList(string s)
        {
            var list = new List<HotKey>();
            foreach (string part in (s ?? "").Split(','))
            {
                HotKey k = Parse(part.Trim());
                if (!k.IsNone && !list.Exists(o => o.Same(k))) list.Add(k);
            }
            return list;
        }

        public static List<HotKey> Of(params HotKey[] keys) { return new List<HotKey>(keys); }

        public override string ToString()
        {
            if (IsNone) return "설정 안 됨";
            if (Shift && !Ctrl && !Alt) { char c = Shifted(Vk); if (c != 0) return c.ToString(); }   // Shift + / → ?
            string prefix = (Ctrl ? "Ctrl + " : "") + (Alt ? "Alt + " : "") + (Shift ? "Shift + " : "");
            return prefix + KeyName(Vk);
        }

        /// <summary>한국어 자판에서 Shift 와 함께 누르면 나오는 기호 (없으면 0)</summary>
        static char Shifted(int vk)
        {
            if (vk >= 0x30 && vk <= 0x39) return ")!@#$%^&*("[vk - 0x30];
            if (vk >= 0xBA && vk <= 0xC0) return ":+<_>?~"[vk - 0xBA];
            return vk >= 0xDB && vk <= 0xDE ? "{|}\""[vk - 0xDB] : '\0';
        }

        [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code, uint type);

        public static string KeyName(int vk)
        {
            switch (vk)
            {
                case 0x08: return "Backspace";
                case 0x09: return "Tab";
                case 0x0D: return "Enter";
                case 0x13: return "Pause";
                case 0x14: return "Caps Lock";
                case 0x15: return "한/영 (오른쪽 Alt)";
                case 0x19: return "한자";
                case 0x1B: return "Esc";
                case 0x20: return "Space";
                case 0x21: return "Page Up";
                case 0x22: return "Page Down";
                case 0x23: return "End";
                case 0x24: return "Home";
                case 0x25: return "←";
                case 0x26: return "↑";
                case 0x27: return "→";
                case 0x28: return "↓";
                case 0x2C: return "Print Screen";
                case 0x2D: return "Insert";
                case 0x2E: return "Delete";
                case 0x5D: return "메뉴 키";
                case 0x6A: return "Num *";
                case 0x6B: return "Num +";
                case 0x6D: return "Num -";
                case 0x6E: return "Num .";
                case 0x6F: return "Num /";
                case 0x90: return "Num Lock";
                case 0x91: return "Scroll Lock";
                case 0xA0: return "왼쪽 Shift";
                case 0xA1: return "오른쪽 Shift";
                case 0xA2: return "왼쪽 Ctrl";
                case 0xA3: return "오른쪽 Ctrl";
                case 0xA4: return "왼쪽 Alt";
                case 0xA5: return "오른쪽 Alt";
            }
            if (vk >= 0x30 && vk <= 0x39) return ((char)vk).ToString();
            if (vk >= 0x41 && vk <= 0x5A) return ((char)vk).ToString();
            if (vk >= 0x60 && vk <= 0x69) return "Num " + (vk - 0x60);
            if (vk >= 0x70 && vk <= 0x87) return "F" + (vk - 0x6F);
            uint ch = MapVirtualKey((uint)vk, 2 /*MAPVK_VK_TO_CHAR*/) & 0xFFFF;
            if (ch > 32) return ((char)ch).ToString();
            return "키 " + vk.ToString("X2");
        }

        /// <summary>글자를 치는 데 쓰는 키인지 (Ctrl/Alt 없이 단축키로 쓰면 입력이 안 됨)</summary>
        public static bool IsTypingKey(int vk)
        {
            return (vk >= 0x30 && vk <= 0x39) || (vk >= 0x41 && vk <= 0x5A) || vk == 0x20 || vk == 0x0D || vk == 0x09 ||
                   (vk >= 0x60 && vk <= 0x6F) || (vk >= 0xBA && vk <= 0xC0) || (vk >= 0xDB && vk <= 0xDF);
        }
    }

    /// <summary>
    /// 클릭하면 "키를 누르세요" 상태가 되고, 누른 키(조합)를 저장. 다른 곳을 클릭하면 취소 (Esc 도 키로 지정할 수 있게).
    /// Shift/Ctrl/Alt 하나만 눌렀다 떼면 그 키 하나로 저장 (예: 오른쪽 Ctrl).
    /// </summary>
    sealed class KeyCapture : Control, IMessageFilter
    {
        /// <summary>키를 입력받는 동안에는 프로그램의 키보드 처리(단축키/변환)를 잠시 멈춤</summary>
        public static volatile bool Capturing;

        HotKey key;
        bool capturing, otherPressed;
        int pendingMod;
        public Func<HotKey, string> Validate;   // 문제가 있으면 안내 문구, 없으면 null
        const string EmptyText = "+ 키 추가", AskText = "키를 누르세요 (빈 곳 클릭: 취소)";
        public event EventHandler KeyChanged;

        public KeyCapture()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint |
                     ControlStyles.ResizeRedraw | ControlStyles.Selectable, true);
            Cursor = Cursors.Hand;
            TabStop = true;
        }

        /// <summary>지금 보이는 글자에 맞는 너비 (키를 기다리는 동안은 안내 문구만큼 넓어짐)</summary>
        public void Fit()
        {
            Text = capturing ? AskText : key.IsNone ? EmptyText : key.ToString();
            Size = new Size(Math.Max(TextRenderer.MeasureText(Text, Font).Width, Font.Height) + Font.Height / 2, (int)(Font.Height * 1.7f));
            Invalidate();
        }

        // Space·Enter 로도 시작 (키보드만 쓰는 경우)
        protected override void OnKeyUp(KeyEventArgs e) { base.OnKeyUp(e); if (!capturing && !justSet && (e.KeyCode == Keys.Space || e.KeyCode == Keys.Enter)) OnClick(EventArgs.Empty); justSet = false; }
        bool justSet;   // 방금 Space 를 단축키로 지정했으면 그 키를 떼는 것은 무시

        public HotKey Key
        {
            get { return key; }
            set { key = value; Fit(); }
        }

        protected override void OnClick(EventArgs e)
        {
            Focus();
            if (!capturing) Application.AddMessageFilter(this);
            capturing = true;
            Capturing = true;
            pendingMod = 0;
            otherPressed = false;
            Fit();
            base.OnClick(e);
        }

        void Stop()
        {
            if (capturing) Application.RemoveMessageFilter(this);
            capturing = false;
            Capturing = false;
            pendingMod = 0;
            Fit();
        }

        protected override void OnLostFocus(EventArgs e) { if (capturing) Stop(); base.OnLostFocus(e); }
        protected override void Dispose(bool disposing) { if (capturing) { Application.RemoveMessageFilter(this); Capturing = false; } base.Dispose(disposing); }

        // 입력받는 중에 이 칸 밖(빈 곳·다른 칸 등)을 누르면 취소. 빈 곳은 포커스를 가져가지 않아서 따로 봐야 함
        public bool PreFilterMessage(ref Message m)
        {
            if (capturing && (m.Msg == 0x201 || m.Msg == 0x204 || m.Msg == 0x207 || m.Msg == 0xA1 || m.Msg == 0xA4) && m.HWnd != Handle) Stop();
            return false;
        }

        static int SpecificModifier(int vk, long lParam)
        {
            bool extended = ((lParam >> 24) & 1) != 0;
            int scan = (int)((lParam >> 16) & 0xFF);
            if (vk == 0x10) return scan == 0x36 ? 0xA1 : 0xA0;
            if (vk == 0x11) return extended ? 0xA3 : 0xA2;
            if (vk == 0x12) return extended ? 0xA5 : 0xA4;
            return vk;
        }

        [DllImport("user32.dll")] static extern short GetKeyState(int vk);
        [DllImport("imm32.dll")] static extern uint ImmGetVirtualKey(IntPtr hwnd);
        static bool Down(int vk) { return GetKeyState(vk) < 0; }

        // 폼이 Tab/Enter/Alt 같은 키를 먼저 가져가지 않도록 메시지 단계에서 가로챔
        public override bool PreProcessMessage(ref Message m)
        {
            if (!capturing) return base.PreProcessMessage(ref m);
            int msg = m.Msg;
            int vk = m.WParam.ToInt32();
            long lp = m.LParam.ToInt64();
            if (msg == 0x100 || msg == 0x104) { OnCaptureDown(vk, lp); return true; }
            if (msg == 0x101 || msg == 0x105) { OnCaptureUp(vk, lp); return true; }
            return base.PreProcessMessage(ref m);
        }

        void OnCaptureDown(int vk, long lp)
        {
            if (vk == 0x10 || vk == 0x11 || vk == 0x12)
            {
                if (pendingMod == 0) pendingMod = SpecificModifier(vk, lp);
                return;
            }
            if (vk == 0x5B || vk == 0x5C) return;   // Windows 키는 시작 메뉴가 열려서 쓰지 않음
            otherPressed = true;
            // 한/영 키는 입력기가 먼저 가져가서 "입력기 처리 키(E5)"로 올 수 있음 → 실제 키를 물어봄
            if (vk == 0xE5) { int real = (int)ImmGetVirtualKey(Handle); if (real != 0) vk = real; }
            if (vk == 0x15) { Accept(new HotKey(0x15, false, false, false)); return; }
            bool c = Down(0x11), a = Down(0x12), s = Down(0x10);
            Accept(new HotKey(vk, c, a, s));
        }

        void OnCaptureUp(int vk, long lp)
        {
            if (vk != 0x10 && vk != 0x11 && vk != 0x12) return;
            int spec = SpecificModifier(vk, lp);
            if (!otherPressed && pendingMod == spec) Accept(new HotKey(spec == 0xA5 ? 0x15 : spec, false, false, false));   // 오른쪽 Alt = 한/영 키
            else if (!Down(0x10) && !Down(0x11) && !Down(0x12)) { pendingMod = 0; otherPressed = false; }
        }

        void Accept(HotKey hk)
        {
            justSet = true;
            Stop();
            string err = Validate != null ? Validate(hk) : null;
            if (err != null)
            {
                MessageBox.Show(FindForm(), "[" + hk + "] " + err, "단축키 설정", MessageBoxButtons.OK, MessageBoxIcon.Information);
                return;
            }
            key = hk;
            Fit();
            if (KeyChanged != null) KeyChanged(this, EventArgs.Empty);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            bool add = key.IsNone;
            Color fill = capturing ? Theme.Soft : BackColor;
            Color border = capturing || (Focused && ShowFocusCues) ? Theme.Blue : add ? Theme.Off : fill;
            if (border != BackColor) Theme.Box(e.Graphics, ClientRectangle, Font.Height * 0.38f, fill, border, add && !capturing);
            TextRenderer.DrawText(e.Graphics, Text, Font, ClientRectangle, !Enabled ? Theme.Dim : capturing || add ? Theme.Blue : Theme.Ink,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix);
        }
        protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
    }

    /// <summary>
    /// 한 기능의 단축키 목록: 등록된 키마다 [키 ×] 칸, 맨 끝에 [+ 키 추가] 칸. 키를 클릭하면 다른 키로 바꾸기, × 는 빼기.
    /// </summary>
    sealed class KeyList : FlowLayoutPanel
    {
        List<HotKey> keys = new List<HotKey>();
        public Func<HotKey, string> Validate;
        public event EventHandler Changed;

        public KeyList(Color back)
        {
            BackColor = back;
            AutoSize = true;
            AutoSizeMode = AutoSizeMode.GrowAndShrink;
            WrapContents = true;
            Margin = Padding.Empty;
        }

        public void Fit(Font font, int width)
        {
            MaximumSize = new Size(width, 0);
            if (Font == font) return;
            Font = font;
            Rebuild();
        }

        public List<HotKey> Keys
        {
            get { return new List<HotKey>(keys); }
            set { keys = new List<HotKey>(value); Rebuild(); }
        }

        void Rebuild()
        {
            SuspendLayout();
            while (Controls.Count > 0) { Control c = Controls[0]; Controls.RemoveAt(0); c.Dispose(); }
            int gap = Font.Height / 3;
            for (int i = 0; i < keys.Count; i++)
            {
                int idx = i;
                var chip = new DoubleBufferedPanel { Margin = new Padding(0, 0, gap, gap) };
                chip.Paint += delegate (object s, PaintEventArgs e) { Theme.Box(e.Graphics, chip.ClientRectangle, Font.Height * 0.38f, Theme.Key, Theme.Line); };
                var kc = new KeyCapture { Font = Font, BackColor = Theme.Key, Key = keys[i], Location = new Point(2, 2) };
                kc.Validate = hk => Check(hk, idx);
                kc.KeyChanged += delegate { keys[idx] = kc.Key; Fire(); };
                var del = new Btn("×", Font, Look.Plain) { BackColor = Theme.Key, AccessibleName = keys[i] + " 빼기", Top = 2, Size = new Size((int)(Font.Height * 1.3f), kc.Height) };
                del.Click += delegate { keys.RemoveAt(idx); Fire(); };
                Action fit = delegate { del.Left = kc.Right; chip.Size = new Size(del.Right + 2, kc.Height + 4); };
                kc.SizeChanged += delegate { fit(); };
                fit();
                chip.Controls.Add(kc);
                chip.Controls.Add(del);
                Controls.Add(chip);
            }
            var add = new KeyCapture { Font = Font, Margin = new Padding(0, 2, 0, gap) };
            add.Fit();
            add.Validate = hk => Check(hk, -1);
            add.KeyChanged += delegate { keys.Add(add.Key); Fire(); };
            Controls.Add(add);
            ResumeLayout();
        }

        /// <param name="index">바꾸는 칸 번호, 새로 추가하면 -1</param>
        string Check(HotKey hk, int index)
        {
            for (int i = 0; i < keys.Count; i++)
                if (i != index && keys[i].Same(hk)) return "이미 등록된 키입니다.";
            return Validate != null ? Validate(hk) : null;
        }

        void Fire()
        {
            // 키 칸의 이벤트 안에서 그 칸을 지우면 안 되므로 다음 차례에 다시 그림
            BeginInvoke((MethodInvoker)delegate { Theme.KeepScroll(this, Rebuild); if (Changed != null) Changed(this, EventArgs.Empty); });
        }
    }
}
