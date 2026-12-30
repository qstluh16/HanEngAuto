// 설정 창에 쓰는 색과 부품 (스위치, 버튼, 고르기 상자, 숫자 칸, 한 줄, 목록)
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using Microsoft.Win32;

namespace HanEngAuto
{
    /// <summary>창 색. 밝은 화면과 어두운 화면 두 벌</summary>
    static class Theme
    {
        [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr h, int attr, ref int v, int size);
        [DllImport("uxtheme.dll", CharSet = CharSet.Unicode)] static extern int SetWindowTheme(IntPtr h, string app, string id);

        public static bool Dark { get; private set; }

        static Color C(int light, int dark) { return Color.FromArgb(unchecked((int)0xFF000000) | (Dark ? dark : light)); }
        public static Color Bg { get { return C(0xFFFFFF, 0x1B1D22); } }
        public static Color Side { get { return C(0xF4F5F7, 0x15171B); } }
        public static Color Ink { get { return C(0x15181E, 0xECEEF2); } }
        public static Color Sub { get { return C(0x5D6573, 0xA0A7B4); } }
        public static Color Line { get { return C(0xE6E8EC, 0x2E3139); } }
        public static Color Blue { get { return C(0x2563EB, 0x5B8CFF); } }
        public static Color OnBlue { get { return C(0xFFFFFF, 0x0C1220); } }
        public static Color Soft { get { return C(0xE8EFFE, 0x22304F); } }
        public static Color Off { get { return C(0xC5CAD3, 0x4A4F5A); } }
        public static Color Key { get { return C(0xF4F5F7, 0x262930); } }
        public static Color Dim { get { return C(0xA9AFBA, 0x5F6572); } }

        /// <param name="mode">0: 윈도우 설정 따름, 1: 밝게, 2: 어둡게</param>
        public static bool WantDark(int mode)
        {
            if (mode != 0) return mode == 2;
            try { return 0.Equals(Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", 1)); }
            catch { return false; }
        }

        public static void Use(int mode) { Dark = WantDark(mode); }

        /// <summary>창의 제목 표시줄도 같은 색으로 (지원하지 않는 Windows 에서는 그대로)</summary>
        public static void Title(Form f)
        {
            int on = Dark ? 1 : 0;
            Action set = delegate { try { DwmSetWindowAttribute(f.Handle, 20 /*DWMWA_USE_IMMERSIVE_DARK_MODE*/, ref on, 4); } catch { } };
            f.HandleCreated += delegate { set(); };
            if (f.IsHandleCreated) set();
        }

        /// <summary>스크롤 막대를 어두운 색으로</summary>
        public static void Bars(Control c)
        {
            if (!Dark) return;
            c.HandleCreated += delegate { SetWindowTheme(c.Handle, "DarkMode_Explorer", null); };
            if (c.IsHandleCreated) SetWindowTheme(c.Handle, "DarkMode_Explorer", null);
        }

        [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, int m, IntPtr w, IntPtr l);
        [DllImport("user32.dll")] static extern bool RedrawWindow(IntPtr h, IntPtr rect, IntPtr rgn, uint flags);

        /// <summary>안의 여러 칸을 바꾸는 동안 그리지 않다가 끝난 뒤 한 번만 그림 (깜빡임 없이, 빠르게)</summary>
        public static void DrawOnce(Control c, Action change)
        {
            if (!c.IsHandleCreated || !c.Visible) { change(); return; }
            SendMessage(c.Handle, 0x0B /*WM_SETREDRAW*/, IntPtr.Zero, IntPtr.Zero);
            try { change(); }
            finally
            {
                SendMessage(c.Handle, 0x0B, (IntPtr)1, IntPtr.Zero);
                RedrawWindow(c.Handle, IntPtr.Zero, IntPtr.Zero, 0x585 /*INVALIDATE | ERASE | ALLCHILDREN | UPDATENOW | FRAME*/);
            }
        }

        /// <summary>안의 내용을 바꾸는 동안 페이지가 다른 곳으로 스크롤되지 않게 함</summary>
        public static void KeepScroll(Control c, Action change)
        {
            var page = c as ScrollableControl;
            while (c != null && (page == null || !page.AutoScroll)) { c = c.Parent; page = c as ScrollableControl; }
            Point at = page == null ? Point.Empty : page.AutoScrollPosition;
            change();
            if (page != null) page.AutoScrollPosition = new Point(-at.X, -at.Y);
        }

        public static void Box(Graphics g, Rectangle r, float radius, Color fill, Color border, bool dashed = false)
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            using (var path = Art.RoundRect(new RectangleF(r.X + 0.5f, r.Y + 0.5f, r.Width - 1.5f, r.Height - 1.5f), radius))
            {
                using (var b = new SolidBrush(fill)) g.FillPath(b, path);
                if (border != fill) using (var p = new Pen(border) { DashStyle = dashed ? DashStyle.Dash : DashStyle.Solid }) g.DrawPath(p, path);
            }
        }
    }

    sealed class DoubleBufferedPanel : Panel
    {
        public DoubleBufferedPanel()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
        }
    }

    /// <summary>글자 앞에 빈틈이 없는 Label (다른 줄과 왼쪽을 맞춤)</summary>
    sealed class PlainText : Label
    {
        protected override void OnPaint(PaintEventArgs e)
        {
            TextRenderer.DrawText(e.Graphics, Text, Font, ClientRectangle, ForeColor, TextFormatFlags.NoPadding | TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix);
        }
    }

    /// <summary>위에서 아래로 쌓이는 스크롤 화면 (메뉴 하나)</summary>
    sealed class Page : FlowLayoutPanel
    {
        /// <summary>크기와 자리를 정하는 일들. 창 크기나 모니터 배율이 바뀌면 만든 순서대로 다시 함</summary>
        public List<Action> Sizes;
        public bool Stale;   // 안 보이는 동안 창 크기가 바뀜 → 보일 때 다시 맞춤

        public void Fit()
        {
            Stale = false;
            Theme.DrawOnce(this, delegate
            {
                SuspendLayout();
                foreach (Action a in Sizes) a();
                ResumeLayout();
            });
        }

        public Page()
        {
            FlowDirection = FlowDirection.TopDown;
            WrapContents = false;
            AutoScroll = true;
            DoubleBuffered = true;
            Visible = false;
            BackColor = Theme.Bg;
            Theme.Bars(this);
        }
    }

    /// <summary>둥근 on/off 스위치</summary>
    sealed class Toggle : Control
    {
        bool on;
        public event EventHandler CheckedChanged;

        public Toggle()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw | ControlStyles.Selectable, true);
            SetStyle(ControlStyles.StandardDoubleClick, false);   // 빠르게 두 번 눌러도 두 번 바뀌게
            Cursor = Cursors.Hand;
            TabStop = true;
        }

        public bool Checked
        {
            get { return on; }
            set { if (on == value) return; Set(value); if (CheckedChanged != null) CheckedChanged(this, EventArgs.Empty); }
        }

        /// <summary>이벤트 없이 값만 맞춤</summary>
        public void Set(bool value) { if (on == value) return; on = value; Invalidate(); if (IsHandleCreated) AccessibilityNotifyClients(AccessibleEvents.StateChange, -1); }

        protected override void OnClick(EventArgs e) { Focus(); Checked = !Checked; base.OnClick(e); }
        protected override void OnKeyDown(KeyEventArgs e) { if (e.KeyCode == Keys.Space) Checked = !Checked; base.OnKeyDown(e); }
        protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
        protected override void OnLostFocus(EventArgs e) { Invalidate(); base.OnLostFocus(e); }
        protected override void OnEnabledChanged(EventArgs e) { Invalidate(); base.OnEnabledChanged(e); }

        // 화면 읽기 프로그램이 '켜짐/꺼짐'을 읽을 수 있게
        protected override AccessibleObject CreateAccessibilityInstance() { return new Acc(this); }
        sealed class Acc : ControlAccessibleObject
        {
            readonly Toggle t;
            public Acc(Toggle t) : base(t) { this.t = t; }
            public override AccessibleRole Role { get { return AccessibleRole.CheckButton; } }
            public override AccessibleStates State { get { return base.State | (t.on ? AccessibleStates.Checked : 0); } }
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            float h = Height - 2, w = Width - 2, gap = Math.Max(2f, h * 0.13f), d = h - gap * 2;
            using (var path = Art.RoundRect(new RectangleF(1, 1, w, h), h / 2 - 0.01f))
            {
                using (var b = new SolidBrush(!Enabled ? Theme.Line : on ? Theme.Blue : Theme.Off)) g.FillPath(b, path);
                if (Focused && ShowFocusCues) using (var p = new Pen(Theme.Ink, 1.5f)) g.DrawPath(p, path);
            }
            using (var b = new SolidBrush(Enabled ? Color.White : Theme.Dim)) g.FillEllipse(b, on ? 1 + w - gap - d : 1 + gap, 1 + gap, d, d);
        }
    }

    enum Look { Normal, Primary, Nav, Tab, Plain, Hint }

    /// <summary>둥근 버튼. Nav: 왼쪽 메뉴, Tab: 둘 중 하나 고르기, Plain: 테두리 없음(×), Hint: 동그란 ?</summary>
    sealed class Btn : Button
    {
        readonly Look look;
        bool hover, selected;

        public Btn(string text, Font font, Look look = Look.Normal)
        {
            this.look = look;
            Text = text;
            Cursor = Cursors.Hand;
            Margin = Padding.Empty;
            FlatStyle = FlatStyle.Flat;
            FlatAppearance.BorderSize = 0;
            Fit(font);
        }

        public void Fit(Font font)
        {
            Font = font;
            Size = new Size(TextRenderer.MeasureText(Text, font).Width + font.Height, (int)(font.Height * 1.8f));
        }

        public bool Selected { get { return selected; } set { if (selected != value) { selected = value; Invalidate(); } } }

        protected override void OnMouseEnter(EventArgs e) { hover = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { hover = false; Invalidate(); base.OnMouseLeave(e); }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.Clear(BackColor);
            Color fill = BackColor, border = BackColor, ink = Theme.Ink;
            switch (look)
            {
                case Look.Normal: fill = hover ? Theme.Key : Theme.Bg; border = Theme.Off; break;
                case Look.Primary: fill = border = Theme.Blue; ink = Theme.OnBlue; break;
                case Look.Nav: if (selected) { fill = border = Theme.Soft; ink = Theme.Blue; } else if (hover) fill = border = Theme.Line; break;
                case Look.Tab: if (selected) { fill = Theme.Bg; border = Theme.Off; } else ink = hover ? Theme.Ink : Theme.Sub; break;
                case Look.Plain: ink = hover ? Theme.Ink : Theme.Sub; break;
                case Look.Hint: border = Theme.Off; ink = Theme.Sub; break;
            }
            if (!Enabled) ink = Theme.Dim;
            if (Focused && ShowFocusCues) border = look == Look.Primary ? Theme.Ink : Theme.Blue;
            if (fill != BackColor || border != BackColor) Theme.Box(g, ClientRectangle, look == Look.Hint ? (Height - 1.5f) / 2 - 0.01f : Font.Height * 0.38f, fill, border);
            var flags = TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix;
            Rectangle r = ClientRectangle;
            if (look == Look.Nav) r.X += (int)(Font.Height * 0.7f); else flags |= TextFormatFlags.HorizontalCenter;
            if (look == Look.Hint) flags |= TextFormatFlags.NoPadding;
            if (look == Look.Nav && selected) using (var bold = new Font(Font, FontStyle.Bold)) TextRenderer.DrawText(g, Text, bold, r, ink, flags);
            else TextRenderer.DrawText(g, Text, Font, r, ink, flags);
        }
    }

    /// <summary>누르면 목록이 펼쳐지는 고르기 상자</summary>
    sealed class Picker : Control
    {
        readonly string[] items;
        int index;
        public event EventHandler SelectedIndexChanged;

        public Picker(string[] items)
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint | ControlStyles.Selectable, true);
            this.items = items;
            Cursor = Cursors.Hand;
            TabStop = true;
            AccessibleRole = AccessibleRole.ComboBox;
            Text = items[0];
        }

        public void Fit(Font font)
        {
            Font = font;
            int w = 0;
            foreach (string s in items) w = Math.Max(w, TextRenderer.MeasureText(s, font).Width);
            Size = new Size(w + font.Height * 2, (int)(font.Height * 1.8f));
        }

        public int SelectedIndex
        {
            get { return index; }
            set
            {
                if (index == value) return;
                index = value; Text = items[value]; Invalidate();
                if (SelectedIndexChanged != null) SelectedIndexChanged(this, EventArgs.Empty);
            }
        }

        void Open()
        {
            var m = new ContextMenuStrip { Font = Font, ShowImageMargin = false, ShowCheckMargin = true, Renderer = new ToolStripProfessionalRenderer(new MenuColors()) { RoundedEdges = false }, BackColor = Theme.Bg, ForeColor = Theme.Ink };
            for (int i = 0; i < items.Length; i++)
            {
                int n = i;
                m.Items.Add(new ToolStripMenuItem(items[i], null, delegate { SelectedIndex = n; }) { Checked = i == index, ForeColor = Theme.Ink, Padding = new Padding(0, Font.Height / 5, 0, Font.Height / 5) });
            }
            m.Closed += delegate { BeginInvoke((MethodInvoker)m.Dispose); };
            m.Show(this, new Point(0, Height));
            m.Items[index].Select();
        }

        protected override void OnMouseDown(MouseEventArgs e) { Focus(); if (e.Button == MouseButtons.Left) Open(); base.OnMouseDown(e); }
        protected override bool IsInputKey(Keys k) { return k == Keys.Up || k == Keys.Down || base.IsInputKey(k); }
        protected override void OnKeyDown(KeyEventArgs e)
        {
            if (e.KeyCode == Keys.Up && index > 0) SelectedIndex--;
            else if (e.KeyCode == Keys.Down && !e.Alt && index < items.Length - 1) SelectedIndex++;
            else if (e.KeyCode == Keys.Space || e.KeyCode == Keys.Enter || e.KeyCode == Keys.F4) Open();
            base.OnKeyDown(e);
        }
        protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
        protected override void OnLostFocus(EventArgs e) { Invalidate(); base.OnLostFocus(e); }

        protected override void OnPaint(PaintEventArgs e)
        {
            int u = Font.Height;
            Theme.Box(e.Graphics, ClientRectangle, u * 0.38f, Theme.Bg, Focused && ShowFocusCues ? Theme.Blue : Theme.Off);
            TextRenderer.DrawText(e.Graphics, Text, Font, new Rectangle(u / 2, 0, Width - u, Height), Theme.Ink, TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine);
            float x = Width - u * 0.95f, y = Height / 2f - u * 0.08f, s = u * 0.2f;
            using (var p = new Pen(Theme.Sub, Math.Max(1.4f, u / 13f))) e.Graphics.DrawLines(p, new[] { new PointF(x - s, y), new PointF(x, y + s), new PointF(x + s, y) });
        }

        sealed class MenuColors : ProfessionalColorTable
        {
            public MenuColors() { UseSystemColors = false; }
            public override Color ToolStripDropDownBackground { get { return Theme.Bg; } }
            public override Color MenuBorder { get { return Theme.Off; } }
            public override Color MenuItemBorder { get { return Theme.Soft; } }
            public override Color MenuItemSelected { get { return Theme.Soft; } }
            public override Color MenuItemSelectedGradientBegin { get { return Theme.Soft; } }
            public override Color MenuItemSelectedGradientEnd { get { return Theme.Soft; } }
            public override Color ImageMarginGradientBegin { get { return Theme.Bg; } }
            public override Color ImageMarginGradientMiddle { get { return Theme.Bg; } }
            public override Color ImageMarginGradientEnd { get { return Theme.Bg; } }
            public override Color CheckBackground { get { return Dark(); } }
            public override Color CheckSelectedBackground { get { return Dark(); } }
            public override Color CheckPressedBackground { get { return Dark(); } }
            public override Color ButtonSelectedBorder { get { return Theme.Blue; } }
            static Color Dark() { return Theme.Dark ? Theme.Blue : Theme.Soft; }   // 체크 표시가 검은색이라 어두운 화면에서는 바탕을 밝게
        }
    }

    /// <summary>둥근 테두리 안의 글자 칸</summary>
    class Field : Panel
    {
        public readonly TextBox Box = new TextBox { BorderStyle = BorderStyle.None };
        readonly int lines;
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h, int m, IntPtr w, string l);

        public Field(int lines = 1, string hint = null)
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            Margin = Padding.Empty;
            BackColor = Theme.Bg;
            Box.BackColor = Theme.Bg; Box.ForeColor = Theme.Ink;
            this.lines = lines;
            Box.Multiline = Box.AcceptsReturn = lines > 1;
            Controls.Add(Box);
            Box.GotFocus += delegate { Invalidate(); };
            Box.LostFocus += delegate { Invalidate(); };
            if (hint != null) Box.HandleCreated += delegate { SendMessage(Box.Handle, 0x1501 /*EM_SETCUEBANNER*/, (IntPtr)1, hint); };
        }

        public void Fit(Font font, int width)
        {
            Box.Font = font;
            int pad = font.Height / 2, h = lines > 1 ? font.Height * lines : Box.PreferredHeight;
            Size = new Size(width, Math.Max((int)(font.Height * 1.8f), h + pad));
            Box.Bounds = new Rectangle(pad, (Height - h) / 2, width - pad * 2, h);
        }

        protected override void OnMouseDown(MouseEventArgs e) { Box.Focus(); base.OnMouseDown(e); }
        protected override void OnPaint(PaintEventArgs e) { Theme.Box(e.Graphics, ClientRectangle, Box.Font.Height * 0.38f, Theme.Bg, Box.Focused ? Theme.Blue : Theme.Off); }
    }

    /// <summary>숫자 칸. 위·아래 화살표로도 바뀌고, 범위를 벗어난 값은 칸을 떠날 때 되돌림</summary>
    sealed class NumBox : Field
    {
        readonly int min, max;
        int value;
        public event EventHandler ValueChanged;

        public NumBox(int min, int max)
        {
            this.min = min; this.max = max; value = min;
            Box.TextAlign = HorizontalAlignment.Center;
            Box.MaxLength = 3;
            Box.TextChanged += delegate
            {
                int n;
                if (!int.TryParse(Box.Text, out n) || n < min || n > max || n == value) return;
                value = n;
                if (ValueChanged != null) ValueChanged(this, EventArgs.Empty);
            };
            Box.KeyPress += delegate (object s, KeyPressEventArgs e) { if (!char.IsDigit(e.KeyChar) && !char.IsControl(e.KeyChar)) e.Handled = true; };
            Box.KeyDown += delegate (object s, KeyEventArgs e)
            {
                int d = e.KeyCode == Keys.Up ? 1 : e.KeyCode == Keys.Down ? -1 : 0;
                if (d != 0) { Value = value + d; e.Handled = true; }
            };
            Box.Leave += delegate { Box.Text = value.ToString(); };
        }

        public void Fit(Font font) { Fit(font, (int)(font.Height * 3.6f)); }

        public int Value { get { return value; } set { Box.Text = Math.Max(min, Math.Min(max, value)).ToString(); } }
    }

    /// <summary>설정 한 줄: 제목, 한 줄 설명, (있으면) ? 설명, 오른쪽 컨트롤 또는 아래쪽 컨트롤</summary>
    sealed class RowPanel : Panel
    {
        readonly string title, desc;
        readonly Btn hint;
        readonly Control right, below;
        Font fTitle, fDesc;
        int left, u, descH;
        bool on = true;

        public RowPanel(string title, string desc, Btn hint, Control right, Control below)
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            this.title = title; this.desc = desc; this.hint = hint; this.right = right; this.below = below;
            Margin = Padding.Empty;
            if (hint != null) { hint.AccessibleName = title + " 설명"; Controls.Add(hint); }
            if (right != null) { if (right is Toggle) right.Text = title; else right.AccessibleName = title; Controls.Add(right); }
            if (below != null) { Controls.Add(below); below.SizeChanged += delegate { Height = below.Bottom + u / 3; }; }
        }

        /// <summary>오른쪽·아래쪽 컨트롤의 크기를 먼저 맞춘 뒤 부를 것</summary>
        public void Fit(Font fTitle, Font fDesc, int width, int indent)
        {
            this.fTitle = fTitle; this.fDesc = fDesc;
            left = indent;
            u = fTitle.Height;
            // 창이 좁으면 설명을 자르지 않고 줄을 바꿈
            descH = TextRenderer.MeasureText(desc, fDesc, new Size(TextW(width), 0), DescFlags).Height;
            if (below != null) below.Location = new Point(left, u / 2 + TextH + u / 3);
            Size = new Size(width, below != null ? below.Bottom + u / 3 : TextH + u);
            if (right != null) right.Location = new Point(width - right.Width, ((below != null ? TextH + u : Height) - right.Height) / 2);
            if (hint == null) return;
            hint.Size = new Size((int)(u * 0.95f), (int)(u * 0.95f));
            hint.Location = new Point(left + TextRenderer.MeasureText(title, fTitle, Size.Empty, TextFormatFlags.NoPadding).Width + u / 3, u / 2 + 1);
        }

        const TextFormatFlags DescFlags = TextFormatFlags.NoPadding | TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix;
        int DescTop { get { return u / 2 + u + u / 8; } }
        int TextH { get { return DescTop - u / 2 + descH; } }
        int TextW(int width) { return width - left - (right == null ? 0 : right.Width + u / 2); }

        /// <summary>끄면 글자가 흐려지고 컨트롤을 못 씀 (? 설명과, 아래 칸이 있으면 오른쪽 스위치는 계속 쓸 수 있음)</summary>
        public bool On { set { if (on == value) return; on = value; (below ?? right).Enabled = value; Invalidate(); } }

        protected override void OnPaint(PaintEventArgs e)
        {
            int w = TextW(Width);
            var flags = TextFormatFlags.NoPadding | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix;
            TextRenderer.DrawText(e.Graphics, title, fTitle, new Rectangle(left, u / 2, w, fTitle.Height), on ? Theme.Ink : Theme.Dim, flags);
            TextRenderer.DrawText(e.Graphics, desc, fDesc, new Rectangle(left, DescTop, w, descH), on ? Theme.Sub : Theme.Dim, DescFlags);
            using (var p = new Pen(Theme.Line)) e.Graphics.DrawLine(p, 0, Height - 1, Width, Height - 1);
        }
    }

    sealed class Entry
    {
        public string Text, Note;   // Note 가 있으면 버튼 대신 그 글자
        public object Tag;
    }

    /// <summary>줄마다 오른쪽에 버튼이 있는 목록. 단어가 수백 개여도 빠르게 (줄마다 컨트롤을 만들지 않고 그림)</summary>
    sealed class EntryList : ListBox
    {
        readonly string button;
        readonly int maxRows;
        int buttonW;
        public event Action<Entry> Pressed;
        [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, int m, IntPtr w, IntPtr l);

        public EntryList(string button, int maxRows)
        {
            this.button = button; this.maxRows = maxRows;
            DrawMode = DrawMode.OwnerDrawFixed;
            IntegralHeight = false;
            BorderStyle = BorderStyle.None;
            BackColor = Theme.Bg; ForeColor = Theme.Ink;
            Margin = Padding.Empty;
            Theme.Bars(this);
        }

        public void Fit(Font font, int width)
        {
            Font = font;
            ItemHeight = Math.Min(255, (int)(font.Height * 2.5f));
            buttonW = TextRenderer.MeasureText(button, font).Width + font.Height;
            Size = new Size(width, Math.Min(maxRows, Items.Count) * ItemHeight);
            Invalidate();
        }

        public void Fill(List<Entry> list)
        {
            Theme.KeepScroll(Parent, delegate
            {
                int top = TopIndex;
                BeginUpdate();
                Items.Clear();
                Items.AddRange(list.ToArray());
                Height = Math.Min(maxRows, list.Count) * ItemHeight;
                if (top > 0 && top < list.Count) TopIndex = top;
                EndUpdate();
            });
            Visible = list.Count > 0;
        }

        Rectangle ButtonAt(Rectangle row)
        {
            int h = (int)(Font.Height * 1.8f);
            return new Rectangle(row.Right - buttonW - 2, row.Top + (row.Height - h) / 2, buttonW, h);
        }

        bool Hit(Point p, out int i)
        {
            i = IndexFromPoint(p);
            return i >= 0 && i < Items.Count && ((Entry)Items[i]).Note == null && ButtonAt(GetItemRectangle(i)).Contains(p);
        }

        void Press(int i) { if (i >= 0 && ((Entry)Items[i]).Note == null && Pressed != null) Pressed((Entry)Items[i]); }

        protected override void OnMouseMove(MouseEventArgs e) { int i; Cursor = Hit(e.Location, out i) ? Cursors.Hand : Cursors.Default; base.OnMouseMove(e); }
        protected override void OnMouseUp(MouseEventArgs e)
        {
            base.OnMouseUp(e);
            int i;
            if (e.Button == MouseButtons.Left && Hit(e.Location, out i) && i == SelectedIndex) Press(i);   // 누른 줄에서 뗐을 때만
        }
        protected override void OnKeyDown(KeyEventArgs e) { base.OnKeyDown(e); if (e.KeyCode == Keys.Delete || e.KeyCode == Keys.Enter) Press(SelectedIndex); }
        protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
        protected override void OnLostFocus(EventArgs e) { Invalidate(); base.OnLostFocus(e); }

        protected override void WndProc(ref Message m)
        {
            // 다 보이는 목록 위에서 휠을 굴리면 페이지가 움직이게
            if (m.Msg == 0x20A /*WM_MOUSEWHEEL*/ && Items.Count <= maxRows && Parent != null) { SendMessage(Parent.Handle, m.Msg, m.WParam, m.LParam); return; }
            base.WndProc(ref m);
        }

        protected override void OnDrawItem(DrawItemEventArgs e)
        {
            if (e.Index < 0 || e.Index >= Items.Count) return;
            var it = (Entry)Items[e.Index];
            Rectangle r = e.Bounds;
            Color back = Focused && (e.State & DrawItemState.Selected) != 0 ? Theme.Key : Theme.Bg;
            using (var b = new SolidBrush(back)) e.Graphics.FillRectangle(b, r);
            var flags = TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix;
            Rectangle at = ButtonAt(r);
            TextRenderer.DrawText(e.Graphics, it.Text, Font, new Rectangle(r.X, r.Y, at.X - r.X - 6, r.Height), Theme.Ink, flags | TextFormatFlags.NoPadding);
            if (it.Note != null) TextRenderer.DrawText(e.Graphics, it.Note, Font, at, Theme.Sub, flags | TextFormatFlags.Right);
            else
            {
                Theme.Box(e.Graphics, at, Font.Height * 0.38f, Theme.Bg, Theme.Off);
                TextRenderer.DrawText(e.Graphics, button, Font, at, Theme.Ink, flags | TextFormatFlags.HorizontalCenter);
            }
            e.Graphics.SmoothingMode = SmoothingMode.None;
            using (var p = new Pen(Theme.Line)) e.Graphics.DrawLine(p, r.X, r.Bottom - 1, r.Right, r.Bottom - 1);
        }
    }
}
