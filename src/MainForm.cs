// 설정 창 UI
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace HanEngAuto
{
    sealed class MainForm : Form
    {
        static readonly string[] PageNames = { "홈", "변환", "단축키", "단어", "화면 표시", "키보드·마우스", "게임", "일반" };
        const int Home = 0, Words = 3, Game = 6;

        readonly TrayApp app;
        float k;                   // 화면 배율 (DPI / 96)
        int rowW;                  // 한 줄의 너비
        readonly bool dark;        // 이 창을 만들 때의 색
        public int CurrentPage;

        // 글꼴은 창이 뜬 모니터의 배율에 맞춰 픽셀 단위로 만듦 (모니터마다 배율이 달라도 글자가 칸에 맞음)
        Font fBase, fBold, fSmall, fTitle, fState, fInput;
        List<Action> sizes;   // 지금 만들고 있는 페이지의 Page.Sizes
        void Sized(Action a) { sizes.Add(a); a(); }
        Action fitNav;
        readonly ToolTip tip = new ToolTip { InitialDelay = 150, ReshowDelay = 50, AutoPopDelay = 30000 };
        readonly List<Page> pages = new List<Page>();
        readonly List<Btn> navs = new List<Btn>();

        Toggle tMaster, tConvert, tCaps, tKeep, tStartup, tAdmin, tCloseTray, tLearn, tHideIdle, tHideTyping, tAc, tFs, tCapsTimer, tCapsHangul, tWinGames;
        Picker cbLevel, cbImeGuard, cbCaretMark, cbTheme, cbPreview, cbNotify;
        NumBox numLearn, numIdle, numCaps;
        readonly Dictionary<int, Toggle> tKeys = new Dictionary<int, Toggle>();   // 단축키 켜고 끄기 (번호는 Settings.UndoKey 등)
        KeyList klUndo, klConvert, klSel, klTrigger, klCancel, klPunct;
        Panel stateCard, guardCard;
        string guardTitle = "", guardText = "", guardDiag = "";
        EntryList lstRecent, lstWords, lstGames;
        Label lblRecent, lblWords, lblWordsEmpty, lblGamesEmpty;
        Btn btnRecent, tabIgnore, tabForce;
        TextBox txtWord, txtGame;
        bool recentOpen, forceTab;
        int shownRecent = -1, shownRecentIgnore = -1, shownWords = -1;
        AppState shownState = (AppState)(-1);
        string shownStatus = "";
        bool loading;

        int S(float v) { return (int)Math.Round(v * k); }

        Font PxFont(float pt, FontStyle style = FontStyle.Regular)
        {
            return new Font("Malgun Gothic", pt * 96f / 72f * k, style, GraphicsUnit.Pixel);
        }

        /// <summary>
        /// 반드시 Dpi.PerMonitor() 안에서 만들 것 → 창이 "모니터별 배율" 창이 되어 어느 모니터에서도 선명하게 보임.
        /// </summary>
        /// <param name="page">처음 보여줄 메뉴</param>
        /// <param name="center">이 점이 있는 모니터 가운데에 띄움 (null 이면 마우스가 있는 모니터)</param>
        /// <param name="topLeft">있으면 가운데 대신 창 왼쪽 위를 여기에 (모니터를 옮겨 다시 만들 때)</param>
        public MainForm(TrayApp app, int page = 0, Point? center = null, Point? topLeft = null)
        {
            this.app = app;
            Point at = center ?? Cursor.Position;
            Rectangle wa = Screen.FromPoint(at).WorkingArea;
            k = Dpi.ScaleAt(at);
            Theme.Use(app.S.ThemeMode);
            dark = Theme.Dark;
            AutoScaleMode = AutoScaleMode.None;   // 모든 크기를 S() 로 직접 확대
            MakeFonts();
            Text = AppInfo.Title;
            BackColor = Theme.Bg;
            ForeColor = Theme.Ink;
            StartPosition = FormStartPosition.Manual;
            // 화면이 작으면(저해상도 노트북 등) 화면 안에 맞춤. 넘치는 내용은 페이지마다 스크롤
            Size frame = SizeFromClientSize(Size.Empty);
            Limit(wa);
            var want = new Size(Math.Min(S(app.S.WinW), wa.Width - frame.Width), Math.Min(S(app.S.WinH), wa.Height - frame.Height));
            ClientSize = want;
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch { }

            SetRowW();
            BuildNav();
            foreach (Func<Page> build in new Func<Page>[] { BuildHome, BuildConvert, BuildHotkeys, BuildWords, BuildDisplay, BuildMouse, BuildGame, BuildGeneral })
            {
                sizes = new List<Action>();
                Page p = build();
                p.Sizes = sizes;
                // 맨 아래 여백은 빈 칸으로. Page 의 Padding 으로 주면 FlowLayoutPanel 이 스크롤 길이에서 빼먹어서 맨 아래 줄이 잘림
                var end = new Control { Margin = Padding.Empty };
                Sized(() => end.Size = new Size(1, S(24)));
                p.Controls.Add(end);
                Sized(() => p.Bounds = new Rectangle(S(Side), 0, ClientSize.Width - S(Side), ClientSize.Height));
                pages.Add(p);
                Controls.Add(p);
            }
            Location = Dpi.Place(wa, Size, topLeft);
            Theme.Title(this);
            // 테두리 두께가 주 모니터 배율로 계산되므로, 창이 만들어진 뒤 안쪽 크기를 정확히 맞춤 (안 맞추면 기억한 크기보다 조금씩 커짐)
            IntPtr created = Handle;
            Size += want - ClientSize;

            LoadValues();
            SelectPage(Math.Max(0, Math.Min(page, pages.Count - 1)));
        }

        const int Side = 176;   // 왼쪽 메뉴의 너비

        void MakeFonts()
        {
            fBase = PxFont(10.5f); fBold = PxFont(10.5f, FontStyle.Bold); fSmall = PxFont(9.5f);
            fTitle = PxFont(16f, FontStyle.Bold); fState = PxFont(14f, FontStyle.Bold); fInput = PxFont(11.5f);
            Font = fBase;
        }
        Font[] Fonts { get { return new[] { fBase, fBold, fSmall, fTitle, fState, fInput }; } }

        /// <summary>더 줄일 수 없는 창 크기</summary>
        void Limit(Rectangle wa)
        {
            Size min = SizeFromClientSize(new Size(S(660), S(420)));
            MinimumSize = new Size(Math.Min(min.Width, wa.Width), Math.Min(min.Height, wa.Height));
        }

        // 아주 넓은 창에서는 줄이 너무 길어지지 않게 960 까지만
        void SetRowW() { rowW = Math.Min(S(960), ClientSize.Width - S(Side) - S(26) * 2); }

        /// <summary>지금 창 크기와 배율에 맞춰 안의 크기를 다시 정함</summary>
        /// <param name="all">안 보이는 페이지도 바로 (배율이 바뀌면 글꼴도 바뀌므로). 아니면 그 페이지를 열 때 (창 크기를 끄는 동안 가볍게)</param>
        void Arrange(bool all)
        {
            SetRowW();
            fitNav();
            foreach (Page p in pages) if (all || p.Visible) p.Fit(); else p.Stale = true;
        }

        protected override void OnClientSizeChanged(EventArgs e)
        {
            base.OnClientSizeChanged(e);
            // 닫히는 중에도 크기가 0 으로 바뀌는데, 그때는 글꼴이 이미 없음
            if (pages.Count == PageNames.Length && !Disposing && WindowState != FormWindowState.Minimized) Arrange(false);
        }

        protected override void WndProc(ref Message m)
        {
            switch (m.Msg)
            {
                case 0x0231: /*WM_ENTERSIZEMOVE*/ sizeBefore = ClientSize; scaleBefore = k; break;
                case 0x0232: /*WM_EXITSIZEMOVE*/
                    // 끌어서 바꾼 크기를 기억함 (모니터를 옮겨서 배율만 바뀐 것은 빼고)
                    if (WindowState == FormWindowState.Normal && k == scaleBefore && ClientSize != sizeBefore)
                    {
                        app.S.WinW = (int)Math.Round(ClientSize.Width / k);
                        app.S.WinH = (int)Math.Round(ClientSize.Height / k);
                        Save();
                    }
                    break;
                case 0x02E0: /*WM_DPICHANGED*/
                    // 배율이 다른 모니터로 옮김: 창은 그대로 두고 안의 크기만 바꿈 (전에는 창을 새로 만들어서 새로고침되는 것처럼 보였음)
                    Font[] old = Fonts;
                    float ratio = 1 / k;
                    int scroll = -pages[CurrentPage].AutoScrollPosition.Y;
                    Dpi.Change(this, m, delegate (float to) { k = to; MinimumSize = Size.Empty; MakeFonts(); }, delegate
                    {
                        Arrange(true);
                        Limit(Screen.FromControl(this).WorkingArea);
                        pages[CurrentPage].AutoScrollPosition = new Point(0, (int)(scroll * ratio * k));
                    });
                    foreach (Font f in old) f.Dispose();
                    return;
            }
            base.WndProc(ref m);
            if (m.Msg == 0x001A /*WM_SETTINGCHANGE*/ && ActiveForm == this) CheckTheme();
        }
        Size sizeBefore;
        float scaleBefore;
        bool reopening;

        // 윈도우의 밝게/어둡게가 바뀌면 그 색으로 다시 만듦. 다른 창을 쓰는 중이면 이 창으로 돌아왔을 때 (창이 앞으로 튀어나오지 않게)
        void CheckTheme()
        {
            if (reopening || WindowState == FormWindowState.Minimized || Theme.WantDark(app.S.ThemeMode) == dark) return;
            reopening = true;
            BeginInvoke((MethodInvoker)delegate { app.ReopenWindow(CurrentPage); });
        }
        protected override void OnActivated(EventArgs e) { base.OnActivated(e); CheckTheme(); }

        protected override void OnFormClosed(FormClosedEventArgs e)
        {
            base.OnFormClosed(e);
            tip.Dispose();
            foreach (Font f in Fonts) f.Dispose();
        }

        void LoadValues()
        {
            loading = true;
            Settings s = app.S;
            tConvert.Set(s.AutoConvert);
            cbNotify.SelectedIndex = s.Notify;
            tCaps.Set(s.CapsAuto);
            tCapsTimer.Set(s.CapsTimer);
            tCapsHangul.Set(s.CapsHangul);
            numCaps.Value = s.CapsSec;
            tKeep.Set(s.KeepMode);
            tStartup.Set(TrayApp.IsStartup());
            tAdmin.Set(s.RunAsAdmin);
            tCloseTray.Set(s.CloseToTray);
            foreach (var t in tKeys) t.Value.Set(s.KeyOn(t.Key));
            klUndo.Keys = s.UndoKeys;
            klConvert.Keys = s.ConvertKeys;
            klSel.Keys = s.SelKeys;
            klTrigger.Keys = s.TriggerKeys;
            klCancel.Keys = s.CancelKeys;
            klPunct.Keys = s.PunctKeys;
            cbLevel.SelectedIndex = s.Level;
            cbImeGuard.SelectedIndex = s.ImeGuard;
            cbCaretMark.SelectedIndex = Array.IndexOf(Marks.Ids, s.CaretMark);
            cbTheme.SelectedIndex = s.ThemeMode;
            cbPreview.SelectedIndex = s.Preview;
            tLearn.Set(s.LearnUndo);
            numLearn.Value = s.LearnCount;
            tHideIdle.Set(s.HideIdle);
            numIdle.Value = s.HideIdleSec;
            tHideTyping.Set(s.HideTyping);
            tAc.Set(s.AcGuard);
            tFs.Set(s.FullscreenGuard);
            tWinGames.Set(s.WinGames);
            ShowGames();
            UpdateEnabled();
            loading = false;
        }

        void Save() { if (!loading) app.S.Save(); }

        // 창을 닫으면 창만 해제되고 프로그램은 트레이에서 계속 동작 (메모리 절약)

        // ── 왼쪽 메뉴 ──
        void BuildNav()
        {
            var nav = new Panel { BackColor = Theme.Side };
            for (int i = 0; i < PageNames.Length; i++)
            {
                int idx = i;
                var b = new Btn(PageNames[i], fBase, Look.Nav);
                b.Click += delegate { SelectPage(idx); };
                nav.Controls.Add(b);
                navs.Add(b);
            }
            fitNav = () =>
            {
                nav.Size = new Size(S(Side), ClientSize.Height);
                int h = S(40), y = S(12);
                foreach (Btn b in navs)
                {
                    if (b == navs[navs.Count - 1]) y = Math.Max(y, ClientSize.Height - h - S(12));   // '일반'은 맨 아래
                    b.Font = fBase;
                    b.Bounds = new Rectangle(S(8), y, S(Side) - S(16), h);
                    y += h + S(2);
                }
            };
            fitNav();
            Controls.Add(nav);
        }

        void SelectPage(int idx)
        {
            CurrentPage = idx;
            using (Dpi.PerMonitor())   // 이 페이지의 컨트롤들이 처음 만들어질 때도 모니터별 배율로
            {
                if (pages[idx].Stale) pages[idx].Fit();
                for (int i = 0; i < pages.Count; i++) pages[i].Visible = i == idx;
            }
            for (int i = 0; i < navs.Count; i++) navs[i].Selected = i == idx;
            RefreshAll();
        }

        // ── 페이지 부품 ──
        Page NewPage(string title)
        {
            var p = new Page();
            Sized(() => p.Padding = new Padding(S(26), 0, 0, 0));
            Text1(p, title, () => fTitle, Theme.Ink, 18, 8);
            return p;
        }

        Label Text1(Control parent, string text, Func<Font> f, Color c, int top = 0, int bottom = 0)
        {
            var l = new PlainText { Text = text, ForeColor = c, AutoSize = true, Padding = Padding.Empty, UseMnemonic = false };
            Sized(() => { l.Font = f(); l.MaximumSize = new Size(rowW, 0); l.Margin = new Padding(0, S(top), 0, S(bottom)); });
            parent.Controls.Add(l);
            return l;
        }

        void Heading(Page p, string text) { Text1(p, text, () => fBold, Theme.Sub, 22, 2); }

        /// <summary>? 버튼: 마우스를 올리거나 누르면 자세한 설명</summary>
        Btn Hint(string text)
        {
            if (text == null) return null;
            var b = new Btn("?", fSmall, Look.Hint);
            Sized(() => b.Font = fSmall);
            // 길면 두세 줄로 (도구 설명은 저절로 줄을 바꾸지 않음)
            var sb = new System.Text.StringBuilder();
            int col = 0;
            foreach (string w in text.Split(' '))
            {
                if (col > 0 && col + w.Length > 40) { sb.Append('\n'); col = 0; }
                else if (col > 0) sb.Append(' ');
                sb.Append(w); col += w.Length + 1;
            }
            string wrapped = sb.ToString();
            tip.SetToolTip(b, wrapped);
            b.AccessibleDescription = text;
            b.Click += delegate { tip.Show(wrapped, b, 0, b.Height + S(4), 10000); };
            b.LostFocus += delegate { tip.Hide(b); };
            return b;
        }

        RowPanel Row(Control p, string title, string desc, string hint, Control right, bool sub = false)
        {
            var r = new RowPanel(title, desc, Hint(hint), right, null);
            Sized(() => r.Fit(fBold, fSmall, rowW, sub ? S(18) : 0));
            p.Controls.Add(r);
            return r;
        }

        Toggle NewToggle() { var t = new Toggle(); Sized(() => t.Size = new Size(S(42), S(24))); return t; }
        Toggle Switch(Page p, string title, string desc, string hint, Action<bool> set, bool sub = false)
        {
            Toggle t = NewToggle();
            Row(p, title, desc, hint, t, sub);
            t.CheckedChanged += delegate { set(t.Checked); UpdateEnabled(); Save(); };
            return t;
        }

        Picker Choice(Page p, string title, string desc, string hint, string[] items, Action<int> set)
        {
            var c = new Picker(items);
            Sized(() => c.Fit(fBase));
            Row(p, title, desc, hint, c);
            c.SelectedIndexChanged += delegate { set(c.SelectedIndex); Save(); };
            return c;
        }

        NumBox Number(Page p, string title, string desc, int min, int max, Action<int> set)
        {
            var n = new NumBox(min, max);
            Sized(() => n.Fit(fBase));
            Row(p, title, desc, null, n, true);
            n.ValueChanged += delegate { set(n.Value); Save(); };
            n.Box.AccessibleName = title;
            return n;
        }

        Btn Button1(string text, Action click)
        {
            var b = new Btn(text, fBase);
            Sized(() => b.Fit(fBase));
            b.Click += delegate { click(); };
            return b;
        }

        /// <summary>글자 칸 + 추가 버튼</summary>
        TextBox Input(Page p, string hint, Action add)
        {
            var btn = new Btn("추가", fBase, Look.Primary);
            var f = new Field(1, hint);
            btn.Click += delegate { add(); f.Box.Focus(); };
            f.Box.KeyDown += delegate (object s, KeyEventArgs e) { if (e.KeyCode == Keys.Enter) { add(); e.SuppressKeyPress = true; } };
            f.Box.AccessibleName = hint;
            var box = new Panel();
            Sized(() =>
            {
                btn.Fit(fBase);
                f.Fit(fInput, rowW - btn.Width - S(8));
                btn.Height = f.Height;
                btn.Left = f.Width + S(8);
                box.Size = new Size(rowW, f.Height);
                box.Margin = new Padding(0, S(10), 0, S(6));
            });
            box.Controls.Add(f);
            box.Controls.Add(btn);
            p.Controls.Add(box);
            return f.Box;
        }

        EntryList List(Page p, string button, int maxRows, Action<Entry> pressed)
        {
            var l = new EntryList(button, maxRows) { Visible = false };
            Sized(() => l.Fit(fBase, rowW));
            l.Pressed += pressed;
            p.Controls.Add(l);
            return l;
        }

        /// <summary>켜고 끔에 따라 딸린 줄을 흐리게</summary>
        void UpdateEnabled()
        {
            On(tCapsHangul, tCaps.Checked);
            On(tCapsTimer, tCaps.Checked);
            On(numCaps, tCaps.Checked && tCapsTimer.Checked);
            On(numIdle, tHideIdle.Checked);
            On(numLearn, tLearn.Checked);
            On(klUndo, tKeys[Settings.UndoKey].Checked);
            On(klConvert, tKeys[Settings.ConvertKey].Checked);
            On(klSel, tKeys[Settings.SelKey].Checked);
            On(klCancel, tKeys[Settings.CancelKey].Checked);
            On(klPunct, tKeys[Settings.PunctKey].Checked);
        }
        static void On(Control c, bool on) { ((RowPanel)c.Parent).On = on; }

        // ── 홈 ──
        Page BuildHome()
        {
            Page p = NewPage("홈");
            stateCard = new DoubleBufferedPanel { Margin = Padding.Empty };
            stateCard.Paint += PaintState;
            tMaster = new Toggle { BackColor = Theme.Soft, Text = "프로그램 켜기" };
            Sized(() =>
            {
                stateCard.Size = new Size(rowW, S(96));
                tMaster.Size = new Size(S(60), S(34));
                tMaster.Location = new Point(rowW - tMaster.Width - S(22), (stateCard.Height - tMaster.Height) / 2);
            });
            tMaster.CheckedChanged += delegate { app.SetEnabled(tMaster.Checked); RefreshAll(); };
            stateCard.Controls.Add(tMaster);
            p.Controls.Add(stateCard);

            Heading(p, "연습장");
            Text1(p, "영문 상태로 dkssud 를 치고 Space 를 눌러 보세요.", () => fSmall, Theme.Sub, 0, 6);
            var practice = new Field(4);
            Sized(() => practice.Fit(fInput, rowW));
            practice.Box.AccessibleName = "연습장";
            p.Controls.Add(practice);

            // 최근 변환 기록은 버튼을 눌러야 보임 (창을 열 때마다 다시 숨겨짐)
            Heading(p, "최근 변환 기록");
            btnRecent = Button1("기록 보기", delegate { recentOpen = !recentOpen; shownRecent = -1; btnRecent.Text = recentOpen ? "기록 숨기기" : "기록 보기"; RefreshAll(); });
            Sized(() =>
            {
                btnRecent.Width = TextRenderer.MeasureText("기록 숨기기", fBase).Width + fBase.Height;
                btnRecent.Margin = new Padding(0, S(4), 0, S(6));
            });
            p.Controls.Add(btnRecent);
            lblRecent = Text1(p, "", () => fSmall, Theme.Sub);
            lstRecent = List(p, "앞으로 바꾸지 않기", 50, e => { app.AddIgnore((string)e.Tag); RefreshAll(); });   // 남기려던 모습 그대로
            return p;
        }

        void PaintState(object sender, PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            Theme.Box(g, stateCard.ClientRectangle, S(12), Theme.Soft, Theme.Soft);
            Art.StateIcon(g, new RectangleF(S(22), S(20), S(56), S(56)), app.State);
            // "동작 중 · 지금 한글 모드" → 큰 글자 / 작은 글자
            string[] part = shownStatus.Split(new[] { " · " }, 2, StringSplitOptions.None);
            string more = part.Length > 1 ? part[1] : "스위치를 켜면 다시 동작합니다";
            int x = S(96), w = tMaster.Left - x - S(12);
            TextRenderer.DrawText(g, part[0], fState, new Rectangle(x, S(16), w, fState.Height), Theme.Ink, TextFormatFlags.NoPadding | TextFormatFlags.SingleLine);
            // 멈춘 이유가 길 수 있어서 두 줄까지
            TextRenderer.DrawText(g, more, fSmall, new Rectangle(x, S(18) + fState.Height, w, fSmall.Height * 2), Theme.Ink, TextFormatFlags.NoPadding | TextFormatFlags.WordBreak | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        }

        // ── 변환 ──
        Page BuildConvert()
        {
            Page p = NewPage("변환");
            tConvert = Switch(p, "자동 한/영 변환", "한/영을 잘못 두고 친 단어를 고칩니다.", "dkssud → 안녕, ㅗ디ㅣㅐ → hello", v => app.S.AutoConvert = v);
            cbLevel = Choice(p, "판단 민감도", "얼마나 확실할 때 바꿀지 정합니다.", "신중: 확실할 때만 바꿉니다. 보통: 기본입니다. 적극: 애매해도 바꿔서 잘못 바뀌는 일이 늘 수 있습니다.",
                new[] { "신중", "보통", "적극" }, v => { app.S.Level = v; app.Detector.Level = v; });
            tKeep = Switch(p, "입력칸을 옮겨도 한/영 유지", "마지막에 쓰던 한/영 상태로 맞춥니다.", null, v => app.S.KeepMode = v);
            cbImeGuard = Choice(p, "한국어 입력기 지키기", "윈도우가 영어 자판으로 바꿨을 때 할 일입니다.", "영어(미국) 자판 등으로 바뀌면 알려 주거나 한국어로 되돌립니다.",
                new[] { "끄기", "알려 주기", "자동으로 되돌리기" }, v => app.S.ImeGuard = v);
            return p;
        }

        // ── 단축키 ──
        Page BuildHotkeys()
        {
            Page p = NewPage("단축키");
            klTrigger = Keys1(p, 3, "자동 변환", "이 키를 치면 방금 친 단어를 검사합니다.", null, v => app.S.TriggerKeys = v);
            klPunct = Keys1(p, 5, "문장부호·Tab 에서도 변환", "이 키를 칠 때도 방금 친 단어를 검사합니다.", null, v => app.S.PunctKeys = v);
            klCancel = Keys1(p, 4, "이번 단어는 바꾸지 않기", "치는 중에 누르면 친 그대로 둡니다.", null, v => app.S.CancelKeys = v);
            klConvert = Keys1(p, 1, "지금 바로 바꾸기", "치던 단어를 판단 없이 반대로 바꿉니다.", "방금 띄어쓴 단어에도 됩니다.", v => app.S.ConvertKeys = v);
            klSel = Keys1(p, 2, "선택한 글 바꾸기", "드래그로 선택한 글을 바꿉니다. 한글과 영문이 섞여 있으면 잘못 친 부분만.", null, v => app.S.SelKeys = v);
            klUndo = Keys1(p, 0, "되돌리기", "바뀐 직후 누르면 원래대로 돌아갑니다.", null, v => app.S.UndoKeys = v);
            Row(p, "기본값 복원", "이 화면의 단축키와 스위치를 모두 처음 상태로 되돌립니다.", null, Button1("복원", delegate
            {
                if (MessageBox.Show(this, "직접 등록한 단축키가 모두 지워지고 처음 상태로 돌아갑니다.\n기본값으로 복원할까요?", "단축키 기본값 복원",
                        MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes) return;
                app.S.ResetKeys();
                Theme.KeepScroll(p, LoadValues);
                Save();
            }));
            return p;
        }

        KeyList Keys1(Page p, int which, string title, string desc, string hint, Action<List<HotKey>> set)
        {
            var kl = new KeyList(Theme.Bg);
            Sized(() => kl.Fit(fBase, rowW));
            kl.Validate = hk => CheckHotkey(hk, which);
            kl.Changed += delegate { set(kl.Keys); Save(); };
            Toggle t = null;
            if (which != 3)   // 자동 변환 키는 늘 켜 둠 (끄려면 변환 메뉴의 자동 변환)
            {
                tKeys[which] = t = NewToggle();
                t.CheckedChanged += delegate { app.S.SetKeyOn(which, t.Checked); UpdateEnabled(); Save(); };
            }
            var r = new RowPanel(title, desc, Hint(hint), t, kl);
            Sized(() => r.Fit(fBold, fSmall, rowW, 0));
            p.Controls.Add(r);
            return kl;
        }

        /// <returns>쓸 수 없는 키면 안내 문구, 괜찮으면 null</returns>
        /// <param name="which">0: 되돌리기, 1: 지금 바로 변환, 2: 선택한 글 변환, 3: 자동 변환 키, 4: 자동 변환 취소 키, 5: 문장부호 변환 키</param>
        string CheckHotkey(HotKey hk, int which)
        {
            bool plain = !hk.Ctrl && !hk.Alt;
            bool letterOrDigit = (hk.Vk >= 0x30 && hk.Vk <= 0x39) || (hk.Vk >= 0x41 && hk.Vk <= 0x5A);
            if (which >= 3)
            {
                if (hk.IsModifierOnly || hk.IsHangulKey) return "Shift·Ctrl·Alt 하나만, 또는 한/영 키는 이 기능의 키로 쓸 수 없습니다.";
                if (plain && hk.Vk == 0x08) return "Backspace 만으로는 쓸 수 없습니다 (글자를 지울 수 없게 됩니다). Ctrl 이나 Alt 와 함께 지정해 주세요.";
                if (plain && !hk.Shift && letterOrDigit) return "글자·숫자 키는 Ctrl 이나 Alt 와 함께 지정해 주세요.";
                if (plain && hk.Vk >= 0x41 && hk.Vk <= 0x5A) return "글자 키는 Ctrl 이나 Alt 와 함께 지정해 주세요.";
                if (which == 4 && plain && HotKey.IsTypingKey(hk.Vk)) return "입력에 쓰는 키는 Ctrl 이나 Alt 와 함께 지정해 주세요 (그 글자를 칠 수 없게 됩니다).";
                return null;
            }
            if (plain && HotKey.IsTypingKey(hk.Vk))
                return "글자·숫자·Space·Enter 처럼 입력에 쓰는 키는 Ctrl 이나 Alt 와 함께 지정해 주세요.";
            if (which != 0 && plain && hk.Vk == 0x08)
                return "Backspace 만으로는 이 기능의 키로 쓸 수 없습니다 (글자를 지울 수 없게 됩니다). Ctrl 이나 Alt 와 함께 지정해 주세요.";
            // 여러 기능에 같은 키를 지정해도 됨: 누르면 그때 할 수 있는 것 하나만 (되돌리기 → 지금 바로 변환 → 선택한 글 변환)
            return null;
        }

        // ── 단어 ──
        Page BuildWords()
        {
            Page p = NewPage("단어");
            tabIgnore = new Btn("바꾸지 않을 단어", fBase, Look.Tab) { BackColor = Theme.Key };
            tabForce = new Btn("항상 바꿀 단어", fBase, Look.Tab) { BackColor = Theme.Key };
            var tabs = new DoubleBufferedPanel();
            Sized(() =>
            {
                int pad = S(3);
                tabIgnore.Fit(fBase);
                tabForce.Fit(fBase);
                tabIgnore.Location = new Point(pad, pad);
                tabForce.Location = new Point(tabIgnore.Right, pad);
                tabs.Size = new Size(tabForce.Right + pad, tabForce.Height + pad * 2);
                tabs.Margin = new Padding(0, S(2), 0, S(10));
            });
            tabs.Paint += delegate (object s, PaintEventArgs e) { Theme.Box(e.Graphics, tabs.ClientRectangle, S(8), Theme.Key, Theme.Key); };
            tabs.Controls.Add(tabIgnore);
            tabs.Controls.Add(tabForce);
            tabIgnore.Click += delegate { SelectWords(false); };
            tabForce.Click += delegate { SelectWords(true); };
            p.Controls.Add(tabs);
            lblWords = Text1(p, "", () => fSmall, Theme.Sub);
            txtWord = Input(p, "단어 입력", AddWord);
            lblWordsEmpty = Text1(p, "아직 없습니다. 위에 단어를 적고 추가를 누르세요.", () => fSmall, Theme.Sub, 6, 6);
            lstWords = List(p, "빼기", 6, e =>
            {
                if (forceTab) app.Force.Remove((string)e.Tag); else app.Ignore.Remove((string)e.Tag);
                app.IgnoreVersion++;
                RefreshAll();
            });
            Heading(p, "자동으로 배우기");
            tLearn = Switch(p, "되돌린 단어를 자동으로 추가", "여러 번 되돌린 단어는 더 이상 바꾸지 않습니다.", "되돌린 단어는 이번 실행 동안 바꾸지 않고, 아래 횟수만큼 되돌리면 '바꾸지 않을 단어'에 저장합니다.", v => app.S.LearnUndo = v);
            numLearn = Number(p, "몇 번 되돌리면 추가할지", "1~10회", 1, 10, v => app.S.LearnCount = v);
            SelectWords(false);
            return p;
        }

        void SelectWords(bool force)
        {
            forceTab = force;
            tabIgnore.Selected = !force;
            tabForce.Selected = force;
            lblWords.Text = force ? "원래 안 바뀌던 단어를 바뀌게 합니다. 치는 모습 그대로 적으세요. (dot → 앳)" : "영어와 한글 모두 됩니다. 남길 단어를 그대로 적으세요.";
            txtWord.Clear();
            shownWords = -1;
            if (pages.Count == PageNames.Length) RefreshAll();
        }

        /// <summary>키로만 저장된 단어를 남기려던 모습으로 짐작: 한글 글자로 딱 맞게 조합되고 영어 단어가 아니면 한글 (elvrl → 딮기, rock → rock)</summary>
        string GuessKept(string key)
        {
            string h = Hangul.FromKeys(key);
            foreach (char c in h) if (c < 0xAC00 || c > 0xD7A3) return key;
            return app.Detector.IsEnglishWord(key) ? key : h;
        }

        void AddWord()
        {
            string w = txtWord.Text.Trim();
            if (forceTab) w = ForceWord.Target(w);   // 적은 것은 치는 모습, 저장은 바뀐 뒤 모습
            if (w.Length == 0 || IgnoreStore.Normalize(w).Length == 0)
            {
                MessageBox.Show(this, forceTab ? "치는 모습 그대로(영문 또는 한글) 입력해 주세요." : "영문 또는 한글로 입력해 주세요.", AppInfo.Name);
                return;
            }
            if (forceTab) app.AddForce(w); else app.AddIgnore(w);
            txtWord.Clear();
            RefreshAll();
        }

        // ── 화면 표시 ──
        Page BuildDisplay()
        {
            Page p = NewPage("화면 표시");
            cbPreview = Choice(p, "입력 중 미리보기", "Space 를 누르면 어떻게 바뀔지 미리 보여 줍니다.", "누르면 바로 바뀌고, × 를 누르면 그 단어는 안 바뀝니다.", Toast.Names, v => app.S.Preview = v);
            cbNotify = Choice(p, "변환 알림", "바뀔 때 입력 위치 근처에 잠깐 보여 줍니다.", "되돌리기 화살표를 누르면 원래 글자로 돌아갑니다.", Toast.Names, v => app.S.Notify = v);
            cbCaretMark = Choice(p, "입력 위치에 한/영 표시", "커서 바로 아래에 지금 상태를 보여 줍니다.", "기본형은 한 또는 A 글자가 보이고, 간소화는 작은 도형만 보입니다. 한글은 모두 파란색입니다.",
                Marks.Names, v => app.S.CaretMark = Marks.Ids[v]);
            return p;
        }

        // ── 키보드 · 마우스 ──
        Page BuildMouse()
        {
            Page p = NewPage("키보드·마우스");
            Heading(p, "Caps Lock");
            tCaps = Switch(p, "Caps Lock 자동으로 끄기", "켜 둔 채 잊어버려도 꺼 줍니다.", null, v => app.S.CapsAuto = v);
            tCapsHangul = Switch(p, "한글을 치면 끄기", "바로 끄고 그 글자는 한글로 입력합니다.", null, v => app.S.CapsHangul = v, true);
            tCapsTimer = Switch(p, "시간이 지나면 끄기", "대문자를 치지 않으면 끕니다.", "대문자를 칠 때마다 시간을 다시 셉니다.", v => app.S.CapsTimer = v, true);
            numCaps = Number(p, "기다릴 시간 (초)", "1~120초", 1, 120, v => app.S.CapsSec = v);
            Heading(p, "마우스 커서");
            tHideTyping = Switch(p, "글자를 칠 때 숨기기", "마우스를 움직이면 다시 나타납니다.", "커서를 직접 그리는 게임이나 그림 프로그램에서는 숨겨지지 않을 수 있습니다. 일시 정지 중에는 숨기지 않습니다.", v => app.S.HideTyping = v);
            tHideIdle = Switch(p, "마우스를 멈추면 숨기기", "정한 시간 동안 움직이지 않으면 숨깁니다.", null, v => app.S.HideIdle = v);
            numIdle = Number(p, "기다릴 시간 (초)", "1~60초", 1, 60, v => app.S.HideIdleSec = v);
            return p;
        }

        // ── 게임 ──
        Page BuildGame()
        {
            Page p = NewPage("게임");
            guardCard = new DoubleBufferedPanel();
            var test = Button1("5초 시험", delegate { app.guard.TestUntil = DateTime.Now.AddSeconds(5); });
            test.BackColor = Theme.Soft;
            Sized(() =>
            {
                guardCard.Size = new Size(rowW, S(104));
                guardCard.Margin = new Padding(0, 0, 0, S(8));
                test.Location = new Point(rowW - test.Width - S(22), (guardCard.Height - test.Height) / 2);
            });
            guardCard.Controls.Add(test);
            guardCard.Paint += delegate (object s, PaintEventArgs e)
            {
                Theme.Box(e.Graphics, guardCard.ClientRectangle, S(12), Theme.Soft, Theme.Soft);
                int x = S(22), w = test.Left - x - S(12);
                var flags = TextFormatFlags.NoPadding | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix;
                TextRenderer.DrawText(e.Graphics, guardTitle, fState, new Rectangle(x, S(14), w, fState.Height), Theme.Ink, flags);
                TextRenderer.DrawText(e.Graphics, guardText, fSmall, new Rectangle(x, S(18) + fState.Height, w, fSmall.Height), Theme.Ink, flags);
                TextRenderer.DrawText(e.Graphics, guardDiag, fSmall, new Rectangle(x, S(20) + fState.Height + fSmall.Height, w, fSmall.Height), Theme.Sub, flags);
            };
            p.Controls.Add(guardCard);

            tAc = NewToggle();
            Row(p, "안티치트가 있으면 멈추기", "권장. 키보드 감시를 완전히 끕니다.", "Vanguard, EasyAntiCheat, BattlEye, FACEIT, nProtect, BlackCipher, XIGNCODE 등이 실행 중이면 어떤 입력도 보지 않고 보내지도 않습니다.", tAc);
            tAc.CheckedChanged += delegate
            {
                if (!tAc.Checked && MessageBox.Show(this, "안티치트가 실행 중일 때도 키보드 후킹과 키 입력 주입이 동작하게 됩니다.\n게임에 따라 매크로로 오인될 수 있습니다. 정말 끌까요?",
                        "안티치트 감지 끄기", MessageBoxButtons.YesNo, MessageBoxIcon.Warning) != DialogResult.Yes)
                { tAc.Set(true); return; }
                app.S.AcGuard = tAc.Checked; Save();
            };
            tFs = Switch(p, "전체 화면 프로그램에서 멈추기", "화면 전체를 덮는 창이 앞에 있으면 멈춥니다.", null, v => app.S.FullscreenGuard = v);
            tWinGames = Switch(p, "윈도우가 아는 게임에서 멈추기", "윈도우 게임 바가 기억한 게임이면 멈춥니다.", null, v => app.S.WinGames = v);

            Heading(p, "직접 지정한 프로그램");
            Text1(p, "이 프로그램이 앞에 있으면 멈춥니다.", () => fSmall, Theme.Sub);
            txtGame = Input(p, "실행 파일 이름 (예: MapleStory.exe)", delegate { if (AddGames(new[] { txtGame.Text })) txtGame.Clear(); });
            lblGamesEmpty = Text1(p, "아직 없습니다.", () => fSmall, Theme.Sub, 6, 6);
            lstGames = List(p, "빼기", 200, e => { app.S.Games.Remove((string)e.Tag); Save(); ShowGames(); });
            var pick = Button1("실행 중인 프로그램에서 고르기", PickRunning);
            Sized(() => pick.Margin = new Padding(0, S(12), 0, S(12)));
            p.Controls.Add(pick);
            Text1(p, "이 프로그램은 다른 프로그램(게임 포함)을 열거나 메모리를 읽고 쓰지 않으며, DLL 주입이나 드라이버를 쓰지 않습니다.", () => fSmall, Theme.Sub);
            return p;
        }

        void ShowGames()
        {
            var games = new List<string>(app.S.Games);
            games.Sort();
            lstGames.Fill(games.ConvertAll(g => new Entry { Text = g + ".exe", Tag = g }));
            lblGamesEmpty.Visible = games.Count == 0;
        }

        bool AddGames(IEnumerable<string> names)
        {
            bool any = false;
            foreach (string s in names) { string n = Guard.Normalize(s.Trim().Trim('"').Substring(s.Trim().Trim('"').LastIndexOf('\\') + 1)); if (n.Length > 0) { app.S.Games.Add(n); any = true; } }
            if (any) { Save(); ShowGames(); }
            return any;
        }

        /// <summary>지금 창이 떠 있는 프로그램 목록에서 체크한 것을 직접 지정 목록에 더함</summary>
        void PickRunning()
        {
            using (var dlg = new ProgramPicker(app.S.Games))
                if (dlg.ShowDialog(this) == DialogResult.OK) AddGames(dlg.Picked);
        }

        // ── 일반 ──
        Page BuildGeneral()
        {
            Page p = NewPage("일반");
            tStartup = NewToggle();
            Row(p, "윈도우를 켤 때 실행", "트레이에서 조용히 시작합니다.", null, tStartup);
            // 레지스트리 쓰기라 빠르지만 창·키보드 처리가 멈추지 않게 백그라운드에서
            tStartup.CheckedChanged += delegate { bool on = tStartup.Checked; System.Threading.ThreadPool.QueueUserWorkItem(delegate { try { TrayApp.SetStartup(on); } catch (Exception ex) { Paths.Write("startup: " + ex.Message); } }); };
            tCloseTray = Switch(p, "창을 닫아도 계속 실행", "끄면 창을 닫을 때 프로그램도 끝납니다.", null, v => app.S.CloseToTray = v);
            tAdmin = Switch(p, "관리자 권한으로 실행", "관리자 권한 창에서도 동작합니다.", "실행할 때마다 윈도우 확인 창이 뜹니다.", v => app.S.RunAsAdmin = v);
            tAdmin.CheckedChanged += delegate
            {
                if (tAdmin.Checked && !Elevation.IsAdmin)
                {
                    if (MessageBox.Show(this, "지금 관리자 권한으로 다시 시작할까요?\n(Windows 확인 창이 뜹니다. '아니요'를 누르면 다음 실행부터 적용됩니다.)", AppInfo.Name, MessageBoxButtons.YesNo, MessageBoxIcon.Question) == DialogResult.Yes
                        && !app.RestartElevated())
                        MessageBox.Show(this, "Windows 확인 창에서 취소되어 지금은 일반 권한으로 계속 실행합니다.", AppInfo.Name);
                }
                else if (!tAdmin.Checked && Elevation.IsAdmin)
                    MessageBox.Show(this, "다음에 실행할 때부터 일반 권한으로 실행됩니다.", AppInfo.Name);
            };
            cbTheme = Choice(p, "화면 색", "설정 창을 밝게 또는 어둡게 보여 줍니다.", null, new[] { "윈도우 설정 따름", "밝게", "어둡게" }, v => app.S.ThemeMode = v);
            cbTheme.SelectedIndexChanged += delegate { if (!loading) CheckTheme(); };

            Btn export = Button1("저장", delegate { app.ExportSettings(this); }), import = Button1("가져오기", delegate { app.ImportSettings(this); });
            var two = new Panel();
            Sized(() => { import.Left = export.Width + S(8); two.Size = new Size(import.Right, export.Height); });
            two.Controls.Add(export);
            two.Controls.Add(import);
            Row(p, "백업과 복원", "설정, 단어, 단축키를 파일 하나로 저장합니다.", null, two);
            Row(p, "문제 진단", "안 될 때 상태를 파일로 저장합니다.", "안 되는 창에서 한두 단어를 친 뒤 누르세요. 친 글자는 들어가지 않습니다.", Button1("저장", delegate { app.SaveDiagnosis(this); }));
            Btn update = null;
            update = Button1("업데이트 확인", delegate { Updater.Check(this, update); });
            Row(p, "프로그램 버전", "지금 v" + AppInfo.Version, "깃허브에 새 버전이 있으면 받아서 바꾸고 다시 켭니다.", update);
            Row(p, "사용 설명서", "모든 기능을 자세히 설명합니다.", null, Button1("열기", delegate { app.ShowHelp(this); }));
            return p;
        }

        // ── 상태 갱신 (트레이 타이머에서 호출 → 타이머는 시스템 배율로 돌므로 모니터별 배율로 바꿔서) ──
        public void RefreshAll() { using (Dpi.PerMonitor()) Refresh1(); }

        void Refresh1()
        {
            AppState st = app.State;
            string status = app.StatusText;
            if (st != shownState || status != shownStatus)
            {
                shownState = st;
                shownStatus = status;
                tMaster.Set(app.S.Enabled);
                stateCard.Invalidate();
            }

            string title = app.GuardReason != null ? "멈춤" : !app.S.Enabled ? "일시 정지 중" : "감지된 게임 없음";
            string text = app.GuardReason ?? (!app.S.Enabled ? "홈의 스위치를 켜면 다시 동작합니다" : "게임이나 안티치트가 실행되면 자동으로 멈춥니다");
            // 실제 상태를 그대로 보여줌 (후킹 핸들이 있는지 직접 확인)
            string diag = "키보드·마우스 감시 " + (app.Engine.Active ? "켜짐" : "꺼짐 (입력을 전혀 보지 않음)") +
                          " · 커서 숨기기 " + (app.CursorFeatureRunning ? "동작 중" : app.S.HideIdle || app.S.HideTyping ? "멈춤" : "꺼짐");
            if (title != guardTitle || text != guardText || diag != guardDiag) { guardTitle = title; guardText = text; guardDiag = diag; guardCard.Invalidate(); }

            if (CurrentPage == Home && (shownRecent != app.RecentVersion || shownRecentIgnore != app.IgnoreVersion))
            {
                shownRecent = app.RecentVersion;
                shownRecentIgnore = app.IgnoreVersion;
                var ignored = new HashSet<string>(app.Ignore.List());
                var list = new List<Entry>();
                if (recentOpen)
                    foreach (ConvRecord r in app.Recent)
                        list.Add(new Entry { Text = r.Before + " → " + r.After + (r.Undone ? "  (되돌림)" : ""), Tag = r.D.Original, Note = ignored.Contains(IgnoreStore.Normalize(r.D.Original)) ? "이제 바꾸지 않습니다" : null });
                lblRecent.Text = !recentOpen ? "숨겨져 있습니다. 창을 다시 열면 항상 숨긴 상태로 시작합니다." : "아직 바꾼 단어가 없습니다.";
                lblRecent.Visible = list.Count == 0;
                lstRecent.Fill(list);
            }
            if (CurrentPage == Words && shownWords != app.IgnoreVersion)
            {
                shownWords = app.IgnoreVersion;
                var list = new List<Entry>();
                if (forceTab)
                    foreach (string w in app.Force.List())
                    {
                        string keys = ForceStore.Keys(w);
                        list.Add(new Entry { Text = (ForceStore.IsHangulTarget(w) ? keys : Hangul.FromKeys(keys)) + " → " + w, Tag = w });   // 치는 모습 → 바뀐 뒤 모습
                    }
                else
                    foreach (string key in app.Ignore.List())
                    {
                        string kept = app.Ignore.Written(key);
                        list.Add(new Entry { Text = kept == key ? GuessKept(key) : kept, Tag = key });   // 예전처럼 키로만 저장된 단어는 짐작
                    }
                lblWordsEmpty.Visible = list.Count == 0;
                lstWords.Fill(list);
            }
        }
    }

    /// <summary>
    /// 지금 창이 떠 있는 프로그램 목록 (실행 파일 이름 — 창 제목). 체크한 것을 돌려줌.
    /// 프로그램 이름은 시스템 프로세스 목록(스냅샷)에서만 읽음 — 다른 프로그램을 열지 않음 (자동 일시 정지와 같은 원칙).
    /// </summary>
    sealed class ProgramPicker : Form
    {
        [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
        delegate bool EnumProc(IntPtr h, IntPtr l);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, System.Text.StringBuilder sb, int n);
        [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
        [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")] static extern IntPtr GetWindowLongPtr(IntPtr h, int i);
        [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int attr, out int v, int size);

        // 창은 있지만 고를 이유가 없는 것 (윈도우 자체, 이 프로그램 등)
        static readonly HashSet<string> Skip = new HashSet<string>
        {
            "explorer", "applicationframehost", "textinputhost", "shellexperiencehost", "searchhost", "startmenuexperiencehost",
            "systemsettings", "lockapp", "dwm", "taskmgr", "rundll32", "dllhost",
        };

        readonly CheckedListBox list = new CheckedListBox { Dock = DockStyle.Fill, CheckOnClick = true, IntegralHeight = false, BorderStyle = BorderStyle.FixedSingle };
        readonly List<string> names = new List<string>();
        public readonly List<string> Picked = new List<string>();

        public ProgramPicker(HashSet<string> have)
        {
            Text = "실행 중인 프로그램에서 고르기";
            // 크기는 96 DPI 기준으로 적고 맨 끝에서 화면 배율(125%·150% 등)만큼 직접 늘림 (설정 창과 같은 방식)
            AutoScaleMode = AutoScaleMode.None;
            float k = Dpi.ScaleAt(Cursor.Position);
            Font = new Font("Malgun Gothic", 13f * k, GraphicsUnit.Pixel);
            BackColor = Theme.Bg; ForeColor = Theme.Ink;
            list.BackColor = Theme.Bg; list.ForeColor = Theme.Ink;
            Theme.Bars(list);
            Theme.Title(this);
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = MinimizeBox = false;
            ShowInTaskbar = false;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(520, 400);
            Padding = new Padding(12);

            var top = new Label { Dock = DockStyle.Top, Height = 46, Text = "자동 일시 정지할 프로그램을 체크하세요.\n목록에 없으면 그 프로그램(게임)을 먼저 실행해 두고 다시 여세요." };
            // 버튼은 오른쪽부터 자동으로 줄 세움 (위치를 손으로 계산하지 않아 화면 배율이 달라도 안 어긋남)
            var bottom = new FlowLayoutPanel { Dock = DockStyle.Bottom, Height = 44, FlowDirection = FlowDirection.RightToLeft, Padding = new Padding(0, 8, 0, 0) };
            var cancel = new Btn("취소", Font) { Size = new Size(88, 30), Margin = new Padding(8, 0, 0, 0), DialogResult = DialogResult.Cancel };
            var ok = new Btn("추가", Font, Look.Primary) { Size = new Size(88, 30), DialogResult = DialogResult.OK };
            bottom.Controls.Add(cancel); bottom.Controls.Add(ok);
            AcceptButton = ok; CancelButton = cancel;
            Controls.Add(list); Controls.Add(top); Controls.Add(bottom);

            foreach (var kv in Running())
            {
                if (have.Contains(kv.Key)) continue;   // 이미 목록에 있음
                names.Add(kv.Key);
                list.Items.Add(kv.Key + ".exe   —   " + kv.Value);
            }
            if (names.Count == 0) list.Items.Add("(더할 수 있는 프로그램이 없습니다)");
            if (k != 1f) Scale(new SizeF(k, k));
            FormClosing += delegate
            {
                if (DialogResult != DialogResult.OK) return;
                foreach (int i in list.CheckedIndices) if (i < names.Count) Picked.Add(names[i]);
            };
        }

        /// <summary>실행 파일 이름 → 대표 창 제목. 보이는 맨 위 창만 (도구 창·숨겨진 앱 창 제외)</summary>
        static SortedDictionary<string, string> Running()
        {
            var pidName = new Dictionary<uint, string>();
            IntPtr snap = Native.CreateToolhelp32Snapshot(0x2 /*TH32CS_SNAPPROCESS*/, 0);
            if (snap != IntPtr.Zero && snap != (IntPtr)(-1))
            {
                try
                {
                    var pe = new Native.PROCESSENTRY32W();
                    pe.dwSize = (uint)Marshal.SizeOf(typeof(Native.PROCESSENTRY32W));
                    if (Native.Process32FirstW(snap, ref pe))
                        do { pidName[pe.th32ProcessID] = Guard.Normalize(pe.szExeFile); } while (Native.Process32NextW(snap, ref pe));
                }
                finally { Native.CloseHandle(snap); }
            }
            uint own = (uint)System.Diagnostics.Process.GetCurrentProcess().Id;
            var result = new SortedDictionary<string, string>();
            EnumWindows(delegate (IntPtr h, IntPtr l)
            {
                if (!IsWindowVisible(h) || GetWindow(h, 4 /*GW_OWNER*/) != IntPtr.Zero) return true;
                long ex = GetWindowLongPtr(h, -20 /*GWL_EXSTYLE*/).ToInt64();
                if ((ex & 0x80 /*TOOLWINDOW*/) != 0) return true;
                int cloaked;
                if (DwmGetWindowAttribute(h, 14 /*DWMWA_CLOAKED*/, out cloaked, 4) == 0 && cloaked != 0) return true;   // 다른 가상 데스크톱·숨은 앱
                var sb = new System.Text.StringBuilder(256);
                GetWindowText(h, sb, 256);
                string title = sb.ToString().Trim();
                if (title.Length == 0) return true;
                uint pid;
                Native.GetWindowThreadProcessId(h, out pid);
                string n;
                if (pid == own || !pidName.TryGetValue(pid, out n) || n.Length == 0 || Skip.Contains(n)) return true;
                if (!result.ContainsKey(n)) result[n] = title.Length > 60 ? title.Substring(0, 60) + "…" : title;
                return true;
            }, IntPtr.Zero);
            return result;
        }
    }
}
