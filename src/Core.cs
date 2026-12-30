// 한/영 자동 전환 - 핵심 로직 (UI/후킹과 무관, 테스트 가능)
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Text;
using System.Text.RegularExpressions;

namespace HanEngAuto
{
    /// <summary>입력 위치 표시의 계산 (화면과 무관해서 테스트 가능)</summary>
    public static class CaretMath
    {
        /// <summary>
        /// 캐럿 주변 픽셀(w*h, 위아래 above 만큼 여유)에서 캐럿 세로선을 찾음. x 근처(-1 ~ +2)에서 시작하고 폭 1~4, 캐럿 높이만큼만 이어진 한 가지 색.
        /// 글자 획(l, ㅣ)은 캐럿보다 짧고, 입력칸 테두리는 위아래로 더 길어서 걸러짐.
        /// </summary>
        public static bool FindLine(int[] px, int w, int h, int above, int x, out int start, out int width)
        {
            start = width = 0;
            int len = h - above * 2, y0 = above + len * 15 / 100, y1 = above + len * 85 / 100, mid = (y0 + y1) / 2, best = int.MaxValue;
            for (int s = x - 1; s <= x + 2; s++)
            {
                int c = px[mid * w + s];
                int e = s;
                while (e < w - 1 && e - s < 5 && Solid(px, w, e, y0, y1, c)) e++;
                if (e == s || e - s > 4) continue;
                int left = 0, right = 0;
                for (int y = y0; y < y1; y++)
                {
                    if (Far(px[y * w + s - 1], c)) left++;
                    if (Far(px[y * w + e], c)) right++;
                }
                if (left * 10 < (y1 - y0) * 6 || right * 10 < (y1 - y0) * 6) continue;   // 양옆과 색이 달라야 선
                if (!Far(px[s], c) || !Far(px[(h - 1) * w + s], c)) continue;                // 캐럿보다 길면 테두리
                int d = Math.Abs(s - x);
                if (d < best) { best = d; start = s; width = e - s; }
            }
            return width > 0;
        }

        static bool Solid(int[] px, int w, int x, int y0, int y1, int c)
        {
            for (int y = y0; y < y1; y++) if (Diff(px[y * w + x], c) > 40) return false;
            return true;
        }
        static bool Far(int a, int b) { return Diff(a, b) > 90; }
        static int Diff(int a, int b) { return Math.Abs((a >> 16 & 255) - (b >> 16 & 255)) + Math.Abs((a >> 8 & 255) - (b >> 8 & 255)) + Math.Abs((a & 255) - (b & 255)); }

        /// <summary>글자 영역 높이가 배율(k)을 곱하지 않은 값인지: 한 줄 높이 line(배율 100%)과 line*k 중 어느 쪽에 가까운가</summary>
        public static bool Unscaled(double height, double line, double k) { return height < line * Math.Sqrt(k); }

        /// <summary>창 안 캐럿 좌표(그 창이 아는 배율 기준) → 실제 화면 픽셀. k: Windows 가 창을 늘려(줄여) 그리는 비율</summary>
        public static Rectangle Stretch(Rectangle c, Point origin, double k)
        {
            int l = origin.X + (int)Math.Floor(c.Left * k), t = origin.Y + (int)Math.Floor(c.Top * k);
            return Rectangle.FromLTRB(l, t, Math.Max(l + 1, origin.X + (int)Math.Ceiling(c.Right * k)), Math.Max(t + 1, origin.Y + (int)Math.Ceiling(c.Bottom * k)));
        }

        /// <summary>
        /// 글자 범위의 네모에서 캐럿 x: 글자가 있으면 그 오른쪽 끝, 없으면(빈 칸·줄 맨 앞) 네모 자체가 캐럿이라 왼쪽 끝.
        /// 빈 네모의 폭은 배율에 따라 다름 (크롬 계열 주소창 실측: 125% 2px, 175% 3px) → 폭만으로 구분하면 오른쪽으로 치우침.
        /// </summary>
        public static int RangeX(double left, double right, bool empty) { return (int)(empty || right - left <= 1.5 ? left : right); }

        /// <summary>시간 기반 지수 감속: 프레임 간격이 달라도 같은 빠르기로 목표에 다가감</summary>
        public static float Ease(float from, float to, double dt, double tau) { return from + (to - from) * (float)(1 - Math.Exp(-dt / tau)); }

        /// <summary>
        /// 크롬 계열은 한글처럼 폭이 소수점인 글자 뒤에서 MSAA·UIA 캐럿 x 가 1px 씩 엇갈림. 둘 다 소수점을 버린 값이라 왼쪽으로만 틀림
        /// (측정: MSAA 488·UIA 489·실제 489 / 다른 배율 화면에서 MSAA 4653·UIA 4652·실제 4653) → 같은 자리(2px 안, 같은 줄)면 큰 쪽.
        /// </summary>
        public static Rectangle Refine(Rectangle msaa, Rectangle? uia)   // 두 값은 바꿔 넣어도 됨 (x 만 큰 쪽, 나머지는 첫 값)
        {
            if (!uia.HasValue) return msaa;
            Rectangle u = uia.Value;
            if (Math.Abs(u.X - msaa.X) > 2 || u.Bottom <= msaa.Top || u.Top >= msaa.Bottom) return msaa;
            return new Rectangle(Math.Max(u.X, msaa.X), msaa.Y, msaa.Width, msaa.Height);
        }
    }

    /// <summary>물리 키 한 번의 입력 (영문 알파벳 키 기준)</summary>
    public struct Stroke
    {
        public char Key;     // 'a'..'z'
        public bool Shift;
        public bool Caps;
        /// <summary>판단용: 쌍자음 뒤 Shift 를 덜 뗀 ㅒ/ㅖ 를 ㅐ/ㅔ 로 읽어 봄 (화면 글자는 바꾸지 않음)</summary>
        public bool ShiftSlip;

        public Stroke(char key, bool shift, bool caps)
        {
            Key = key; Shift = shift; Caps = caps; ShiftSlip = false;
        }

        /// <summary>바로 앞 글자가 Shift 로 친 쌍자음(Q W E R T)이고, 이 글자가 Shift 를 덜 뗀 ㅐ/ㅔ(O, P)인지</summary>
        public static bool IsShiftSlip(Stroke prev, char key, bool shift)
        {
            return shift && (key == 'o' || key == 'p') && prev.Shift && !prev.Caps && "qwert".IndexOf(prev.Key) >= 0;
        }

        public char EnglishChar
        {
            get { return (Shift ^ Caps) ? char.ToUpperInvariant(Key) : Key; }
        }
    }

    public struct Syllable
    {
        public string Text;
        public bool Complete;   // 초성+중성을 갖춘 완성형 글자인지
    }

    /// <summary>두벌식 자판 오토마타 (MS 한글 IME 동작에 맞춤)</summary>
    /// <summary>'항상 바꿀 단어'에 사용자가 적는 것은 '치는 모습', 저장은 예전처럼 '바뀐 뒤 모습'</summary>
    public static class ForceWord
    {
        /// <summary>치는 모습 → 바뀐 뒤 모습 (dot → 앳, 해 → go). 바꿀 수 없으면 ""</summary>
        public static string Target(string typed)
        {
            string t = (typed ?? "").Trim();
            if (t.Length == 0) return "";
            foreach (char c in t)
                if ((c >= 0xAC00 && c <= 0xD7A3) || (c >= 0x3131 && c <= 0x318E)) return Hangul.ToKeys(t).ToLowerInvariant();
            string keys = t.ToLowerInvariant();
            foreach (char c in keys) if (c < 'a' || c > 'z') return "";
            string h = Hangul.FromKeys(keys);
            return Hangul.ToKeys(h).ToLowerInvariant() == keys ? h : "";
        }
    }

    public static class Hangul
    {
        const string Keys = "qwertyuiopasdfghjklzxcvbnm";
        const string Jamo = "ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔㅁㄴㅇㄹㅎㅗㅓㅏㅣㅋㅌㅊㅍㅠㅜㅡ";
        const string ShiftKeys = "qwertop";
        const string ShiftJamo = "ㅃㅉㄸㄲㅆㅒㅖ";

        const string Cho = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
        const string Jung = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ";
        const string Jong = " ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";

        static readonly Dictionary<string, char> VowelComb = new Dictionary<string, char>
        {
            {"ㅗㅏ",'ㅘ'},{"ㅗㅐ",'ㅙ'},{"ㅗㅣ",'ㅚ'},{"ㅜㅓ",'ㅝ'},{"ㅜㅔ",'ㅞ'},{"ㅜㅣ",'ㅟ'},{"ㅡㅣ",'ㅢ'}
        };
        static readonly Dictionary<string, char> ConsComb = new Dictionary<string, char>
        {
            {"ㄱㅅ",'ㄳ'},{"ㄴㅈ",'ㄵ'},{"ㄴㅎ",'ㄶ'},{"ㄹㄱ",'ㄺ'},{"ㄹㅁ",'ㄻ'},{"ㄹㅂ",'ㄼ'},
            {"ㄹㅅ",'ㄽ'},{"ㄹㅌ",'ㄾ'},{"ㄹㅍ",'ㄿ'},{"ㄹㅎ",'ㅀ'},{"ㅂㅅ",'ㅄ'}
        };
        static readonly Dictionary<char, string> ConsSplit = new Dictionary<char, string>();

        // KS X 1001 완성형 2350자 (자주 쓰는 글자) 여부
        static readonly bool[] common = new bool[11172];

        static Hangul()
        {
            foreach (var kv in ConsComb) ConsSplit[kv.Value] = kv.Key;

            Encoding euc = Encoding.GetEncoding(51949, new EncoderReplacementFallback("?"), new DecoderReplacementFallback("?"));
            for (int i = 0; i < 11172; i++)
            {
                byte[] b = euc.GetBytes(new[] { (char)(0xAC00 + i) });
                common[i] = b.Length == 2 && b[0] >= 0xB0 && b[0] <= 0xC8;
            }
        }

        public static bool IsVowel(char c) { return Jung.IndexOf(c) >= 0; }

        public static char ToJamo(Stroke s)
        {
            if (s.Shift && !s.ShiftSlip)
            {
                int i = ShiftKeys.IndexOf(s.Key);
                if (i >= 0) return ShiftJamo[i];
            }
            return Jamo[Keys.IndexOf(s.Key)];
        }

        public static bool IsCommonSyllable(char c)
        {
            int i = c - 0xAC00;
            return i >= 0 && i < 11172 && common[i];
        }

        public static string Join(List<Syllable> list)
        {
            var sb = new StringBuilder();
            foreach (var s in list) sb.Append(s.Text);
            return sb.ToString();
        }

        static readonly Dictionary<char, string> VowelSplit = new Dictionary<char, string>
        {
            {'ㅘ',"ㅗㅏ"},{'ㅙ',"ㅗㅐ"},{'ㅚ',"ㅗㅣ"},{'ㅝ',"ㅜㅓ"},{'ㅞ',"ㅜㅔ"},{'ㅟ',"ㅜㅣ"},{'ㅢ',"ㅡㅣ"}
        };

        /// <summary>한글/영문 문자열을 두벌식 자판에서 누르는 키 문자열로 바꿈 (안녕 → dkssud)</summary>
        public static string ToKeys(string s)
        {
            var sb = new StringBuilder();
            foreach (char ch in s ?? "")
            {
                int i = ch - 0xAC00;
                if (i >= 0 && i < 11172)
                {
                    AppendJamo(sb, Cho[i / 588]);
                    AppendJamo(sb, Jung[(i % 588) / 28]);
                    if (i % 28 > 0) AppendJamo(sb, Jong[i % 28]);
                }
                else if (ch < 128 && char.IsLetter(ch)) sb.Append(char.ToLowerInvariant(ch));
                else AppendJamo(sb, ch);
            }
            return sb.ToString();
        }

        static void AppendJamo(StringBuilder sb, char j) { AppendJamo(sb, j, false); }

        static void AppendJamo(StringBuilder sb, char j, bool shiftUpper)
        {
            string parts;
            if (VowelSplit.TryGetValue(j, out parts) || ConsSplit.TryGetValue(j, out parts))
            {
                foreach (char p in parts) AppendJamo(sb, p, shiftUpper);
                return;
            }
            int k = ShiftJamo.IndexOf(j);
            if (k >= 0) { sb.Append(shiftUpper ? char.ToUpperInvariant(ShiftKeys[k]) : ShiftKeys[k]); return; }
            k = Jamo.IndexOf(j);
            if (k >= 0) sb.Append(Keys[k]);
        }

        public static bool IsHangulChar(char c) { return (c >= 0xAC00 && c <= 0xD7A3) || (c >= 0x3131 && c <= 0x318E); }

        /// <summary>
        /// 선택한 글 통째로 변환. 한글이 들어 있으면 한글 → 영문 자판, 없으면 영문 → 한글.
        /// 숫자·기호·띄어쓰기·줄바꿈은 그대로 두고, 쌍자음(ㅃ)은 대문자(Q)로 / 대문자(Q)는 쌍자음(ㅃ)으로 바꿈.
        /// </summary>
        public static string ConvertText(string s, out bool toHangul)
        {
            toHangul = true;
            foreach (char c in s) if (IsHangulChar(c)) { toHangul = false; break; }
            var sb = new StringBuilder(s.Length * 2);
            if (!toHangul)
            {
                foreach (char ch in s)
                {
                    int i = ch - 0xAC00;
                    if (i >= 0 && i < 11172)
                    {
                        AppendJamo(sb, Cho[i / 588], true);
                        AppendJamo(sb, Jung[(i % 588) / 28], true);
                        if (i % 28 > 0) AppendJamo(sb, Jong[i % 28], true);
                    }
                    else if (ch >= 0x3131 && ch <= 0x318E) AppendJamo(sb, ch, true);
                    else sb.Append(ch);
                }
                return sb.ToString();
            }
            var run = new List<Stroke>();
            foreach (char ch in s)
            {
                char lower = char.ToLowerInvariant(ch);
                if (lower >= 'a' && lower <= 'z') { run.Add(new Stroke(lower, ch != lower, false)); continue; }
                if (run.Count > 0) { sb.Append(Join(Compose(run))); run.Clear(); }
                sb.Append(ch);
            }
            if (run.Count > 0) sb.Append(Join(Compose(run)));
            return sb.ToString();
        }

        /// <summary>키 문자열(소문자)을 한글로 조합해서 보여줌 (dkssud → 안녕)</summary>
        public static string FromKeys(string keys)
        {
            var l = new List<Stroke>();
            foreach (char c in keys.ToLowerInvariant()) if (c >= 'a' && c <= 'z') l.Add(new Stroke(c, false, false));
            return Join(Compose(l));
        }

        public static List<Syllable> Compose(IList<Stroke> strokes)
        {
            var c = new Composer();
            foreach (var s in strokes) c.Add(ToJamo(s));
            c.Commit();
            return c.Output;
        }

        /// <summary>
        /// 화면에 보이는 그대로 조합: segs 는 서로 이어지지 않는 조각들의 시작 위치.
        /// (한글 상태에서 Backspace 로 확정된 글자가 생기면, 그 뒤에 치는 자모는 앞 글자와 합쳐지지 않음)
        /// </summary>
        public static List<Syllable> Compose(IList<Stroke> strokes, IList<int> segs)
        {
            if (segs == null || segs.Count <= 1) return Compose(strokes);
            var all = new List<Syllable>();
            for (int i = 0; i < segs.Count; i++)
            {
                int from = segs[i], to = i + 1 < segs.Count ? segs[i + 1] : strokes.Count;
                var part = new List<Stroke>();
                for (int j = from; j < to; j++) part.Add(strokes[j]);
                all.AddRange(Compose(part));
            }
            return all;
        }

        /// <summary>마지막 글자가 시작되는 키 위치 (rksk = 가나 → 2: "나"는 s,k 로 이루어짐)</summary>
        public static int LastSyllableStart(IList<Stroke> strokes)
        {
            List<Syllable> full = Compose(strokes);
            if (full.Count <= 1) return 0;
            var prefix = new List<Stroke>();
            int best = 0;
            for (int i = 1; i < strokes.Count; i++)
            {
                prefix.Add(strokes[i - 1]);
                List<Syllable> p = Compose(prefix);
                if (p.Count != full.Count - 1) continue;
                bool same = true;
                for (int j = 0; j < p.Count; j++) if (p[j].Text != full[j].Text) { same = false; break; }
                if (same) best = i;
            }
            return best;
        }

        /// <summary>KS X 1001 에는 없지만 채팅에서 흔히 쓰는 글자 (됬 같은 흔한 맞춤법 실수 포함)</summary>
        const string ExtraCommon = "됬됫햏뷁똠쀍꺆쨔뀨쀼잌앜핰킄낰헠쿸숰욬엌잇챱깄";

        public static bool IsCommonOrChat(char c) { return IsCommonSyllable(c) || ExtraCommon.IndexOf(c) >= 0; }

        sealed class Composer
        {
            public readonly List<Syllable> Output = new List<Syllable>();
            char cho, clus, jung, jong;   // '\0' = 없음. clus: 모음 없이 겹자음(ㄳ 등)일 때 두번째 자음

            public void Commit()
            {
                if (cho != '\0' && jung != '\0')
                {
                    int code = 0xAC00 + (Cho.IndexOf(cho) * 21 + Jung.IndexOf(jung)) * 28 + (jong == '\0' ? 0 : Jong.IndexOf(jong));
                    Output.Add(new Syllable { Text = ((char)code).ToString(), Complete = true });
                }
                else if (cho != '\0' && clus != '\0')
                    Output.Add(new Syllable { Text = ConsComb[cho.ToString() + clus].ToString(), Complete = false });
                else if (cho != '\0')
                    Output.Add(new Syllable { Text = cho.ToString(), Complete = false });
                else if (jung != '\0')
                    Output.Add(new Syllable { Text = jung.ToString(), Complete = false });
                cho = clus = jung = jong = '\0';
            }

            public void Add(char j)
            {
                if (IsVowel(j)) AddVowel(j); else AddConsonant(j);
            }

            void AddConsonant(char c)
            {
                if (cho != '\0' && jung == '\0' && clus == '\0')
                {
                    char comb;
                    if (ConsComb.TryGetValue(cho.ToString() + c, out comb)) { clus = c; return; }
                    Commit(); cho = c; return;
                }
                if (cho != '\0' && jung != '\0')
                {
                    if (jong == '\0')
                    {
                        if (Jong.IndexOf(c) > 0) { jong = c; return; }
                    }
                    else if (!ConsSplit.ContainsKey(jong))
                    {
                        char comb;
                        if (ConsComb.TryGetValue(jong.ToString() + c, out comb)) { jong = comb; return; }
                    }
                }
                Commit(); cho = c;
            }

            void AddVowel(char v)
            {
                char comb;
                if (cho == '\0' && jung == '\0') { jung = v; return; }
                if (cho != '\0' && clus != '\0')
                {
                    char second = clus; clus = '\0';
                    Commit(); cho = second; jung = v; return;
                }
                if (cho != '\0' && jung == '\0') { jung = v; return; }
                if (jong != '\0')
                {
                    string split;
                    char next;
                    if (ConsSplit.TryGetValue(jong, out split)) { jong = split[0]; next = split[1]; }
                    else { next = jong; jong = '\0'; }
                    Commit(); cho = next; jung = v; return;
                }
                // 모음만 있거나 초성+중성 상태
                if (VowelComb.TryGetValue(jung.ToString() + v, out comb)) { jung = comb; return; }
                Commit(); jung = v;
            }
        }
    }

    /// <summary>"창/입력칸을 옮겨도 한/영 유지" 판단 (테스트용으로 분리)</summary>
    public static class ModeRule
    {
        /// <summary>창을 옮긴 뒤 이 시간 동안은, 한/영 키를 누르지 않았는데 바뀐 한/영을 창이 스스로 되돌린 것으로 봄</summary>
        public const int SettleMs = 1500;

        /// <param name="moved">방금 다른 창·입력칸으로 옮겼음</param>
        /// <param name="settling">옮긴 지 SettleMs 가 안 지났음 (Windows 가 그 창의 한/영을 조금 늦게 되돌리는 경우가 있음)</param>
        /// <param name="userToggled">사용자가 한/영 키를 눌렀거나 이 프로그램이 변환하면서 바꿨음</param>
        public static bool ShouldRestore(bool keep, bool moved, bool settling, bool userToggled, int lastMode, int mode)
        {
            return keep && (moved || settling) && !userToggled && lastMode >= 0 && mode >= 0 && mode != lastMode;
        }

        /// <summary>
        /// 지금 상태를 '마지막으로 쓰던 한/영'으로 기억할지: 글자를 쳤거나 한/영을 바꾼 곳에서만 (처음 한 번은 그냥).
        /// 버튼·목록처럼 한/영 입력이 꺼진 곳은 늘 '영'으로 읽혀서, 거기 머물기만 해도 '영'을 기억하면 안 됨.
        /// </summary>
        public static bool ShouldLearn(int mode, bool typed, bool userToggled, int lastMode)
        {
            return mode >= 0 && (typed || userToggled || lastMode < 0);
        }

        /// <summary>text 끝이 영문·한글 표기 중 무엇인지 보고 그만큼 잘라 냄 (앞 단어들을 뒤에서부터 확인할 때). 0: 영문, 1: 한글, -1: 모름</summary>
        public static int TakeEnd(ref string text, string english, string hangul)
        {
            int m = string.IsNullOrEmpty(text) ? -1 : text.EndsWith(english, StringComparison.Ordinal) ? 0 : text.EndsWith(hangul, StringComparison.Ordinal) ? 1 : -1;
            if (m >= 0) text = text.Substring(0, text.Length - (m == 0 ? english : hangul).Length);
            return m;
        }

        /// <summary>커서 앞에 실제로 찍힌 글자로 본 한/영. 0: 영문, 1: 한글, -1: 알 수 없음</summary>
        public static int FromScreen(string beforeCaret, string english, string hangul)
        {
            if (string.IsNullOrEmpty(beforeCaret)) return -1;
            if (beforeCaret.EndsWith(english, StringComparison.Ordinal)) return 0;
            if (beforeCaret.EndsWith(hangul, StringComparison.Ordinal)) return 1;
            // 조합 중인 마지막 글자는 아직 문서에 없는 앱이 많음 (실측: hello 를 한글로 치면 ㅗ디ㅣ 까지만 읽힘)
            return hangul.Length > 1 && beforeCaret.EndsWith(hangul.Substring(0, hangul.Length - 1), StringComparison.Ordinal) ? 1 : -1;
        }
    }

    public enum ConvertKind { None, ToHangul, ToEnglish }

    public sealed class Decision
    {
        public ConvertKind Kind;
        public string Converted;       // 새로 입력할 글자
        public string Original;        // 화면에 있던 글자 (되돌리기용)
        public int DisplayedLength;    // 지워야 할 글자 수
        public string KeyString;       // 예외 목록용 키 문자열 (소문자)
        public bool Forced;            // "항상 바꿀 단어" 목록 때문에 바뀜
        public bool Mixed;             // 영어 단어 + 조사 (ai가) — 앞 단어 다시 검사는 안 함
        public bool SameMode;          // 바꾼 뒤에도 한/영 상태 그대로 (한글 상태에서 친 '먀가' → 'ai가' 처럼 계속 한글)
    }

    public sealed class Detector
    {
        public readonly HashSet<string> English;
        public readonly HashSet<string> Korean;
        /// <summary>한글로 읽으면 멀쩡한 글자지만 말이 안 되는 영어 단어 (today = 생묘) → 한글 상태에서도 영어로 봄</summary>
        public readonly HashSet<string> SureEnglish;
        /// <summary>자동으로 만든 영어 보강 목록 (English 에도 들어 있음). 덜 흔한 말이라 '영어 + 조사' 로 나눌 때는 안 씀 (리마는 → flak는)</summary>
        readonly HashSet<string> MoreEnglish;
        public readonly HashSet<string> Ignore = new HashSet<string>(StringComparer.OrdinalIgnoreCase);         // 영구 예외
        public readonly HashSet<string> SessionIgnore = new HashSet<string>(StringComparer.OrdinalIgnoreCase);  // 이번 실행 동안만
        public readonly HashSet<string> ForceHangul = new HashSet<string>(StringComparer.OrdinalIgnoreCase);    // 영문 상태에서 치면 항상 한글로 (키 문자열)
        public readonly HashSet<string> ForceEnglish = new HashSet<string>(StringComparer.OrdinalIgnoreCase);   // 한글 상태에서 치면 항상 영문으로 (키 문자열)

        const double EnglishKeep = 6;   // 영문 상태에서 친 말을 영어로 보고 그대로 둘 점수

        const double CapitalKeep = 0;   // 한국어라면 누를 이유가 없는 Shift 가 있는 말(Ziri, GitHub)은 더 낮은 점수로도 영어로 봄

        const string LaughJamo = "ㅋㅎㅠㅜ";

        /// <summary>대문자로 쳤을 때만 영어로 볼 약어 (목록에 대문자로 적은 것). 소문자는 초성 채팅(CSV = ㅊㄴㅍ)이나 오타(NFL = ㅜ리)와 헷갈림</summary>
        readonly HashSet<string> CapsAcronyms = new HashSet<string>();
        /// <summary>약어 목록으로만 들어온 말: 뒤에 s·ed 를 붙여 보지 않음 (gsm + s = ㅎ는)</summary>
        readonly HashSet<string> NoSuffix = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        /// <summary>한글로 바꾸면 아무도 안 쓰는 말이 되는 영어 (목록에 - 를 붙여 적은 것): gog = 햏, digi = 야햐. 영문 상태에서 그대로 두기만 하고 영어 단어로 치지는 않음</summary>
        readonly HashSet<string> NotKorean = new HashSet<string>();
        /// <summary>한국어 문장에 섞어 쓰는 흔한 약어 (목록에 + 를 붙여 적은 것): cg = ㅊㅎ, tv = ㅅㅍ, gta = ㅎㅅㅁ. 뒤에 어떤 한국어가 붙어도 나눔 (sf영화, cg때문에)</summary>
        readonly HashSet<string> Mixers = new HashSet<string>();
        /// <summary>영어 뒤에 붙여 쓰는 한국어 낱말 (파일, 계정, 버전)</summary>
        readonly HashSet<string> Nouns;

        /// <summary>앞에 있는 창이 명령어 창(터미널)임 → cls, rm 같은 명령어는 한글(친, 그)로 안 바꿈</summary>
        public volatile bool Terminal;
        static readonly HashSet<string> TerminalWindows = new HashSet<string> { "ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "PseudoConsoleWindow", "mintty", "PuTTY", "KiTTY", "VirtualConsoleClass", "Alacritty", "org.wezfurlong.wezterm" };
        public static bool IsTerminal(string windowClass) { return TerminalWindows.Contains(windowClass); }

        public Detector(IEnumerable<string> englishWords, IEnumerable<string> koreanWords, IEnumerable<string> sureEnglish, IEnumerable<string> moreEnglish, IEnumerable<string> acronyms, IEnumerable<string> nouns)
        {
            Nouns = new HashSet<string>(nouns);
            MoreEnglish = new HashSet<string>(moreEnglish, StringComparer.OrdinalIgnoreCase);
            SureEnglish = new HashSet<string>(sureEnglish, StringComparer.OrdinalIgnoreCase);
            English = new HashSet<string>(englishWords, StringComparer.OrdinalIgnoreCase);
            Korean = new HashSet<string>(koreanWords);

            var ko = new List<string>();
            foreach (string w in Korean) ko.Add(Hangul.ToKeys(w));
            double[,] e = LetterFlow(English), k = LetterFlow(ko);
            for (int i = 0; i < 27; i++) for (int j = 0; j < 27; j++) flow[i, j] = e[i, j] - k[i, j];
            // 약어는 영어 철자 통계(flow)를 흐리지 않게 그 뒤에 넣음
            foreach (string line in acronyms)
            {
                if (line[0] == '-') { NotKorean.Add(line.Substring(1)); continue; }
                string a = line.TrimStart('+');
                if (a != line) Mixers.Add(a);
                if (char.IsUpper(a[0])) CapsAcronyms.Add(a.ToLowerInvariant()); else { if (English.Add(a)) NoSuffix.Add(a); SureEnglish.Add(a); }
            }
        }

        readonly double[,] flow = new double[27, 27];

        /// <summary>글자 다음에 어떤 글자가 오는지의 로그 확률 (26 = 단어의 처음과 끝)</summary>
        static double[,] LetterFlow(IEnumerable<string> words)
        {
            var m = new double[27, 27];
            for (int i = 0; i < 27; i++) for (int j = 0; j < 27; j++) m[i, j] = 0.5;   // 한 번도 안 나온 조합도 0 은 아니게
            foreach (string w in words)
            {
                int prev = 26;
                foreach (char ch in w)
                {
                    int c = char.ToLowerInvariant(ch) - 'a';
                    if (c < 0 || c > 25) c = 26;
                    m[prev, c]++;
                    prev = c;
                }
                m[prev, 26]++;
            }
            for (int i = 0; i < 27; i++)
            {
                double sum = 0;
                for (int j = 0; j < 27; j++) sum += m[i, j];
                for (int j = 0; j < 27; j++) m[i, j] = Math.Log(m[i, j] / sum);
            }
            return m;
        }

        /// <summary>단어 목록에 없는 말이 영어 철자에 가까운지(+) 한국어를 친 키에 가까운지(-). snich = 4, 안녕ㅇ(dkssudd) = -5</summary>
        public double EnglishScore(string lower)
        {
            double s = 0;
            int prev = 26;
            foreach (char ch in lower) { s += flow[prev, ch - 'a']; prev = ch - 'a'; }
            return s + flow[prev, 26];
        }

        /// <summary>ㅁㅊ ㅎㄷㄷ ㄹㅇ 처럼 자음만 친 초성 채팅인지</summary>
        static bool OnlyConsonants(List<Syllable> syl)
        {
            foreach (var s in syl) if (s.Complete || Hangul.IsVowel(s.Text[0])) return false;
            return true;
        }

        public static string EnglishText(IList<Stroke> keys)
        {
            var sb = new StringBuilder(keys.Count);
            foreach (var k in keys) sb.Append(k.EnglishChar);
            return sb.ToString();
        }

        static bool HasVowel(string w)
        {
            return w.IndexOfAny("aeiouy".ToCharArray()) >= 0;
        }

        /// <summary>두벌식으로 자음 키만(ㅋㅋ ㅎㅇ) 쳤거나 같은 모음만 반복(ㅠㅠ ㅜㅜ ㅡㅡ) — 한글 자모 놀이</summary>
        static bool OnlyOneJamoKind(string w)
        {
            bool vowel = false, same = true;
            for (int i = 0; i < w.Length; i++)
            {
                if ("yuiophjklbnm".IndexOf(w[i]) >= 0) vowel = true;
                if (i > 0 && w[i] != w[0]) same = false;
            }
            if (!vowel) return true;
            foreach (char c in w) if ("yuiophjklbnm".IndexOf(c) < 0) return false;
            return same;
        }

        static bool LooksEnglish(string w)
        {
            if (w.IndexOfAny("aeiou".ToCharArray()) < 0) return false;
            int cons = 0;
            for (int i = 0; i < w.Length; i++)
            {
                if ("aeiouy".IndexOf(w[i]) >= 0) cons = 0;
                else if (++cons >= 5) return false;
                if (i >= 2 && w[i] == w[i - 1] && w[i] == w[i - 2]) return false;
            }
            return true;
        }

        /// <summary>
        /// 한글 상태에서 ㄸ ㅉ ㅃ ㄲ ㅆ 를 치고 Shift 를 덜 뗀 채 ㅐ/ㅔ 를 쳐서 ㅒ/ㅖ 가 된 단어인지 (떄문, 뺴고, 썌, 쨰).
        /// 그 ㅒ/ㅖ 를 ㅐ/ㅔ 로 읽었을 때 멀쩡한 한글이면 한국어를 치다 생긴 오타 → 영어로 바꾸지 않음.
        /// (드문 글자 떄·썌 때문에 "깨진 한글 = 영어" 로 보거나, TO = to 처럼 영어 단어로 보던 문제)
        /// </summary>
        bool IsShiftSlipTypo(IList<Stroke> keys, IList<int> segs)
        {
            List<Stroke> fixedKeys = null;
            for (int i = 1; i < keys.Count; i++)
            {
                if (!Stroke.IsShiftSlip(keys[i - 1], keys[i].Key, keys[i].Shift)) continue;
                if (fixedKeys == null) fixedKeys = new List<Stroke>(keys);
                Stroke s = fixedKeys[i]; s.ShiftSlip = true; fixedKeys[i] = s;
            }
            if (fixedKeys == null) return false;
            List<Syllable> syl = segs != null ? Hangul.Compose(fixedKeys, segs) : Hangul.Compose(fixedKeys);
            if (Korean.Contains(Hangul.Join(syl))) return true;
            foreach (var s in syl)
                if (!s.Complete || !Hangul.IsCommonOrChat(s.Text[0])) return false;
            return true;
        }

        static bool AllCommon(List<Syllable> syl)
        {
            foreach (var s in syl) if (!s.Complete || !Hangul.IsCommonOrChat(s.Text[0])) return false;
            return true;
        }

        /// <summary>
        /// 아직 한국어를 치는 중으로 볼 수 있는지: 전부 멀쩡한 글자이거나, 마지막에 친 자음 하나만 빼면 멀쩡한 글자 (빈ㄷ → 빈도, 했ㅇ → 했어, 앿 → 약속).
        /// </summary>
        public static bool MaybeTypingKorean(IList<Stroke> keys, IList<int> segs)
        {
            if (AllCommon(Hangul.Compose(keys, segs))) return true;
            int n = keys.Count - 1;
            if (n < 2 || Hangul.IsVowel(Hangul.ToJamo(keys[n]))) return false;
            var head = new List<Stroke>(n);
            for (int i = 0; i < n; i++) head.Add(keys[i]);
            List<int> hs = segs == null ? null : new List<int>(segs);
            if (hs != null) hs.RemoveAll(x => x >= n);
            return AllCommon(Hangul.Compose(head, hs));
        }

        /// <summary>두 글자 넘게 전부 Shift 를 누르고 쳤는지</summary>
        public static bool AllShift(IList<Stroke> keys)
        {
            foreach (var k in keys) if (!k.Shift) return false;
            return keys.Count > 1;
        }

        /// <summary>대문자가 중간에만 있음 (goTd = 했ㅇ): 영어가 아니라 쌍자음을 친 것</summary>
        static bool OddCase(string eng)
        {
            string low = eng.ToLowerInvariant();
            return eng != low && eng != eng.ToUpperInvariant() && eng.Substring(1) != low.Substring(1);
        }

        /// <summary>판단 민감도. 0: 신중(확실할 때만), 1: 보통, 2: 적극(애매해도 바꿈)</summary>
        public int Level = 1;

        /// <summary>
        /// 영어 단어 목록에 있거나, 목록에 있는 단어의 활용형인지 (girls, played, making, cities, stopped, faster, quickly).
        /// 단어 목록에는 기본형만 있어서, 활용형을 영문 상태로 치면 한글로 잘못 바뀌던 문제(girls → 햐긴)를 막음.
        /// </summary>
        public bool IsEnglishWord(string w)
        {
            if (English.Contains(w)) return true;
            int n = w.Length;
            if (n < 4) return false;
            foreach (string suf in new[] { "s", "es", "ed", "d", "ing", "er", "ers", "est", "ly", "ness", "ment", "ful", "less", "able" })
            {
                if (!w.EndsWith(suf, StringComparison.OrdinalIgnoreCase) || n - suf.Length < 3) continue;
                string stem = w.Substring(0, n - suf.Length);
                if (NoSuffix.Contains(stem)) continue;
                if (suf == "d" && !stem.EndsWith("e", StringComparison.OrdinalIgnoreCase)) continue;   // used 는 되고 godd(행ㅇ), didd(양ㅇ) 는 안 됨
                if (English.Contains(stem)) return true;
                if (suf != "s" && suf != "d" && English.Contains(stem + "e")) return true;                   // making → make, used → use
                if (stem.EndsWith("i", StringComparison.OrdinalIgnoreCase) && English.Contains(stem.Substring(0, stem.Length - 1) + "y")) return true;   // cities, tried, happily
                if (stem.Length >= 4 && stem[stem.Length - 1] == stem[stem.Length - 2] && English.Contains(stem.Substring(0, stem.Length - 1))) return true;   // stopped, running, bigger
            }
            return false;
        }

        /// <summary>띄어쓰기 없이 붙여 쓴 영어 단어 둘 이상인지 (wutheringwaves, leagueoflegends). 약어 조각은 안 셈: decideddl라는 = decide + ddl</summary>
        bool Joined(string p)
        {
            if (p.Length < 8) return false;
            var ok = new bool[p.Length + 1];   // ok[i]: 앞의 i 글자가 영어 단어들로 딱 나뉨
            ok[0] = true;
            for (int end = 2; end <= p.Length; end++)
                for (int from = 0; from <= end - 2 && !ok[end]; from++)
                    ok[end] = ok[from] && end - from < p.Length && (end - from > 2 ? IsEnglishWord(p.Substring(from, end - from)) && !NoSuffix.Contains(p.Substring(from, end - from)) : p.Substring(from, 2) == "of");
            return ok[p.Length];
        }

        /// <summary>영문 상태로 친 말이 영어인지: 활용형으로만 영어인 말(thans, gowns)은 한국어 단어장(소문, 해준)이 먼저</summary>
        bool TypedEnglish(string lower, string han) { return English.Contains(lower) || !Korean.Contains(han) && IsEnglishWord(lower); }

        bool IsValidKorean(List<Syllable> syl)
        {
            // 완성형 글자로만 이루어져야 함. 단, "안녕ㅋㅋ"처럼 끝에 붙은 ㅋ/ㅎ/ㅠ/ㅜ는 허용
            // — 같은 자모가 반복될 때만 (ㅋㅋ ㅎㅎ ㅠㅠ). ㅜㅎ 는 영어 -ng 를 친 것이라 웃음으로 안 봄 (airing → 먀갸ㅜㅎ)
            int end = syl.Count;
            while (end > 0 && !syl[end - 1].Complete && syl[end - 1].Text.Length == 1 && LaughJamo.IndexOf(syl[end - 1].Text[0]) >= 0
                   && syl[end - 1].Text == syl[syl.Count - 1].Text)
                end--;
            if (end == 0) return false;

            var sb = new StringBuilder();
            for (int i = 0; i < end; i++) sb.Append(syl[i].Text);
            string main = sb.ToString();
            if (Korean.Contains(main) && (Level > 0 || end >= 2)) return true;   // 사전에 있는 단어 (드문 글자 포함 가능)

            // 한 글자짜리는 오인이 잦아서(dot→앳, am→므) 보통은 한국어 단어 목록에 있을 때만, 신중은 아예 안 바꿈
            if (end == 1 && Level < 2) return false;
            // 드문 글자: 채팅에서 흔한 글자(됬 등)는 인정하고, 긴 단어는 4글자에 1개까지 봐 줌 (긴 단어일수록 드문 글자가 섞이기 쉬움)
            int rare = 0;
            for (int i = 0; i < end; i++)
            {
                if (!syl[i].Complete) return false;
                if (!Hangul.IsCommonOrChat(syl[i].Text[0])) rare++;
            }
            if (Level == 2) return true;                 // 적극: 드문 글자도 인정
            if (Level == 0) return rare == 0;            // 신중: 드문 글자가 있으면 안 바꿈
            return rare <= end / 4;
        }

        /// <summary>
        /// 앞 단어 다시 검사용: 바로 뒤 단어가 한글로 바뀌었으니 이 단어도 한글일 가능성이 높음 → 기준을 낮춰서 판단
        /// (rk dkssud → 가 안녕)
        /// </summary>
        public bool LooksKoreanInContext(IList<Stroke> keys)
        {
            if (keys.Count == 0) return false;
            foreach (var k in keys) if (k.Caps) return false;
            string lower = EnglishText(keys).ToLowerInvariant();
            if (EnglishShift(keys) && IsEnglishWord(lower) || Acronym(keys, lower, Hangul.Compose(keys)) || CapitalOne(keys, Hangul.Compose(keys))) return false;   // So, For, God, SNS, Sns
            if (Ignore.Contains(lower) || SessionIgnore.Contains(lower) || ForceEnglish.Contains(lower) || NotKorean.Contains(lower) || Terminal && Commands.Contains(lower)) return false;
            List<Syllable> syl = Hangul.Compose(keys);
            // ㅋㅋ ㅠㅠ ㅜㅜ ㅎㅎㅎ + 한국어 (gg 는 게임에서 영어로 많이 써서 세 번부터)
            if (RunAtEnd(lower) == lower.Length && "zgbn".IndexOf(lower[0]) >= 0 && lower.Length >= (lower[0] == 'g' ? 3 : 2)) return true;
            if (ChatJamo.Contains(EnglishText(keys))) return true;   // ㅇㅇ 알겠어
            foreach (var s in syl)
                if (!s.Complete || !Hangul.IsCommonSyllable(s.Text[0])) return false;
            // 영어 단어이기도 하면(so=내, go=해) 한국어 단어 목록에 있을 때만 — 뒤 단어가 한글이니 한국어일 가능성이 더 높음
            if (IsEnglishWord(lower)) return Korean.Contains(Hangul.Join(syl));
            return true;
        }

        /// <summary>앞 단어 다시 검사용: 바로 뒤 단어가 영어로 바뀌었으니 이 단어도 영어일 가능성이 높음</summary>
        public bool LooksEnglishInContext(IList<Stroke> keys)
        {
            if (keys.Count == 0) return false;
            foreach (var k in keys) if (k.Caps) return false;
            string lower = EnglishText(keys).ToLowerInvariant();
            if (Ignore.Contains(lower) || SessionIgnore.Contains(lower) || ForceHangul.Contains(lower)) return false;
            if (keys.Count == 1) return (keys[0].Shift ? "zgbn".IndexOf(lower[0]) < 0 : "iukyaxcopjlvr".IndexOf(lower[0]) >= 0);   // K, I, u. ㅋ ㅎ ㅠ ㅜ ㅗ ㅡ ㅇ ㄴ 은 한국어 채팅에서 혼자 씀
            if (IsShiftSlipTypo(keys, null)) return false;
            List<Syllable> syl = Hangul.Compose(keys);
            if (IsEnglishWord(lower)) return true;    // 뒤 단어가 영어이니, 한국어 단어이기도 한 영어 단어(to=새, go=해)도 영어로
            if (Korean.Contains(Hangul.Join(syl)) || KoreanChat(keys, lower)) return false;
            if (AllCommon(syl) || OnlyConsonants(syl)) return false;
            return HasVowel(lower) ? LooksEnglish(lower) && EnglishScore(lower) > 0 : keys.Count <= 5 && !MaybeTypingKorean(keys, null);   // smth, mrng 처럼 모음을 뺀 말
        }

        /// <summary>
        /// 앞 단어 다시 검사: 바로 뒤 단어가 kind 로 바뀔 때, 띄어쓰기로 이어진 앞 단어들(prev, 오래된 것부터) 중 뒤에서 몇 개를 같이 바꿀지.
        /// 확실한 한국어 뒤에 붙은 애매한 말(공부 해 cause 의 해 = go)은 한국어로 둠.
        /// </summary>
        /// <param name="koreanBefore">prev 바로 앞이 방금 한글로 바꾼 단어임</param>
        /// <param name="flow">prev 의 단어마다, 그 단어를 치기 전의 문장 흐름 (NextFlow). 없으면 null</param>
        public int ContextCount(IList<List<Stroke>> prev, ConvertKind kind, bool koreanBefore, IList<int> flow = null)
        {
            int i = prev.Count;
            while (i > 0 && (kind == ConvertKind.ToHangul ? LooksKoreanInContext(prev[i - 1]) : LooksEnglishInContext(prev[i - 1]))) i--;
            // I want to 안녕: 영어를 두 단어 넘게 이어 친 뒤의 to 는 새 로 바꾸지 않음
            if (kind == ConvertKind.ToHangul && flow != null) while (i < prev.Count && flow[i] >= 1 && PlainEnglish(EnglishText(prev[i]).ToLowerInvariant())) i++;
            if (kind == ConvertKind.ToEnglish)
            {
                bool korean = i > 0 || koreanBefore;
                // 내 computer, 제 steam: 앞 문맥이 없어도 so, wp 보다 내, 제 를 훨씬 많이 씀
                while (i < prev.Count && AllCommon(Hangul.Compose(prev[i])) && !EnglishShift(prev[i]) && !SureEnglish.Contains(EnglishText(prev[i]))
                       && (korean || EnglishText(prev[i]) == "so" || EnglishText(prev[i]) == "wp")) { i++; korean = true; }
            }
            return prev.Count - i;
        }

        /// <summary>
        /// Shift 를 눌러도 한글이 그대로인 키(ㅁㄴㅇㄹㅎㅋㅌㅊㅍ ㅛㅕㅑㅗㅓㅏㅣㅠㅜㅡ)를 Shift 로 쳤는지 (So, GitHub, NASA) → 영어라는 단서.
        /// Shift 를 이어서 누른 구간에 쌍자음·ㅒㅖ 키(Q W E R T O P)가 있으면 그 글자를 치다 묻은 것일 수 있어서 안 침 (EKfk = 따라, dKQk = 아빠, dO = 얘).
        /// 단어 끝에만 묻은 것도 뒤의 ? ! 를 치려고 미리 누른 것일 수 있어서 안 침 (anjdI? = 뭐야?).
        /// </summary>
        static bool EnglishShift(IList<Stroke> keys)
        {
            if (keys.Count < 2) return false;
            for (int i = 0; i < keys.Count; i++)
            {
                if (!keys[i].Shift) continue;
                int from = i;
                bool changes = false;
                for (; i < keys.Count && keys[i].Shift; i++) if ("qwertop".IndexOf(keys[i].Key) >= 0) changes = true;
                if (!changes && (from == 0 || i < keys.Count && keys.Count >= 4)) return true;   // 중간 대문자는 짧은 말이면 오타일 수 있음 (aNf = 물)
            }
            return false;
        }

        /// <summary>
        /// 처음부터 끝까지 Shift 로 친 2~5글자 약자인지 (KBS, LG, SK, GDP). 쌍자음·ㅒㅖ 키가 섞이면 3글자부터, 그리고 한글로는 깨질 때만 (TO = 썌 는 아님).
        /// ㅇㅇ ㅁㅊ ㅋㅋㅠㅠ 같은 자모 놀이는 뺌.
        /// </summary>
        bool Acronym(IList<Stroke> keys, string lower, List<Syllable> syl)
        {
            // SV, EV: 첫 글쇠가 Shift 를 눌러도 한글이 그대로면(ㄴㅍ) 일부러 누른 것. 같은 글자(SS, GG)와 채팅 말(DW = ㅇㅈ, AC = ㅁㅊ)은 뺌
            bool meant = PlainKey(lower[0]) && lower.Trim(lower[0]) != "" && lower != "ac" && !ChatJamo.Contains(lower);
            if (keys.Count < 2 || keys.Count > 5 && !meant || OnlyOneJamoKind(lower) && !meant && !ShiftAcronyms.Contains(lower) && !CapsAcronyms.Contains(lower)) return false;
            bool changes = false, laugh = true, broken = false;
            foreach (var k in keys)
            {
                if (!k.Shift) return false;
                if ("qwertop".IndexOf(k.Key) >= 0) changes = true;
                if ("zgbnm".IndexOf(k.Key) < 0) laugh = false;
            }
            foreach (var s in syl) if (!s.Complete) broken = true;
            return (!laugh || CapsAcronyms.Contains(lower)) && (!changes || meant && keys.Count >= 3 || lower == "ep" || lower == "sp" || broken && (keys.Count >= 3 || meant || ShiftAcronyms.Contains(lower)) || keys.Count >= 4 && IsEnglishWord(lower) || keys.Count >= 3 && CapsAcronyms.Contains(lower));
        }

        /// <summary>한 글자짜리 한글을 첫 글쇠만 Shift 로 침 (Sns = 눈, Xl = 티): Shift 를 눌러도 한글이 같은 글쇠라 한국어면 누를 이유가 없음. 두 글자부터는(Dkssud) 잘못 누른 한국어가 더 많다고 보고 그대로 바꿈</summary>
        static bool CapitalOne(IList<Stroke> keys, List<Syllable> syl)
        {
            if (keys.Count < 2 || syl.Count != 1 || !keys[0].Shift || !PlainKey(keys[0].Key)) return false;
            for (int i = 1; i < keys.Count; i++) if (keys[i].Shift) return false;
            return true;
        }

        /// <summary>대문자 한 글자 뒤에 붙는 한 글자 낱말 (M창, B급, H씬, A형, T팀). 아무 글자나 받으면 Geo 가 G대, Neo 가 N대로 바뀜</summary>
        const string OneAfterLetter = "창급형씬팀반조존컵석관홀축선층열";

        /// <summary>Shift 를 눌러도 한글이 그대로인 글쇠</summary>
        static bool PlainKey(char lower) { return "qwertop".IndexOf(lower) < 0; }

        /// <summary>쌍자음·ㅒㅖ 키가 섞인 2글자 약자 중 영어로 볼 것 (TV = ㅆㅍ)</summary>
        static readonly HashSet<string> ShiftAcronyms = Set("tv pc pt ot ok kt it qr hr qa pr ps pd ea pg ir vr ar er tf rt cd cs sf gs dc ev ex qc td");

        /// <summary>대문자 약자 + 한글 (SNS가, TV를, ADHD증상을, A와)이면 앞은 영어, 뒤는 한글로 바꾼 결과. 한국어를 칠 때 첫 글자들만 Shift 로 치는 일은 없음</summary>
        Decision CapsThenKorean(IList<Stroke> keys, bool hangulMode, string eng, string lower, string han, int shown)
        {
            int n = 0;
            bool changes = false;
            while (n < keys.Count && keys[n].Shift) { if ("qwertop".IndexOf(keys[n].Key) >= 0) changes = true; n++; }
            if (n == 0 || keys.Count - n < 2 || IsEnglishWord(lower)) return null;
            string head = lower.Substring(0, n);
            List<Syllable> syl = Hangul.Compose(Part(keys, n, keys.Count));
            string rest = Hangul.Join(syl);
            bool meant = PlainKey(head[0]) && !AllCommon(Hangul.Compose(Part(keys, 0, n)));   // MB, SEGA. 써(TJ)·빠(QK) 처럼 Shift 를 덜 뗀 한국어는 뺌
            if (changes && !(n == 1 ? rest == "를" || rest == "의" || rest == "가" || rest == "와" || rest == "에서"
                             : n == 2 ? meant || ShiftAcronyms.Contains(head)
                             : head != "the" && (meant || IsEnglishWord(head) || CapsAcronyms.Contains(head)) && !AllCommon(Hangul.Compose(Part(keys, 0, n))))) return null;
            bool ok = Josa.Contains(rest);
            // 한 글자(A와, D를, M창, X같은)는 한글로 치면 자모 하나 + 멀쩡한 한글로 보일 때만
            if (n == 1) ok = !(syl.Count > 1 && rest.Trim(rest[0]) == "") && (ok || rest.StartsWith("팝") && syl.Count <= 2 || Pairs.Contains(head + rest) || (syl.Count == 1 ? OneAfterLetter.Contains(rest) : AllCommon(syl) && EnglishScore(lower) < (Korean.Contains(rest) ? 2 : syl.Count > 2 ? 0 : -3)))
                             && han == Hangul.Join(Hangul.Compose(Part(keys, 0, 1))) + rest && (ClearJosa.Contains(rest) || EnglishScore(lower) < (hangulMode || OneAfterLetter.Contains(rest) ? 2 : 0));
            if (n == 1 && ok && !Josa.Contains(rest) && !Pairs.Contains(head + rest))
            {
                Decision longer = MixedJosa(keys, hangulMode, eng, lower, han, shown);   // Hah라고 를 H모라고 로 나누지 않음
                if (longer != null) return longer;
            }
            if (n == 1) { }
            else if (!ok && syl.Count == 1) ok = "방석용팝".IndexOf(rest, StringComparison.Ordinal) >= 0 || AllCommon(syl) && (hangulMode || !changes && head.Trim(head[0]) != "" || ShiftAcronyms.Contains(head) || Mixers.Contains(head));   // PC방, VIP석, AB형, LED등
            else if (!ok) ok = AllCommon(syl) && !IsEnglishWord(lower.Substring(n)) && EnglishScore(lower.Substring(n)) < 0;
            if (!ok) return null;
            return new Decision
            {
                Kind = ConvertKind.ToHangul, Converted = eng.Substring(0, n) + rest, Original = hangulMode ? han : eng,
                DisplayedLength = shown, KeyString = lower, Mixed = true, SameMode = hangulMode
            };
        }

        /// <summary>한글 뒤에 붙여 친 영어 약자 (케이블TV에서, 고전RPG, 매미OO, 게임cg로)이면 그 부분만 영어로 둔 결과. 소문자는 흔한 약자(Mixers)만</summary>
        Decision KoreanThenAcronym(IList<Stroke> keys, bool hangulMode, string eng, string lower, string han, int shown)
        {
            for (int i = 2; i < keys.Count - 1; i++)
            {
                int j = i;
                while (j < keys.Count && keys[j].Shift) j++;
                bool caps = j - i >= 2 && !keys[i - 1].Shift;
                if (caps)
                {
                    string mid = lower.Substring(i, j - i);
                    bool one = mid.Trim(mid[0]) == "", listed = one ? mid[0] == 'o' || mid == "xx" : j - i == 2 ? mid == "tv" || mid == "pc" || mid == "pd" || mid == "ps" : CapsAcronyms.Contains(mid) || SureEnglish.Contains(mid);
                    if (!listed && (one || !PlainKey(mid[0]) || !Hangul.Compose(Part(keys, i, j)).TrueForAll(s => !s.Complete))) return null;   // 뭐해? 를 치다 Shift 를 일찍 누른 것(anjGO)은 뺌
                }
                else
                {
                    if (keys[i].Shift || EnglishScore(lower) > (hangulMode ? 2 : -3)) continue;
                    for (j = Math.Min(keys.Count, i + 5); j > i + 1; j--) if (Mixers.Contains(lower.Substring(i, j - i))) break;
                    // 만들다니ㅎ(lg), 도쿄ㅔㅇ(pd), 안ㄹ을(sf) 은 웃음이나 오타일 때가 더 많고, 끝의 ㅅㅍ 은 스포라는 채팅 말
                    if (j <= i + 1 || j == i + 2 && "lg pd sf".Contains(lower.Substring(i, 2)) || j == keys.Count && lower.EndsWith("tv")) continue;
                }
                List<Syllable> before = Hangul.Compose(Part(keys, 0, i)), after = Hangul.Compose(Part(keys, j, keys.Count));
                if (!AllCommon(before) || after.Count > 0 && !AllCommon(after) || !hangulMode && (before.Count < 2 || EnglishScore(lower.Substring(0, i)) > 0)) { if (caps) return null; continue; }
                return new Decision
                {
                    Kind = ConvertKind.ToHangul, Converted = Hangul.Join(before) + eng.Substring(i, j - i) + Hangul.Join(after), Original = hangulMode ? han : eng,
                    DisplayedLength = shown, KeyString = lower, Mixed = true, SameMode = hangulMode
                };
            }
            return null;
        }

        /// <summary>한글로 읽히는 드문 영어 단어 (gown = 해주, spa = 넴). 영문 상태로 친 영어 단어 바로 뒤에서만 영어로 봄</summary>
        static readonly HashSet<string> EnglishAfterEnglish = Set("gown spa cot dork claus aha ahem sus goth sown dory chai wyrm goto wha ale dirk soto aka rot");

        /// <summary>앞에 친 것까지 본 판단. prev: 띄어쓰기로 이어진 바로 앞의 안 바뀐 단어(없으면 null), afterDigit: 숫자 바로 뒤에 붙여 친 말</summary>
        public Decision DecideAfter(IList<Stroke> prev, bool afterDigit, IList<Stroke> keys, bool hangulMode, IList<int> segs = null)
        {
            string lower = EnglishText(keys).ToLowerInvariant();
            if (afterDigit && !Ignore.Contains(lower) && !SessionIgnore.Contains(lower))
            {
                if (Units.Contains(lower) || keys.Count == 1 && keys[0].Shift && "qwertop".IndexOf(lower[0]) < 0)   // 3D, 2L, 29th (29소 가 아니라), 16gb (16휴 가 아니라)
                    return (hangulMode ? Flip(keys, true, segs) : null) ?? new Decision { Kind = ConvertKind.None };
                List<Syllable> syl = hangulMode ? Hangul.Compose(keys, segs) : Hangul.Compose(keys);
                string han = Hangul.Join(syl);
                Decision unit = han.StartsWith("유로") ? null : MixedJosa(keys, hangulMode, EnglishText(keys), lower, han, hangulMode ? syl.Count : keys.Count, true);   // 16gb로
                if (unit != null) return unit;
                // 3층(cmd), 3층에, 2패(vo), 1무(an), 3부(qn), 1랭(fod), 10에(dp)
                if (!hangulMode && (lower.StartsWith("cmd") && AllCommon(syl) || AfterDigit.Contains(lower))) return Flip(keys, false);
            }
            if (!hangulMode && prev != null && (prev.Count >= 3 || EnglishText(prev) == "a") && EnglishAfterEnglish.Contains(lower) && !ForceHangul.Contains(lower)
                && IsEnglishWord(EnglishText(prev)) && !LooksKoreanInContext(prev)) return new Decision { Kind = ConvertKind.None };
            return Decide(keys, hangulMode, segs);
        }

        /// <summary>영어 단어 뒤의 영문 상태에서도 한글로 바꿀 한 글자 낱말. 나머지(래 = fo, 소 = th, 곧 = rhe)는 of·the 의 오타일 때가 더 많아서, 뒤 단어가 한글로 바뀔 때 같이 바꿈</summary>
        /// 오타를 신경 안 써도 되게 풀어 보니 제대로 친 영어가 1.0% → 2.4% 로 더 틀려서 그대로 둠
        const string TopSyllables = "그난내안수이네좀왜더다한잘할것게해넌날건전걸거돼저제못나아오때너응줄또널말마";
        const string CommonSyllables = "가어될자두몇뭐음와일큰야온예둘갈참씨곧꼭중된본번볼절순새적봐알돈니차밤올첫살후집딱문갖손세지늘존막총갔양데줘놈술눈애개주간분물서를옷입준단필년형별쓸의밥약잔군셋딸을칼샘맘달얘길짐열뭘";

        /// <summary>한국어를 치던 중에도 '영어 + 조사' 로 볼 두 글자 영어 (tv를). 나머지는 오타일 때가 더 많음 (ㅡㄱ는 그는 → mr는)</summary>
        static readonly HashSet<string> TwoLetters = Set("ai pc ui tv pt id it ip vr ar os js hr pr qa ms cd gm kb lg ok ux iq io hp py xi as");

        /// <summary>찍힌 그대로도 말이 되는 단어인지 (해 = go). 문장부호 건너 앞 단어를 같이 바꿀 때는 이런 말을 안 건드림 (밥 해. Hello)</summary>
        public bool Ambiguous(IList<Stroke> keys, bool hangulMode) { return hangulMode ? AllCommon(Hangul.Compose(keys)) : IsEnglishWord(EnglishText(keys)); }

        /// <summary>앞말과 상관없이 영어로 보는 흔한 단어. so·wp 는 내·제 를 훨씬 많이 써서 뺌</summary>
        bool PlainEnglish(string lower) { return lower != "so" && lower != "wp" && English.Contains(lower) && !MoreEnglish.Contains(lower) && !NoSuffix.Contains(lower); }

        /// <summary>안 바뀌고 끝난 단어의 언어. 1: 영어, -1: 한국어, 0: 어느 쪽인지 모름 (오타, to = 새)</summary>
        public int LanguageOf(IList<Stroke> keys, bool hangulMode)
        {
            List<Syllable> syl = Hangul.Compose(keys);
            if (hangulMode) return AllCommon(syl) ? -1 : 0;
            string lower = EnglishText(keys).ToLowerInvariant();
            return lower == "a" || lower == "i" || lower.Length > 1 && IsEnglishWord(lower) && !Korean.Contains(Hangul.Join(syl)) ? 1 : 0;
        }

        /// <summary>문장 흐름: 같은 언어로 이어 친 단어 수. 영어면 +, 한국어면 -</summary>
        public static int NextFlow(int flow, int language)
        {
            return language == 0 ? flow : language > 0 ? Math.Max(flow, 0) + 1 : Math.Min(flow, 0) - 1;
        }

        /// <summary>문장 흐름까지 본 판단: 앞에서 치던 언어로 친 오타일 수 있으면 바꾸지 않음 (I think fo → 래, 나는 ㅡㄱ는 → mr는)</summary>
        public Decision InFlow(Decision d, IList<Stroke> keys, bool hangulMode, int flow)
        {
            if (hangulMode && flow < 0 && keys.Count == 1 && d.Kind == ConvertKind.ToEnglish) return KeepHangul(d);   // 비타민 C 먹어
            if (d.Kind == ConvertKind.None || d.Forced || Level == 2) return d;
            bool keep = false;
            if (hangulMode && flow < 0)
            {
                int n = 0;
                while (d.Mixed && n < d.Converted.Length && d.Converted[n] < 128) n++;
                string head = d.Converted.Substring(0, n), low = head.ToLowerInvariant();
                keep = n == 2 && head != head.ToUpperInvariant() && !TwoLetters.Contains(low) && !Mixers.Contains(low) && (low == "mr" || !PlainEnglish(low));   // no라고, hi는 은 바꿈. CG가 처럼 대문자로 친 것은 오타가 아님
            }
            else if (!hangulMode && flow > 0)
            {
                List<Syllable> syl = Hangul.Compose(keys);
                string lower = EnglishText(keys).ToLowerInvariant();
                if (d.Mixed) keep = d.Converted[1] >= 0xAC00 && !(keys[0].Shift && Pairs.Contains(d.Converted.ToLowerInvariant())) && !ClearJosa.Contains(d.Converted.Substring(1));   // Seh(She) → S도. Vitamin C를 은 바꿈
                else if (syl.Count == 1) keep = TopSyllables.IndexOf(d.Converted, StringComparison.Ordinal) < 0 && (flow >= 2 || CommonSyllables.IndexOf(d.Converted, StringComparison.Ordinal) < 0);
                else
                {
                    int from, to;
                    bool chat = RunAtEnd(lower) == lower.Length || ChatCore(keys, lower, out from, out to);   // ㅋㅋㅋㅋ, 내가ㅋㅋㅋ
                    keep = !chat && !Korean.Contains(d.Converted) && !(KoreanShift(keys) && AllCommon(syl)) && EnglishScore(lower) > (flow >= 2 ? 0 : 3);
                }
            }
            return keep ? new Decision { Kind = ConvertKind.None } : d;
        }

        /// <summary>자음만 친 채팅 말 (ㅇㅇ ㄴㄴ ㅇㅋ ㄱㅅ ㅈㅅ ㅎㅇ ㄹㅇ ㅇㅈ ㄴㅇㅂ ㄹㅇㅋㅋ ㅈㄱㄴ ㄱㅊ ㄷㄷ). 뒤 단어가 한글로 바뀔 때만 같이 바꿈</summary>
        static readonly HashSet<string> ChatJamo = Set("dd ddd ss sss dz rt wt gd fd dw sdq fdzz wrs rc ee");

        /// <summary>영문 상태로 치면 멀쩡한 한글이 되는 명령어 (cls = 친, rm = 그). 명령어 창에서만 씀</summary>
        static readonly HashSet<string> Commands = Set("cls dir rm cp vi dism rmdir du su go sys goto sh dd visudo dnf flatpak cl gh fd cmd dns smtp vps wlan tls sns co sha");

        /// <summary>한글 상태로 쳤을 때 한국어로 둘 말: 해ㅠ 내ㅜ 개ㅡ 처럼 한 글자 뒤의 ㅠ·ㅜ·ㅡ (gob, son, rom)와 표정·초성 ㅇㅁㅇ ㅜㅁㅜ ㅁㅊㄷ (dad, nan, ace). 뒤 단어가 영어면 그때 같이 바뀜</summary>
        static readonly HashSet<string> HangulKeep = Set("roz gob sob son rob ron rom don dom ton tom won dib din dim fob fon dad ada nan gag rad af ace");

        /// <summary>영어이기도 하지만 숫자 바로 뒤에서는 한국어인 말: 패 무 부 랭 에</summary>
        static readonly HashSet<string> AfterDigit = Set("vo an qn fod dp");

        /// <summary>숫자 바로 뒤의 단위·서수 (16gb = 16휴, 60fps = 60렌). 한국어로 더 많이 쓰는 dl(10이), cl(3치), wh(10조)는 뺌</summary>
        static readonly HashSet<string> Units = Set("th st nd rd kb mb gb tb pb kib mib gib tib kbps mbps gbps km cm mm nm um kg mg ml hz khz mhz ghz fps rpm bpm dpi ppi px pt em rem kw kwh mw gw mah kv mv am pm sec min mins hr hrs ms ft lb lbs oz inch bit bits byte bytes cal kcal cc mp kpa mpa hpa psi db usd krw k m p d g x c v ti xl");

        static int RunAtEnd(string w) { int n = 1; while (n < w.Length && w[w.Length - 1 - n] == w[w.Length - 1]) n++; return n; }

        static List<Stroke> Part(IList<Stroke> keys, int from, int to)
        {
            var l = new List<Stroke>(Math.Max(0, to - from));
            for (int i = from; i < to; i++) l.Add(keys[i]);
            return l;
        }

        /// <summary>
        /// 한국어 채팅에서만 나오는 꾸밈을 떼어 낸 알맹이의 범위: 앞뒤에 붙은 ㅋㅋ ㅎㅎ ㅠㅠ ㅜㅜ (2번 이상), 끝에서 늘여 쓴 모음 (진짜ㅏㅏ).
        /// 뗄 것이 없으면 false. 알맹이가 한글로 멀쩡한지는 안 봄
        /// </summary>
        static bool ChatCore(IList<Stroke> keys, string lower, out int from, out int to)
        {
            from = 0; to = lower.Length;
            while (from < lower.Length && lower[from] == lower[0]) from++;
            if (from < 2 || "zgbn".IndexOf(lower[0]) < 0) from = 0;
            if (from == to) return false;   // ㅋㅋㅋ 뿐
            int run = RunAtEnd(lower);
            char last = lower[to - 1];
            if (run >= 2 && "zgbn".IndexOf(last) >= 0 || run >= 2 && last == 'm' && to - run > 2)
            {
                to -= run;
                if (last == 'g' && Hangul.Join(Hangul.Compose(Part(keys, from, to + 1))).EndsWith("좋")) to++;   // 좋ㅎㅎ 의 받침 ㅎ
            }
            else if (run >= 3 && "yuiophjklm".IndexOf(last) >= 0) to -= run - 1;   // 늘인 모음은 하나만 남김
            return to > from && (from > 0 || to < lower.Length);
        }

        /// <summary>한글 상태에서 친 ㅠㅠ모두, 좀ㅎㅎ, 진짜ㅏㅏㅏ 인지</summary>
        static bool KoreanChat(IList<Stroke> keys, string lower)
        {
            int from, to;
            return ChatCore(keys, lower, out from, out to) && AllCommon(Hangul.Compose(Part(keys, from, to)));
        }

        /// <summary>꾸밈을 뗀 알맹이가 한국어면 true. text: 내가ㅋㅋㅋ (받침으로 붙은 내갘ㅋㅋ 가 아니라)</summary>
        bool KoreanCore(IList<Stroke> keys, string lower, int from, int to, out string text)
        {
            List<Stroke> core = Part(keys, from, to);
            List<Syllable> syl = Hangul.Compose(core);
            string main = Hangul.Join(syl);
            text = Hangul.Join(Hangul.Compose(Part(keys, 0, from))) + main + Hangul.Join(Hangul.Compose(Part(keys, to, keys.Count)));
            if (!AllCommon(syl)) return false;
            if (Korean.Contains(main)) return true;
            // 한 글자(하ㅠㅠ)는 ㅋㅋ·ㅠㅠ 거나 세 번 이상일 때만 (robb, cunn 같은 이름)
            return (syl.Count > 1 || Math.Max(from, keys.Count - to) >= 3 || lower.StartsWith("zz") || lower.EndsWith("zz"))
                   && EnglishScore(lower.Substring(from, to - from)) < (lower.EndsWith("mm") ? 0 : EnglishKeep);
        }

        /// <summary>늘여 쓴 영어의 원래 단어 (yesss → yes, helloooo → hello, sooon → 아님). 없으면 null</summary>
        string Unstretched(string lower)
        {
            int run = RunAtEnd(lower), rest = lower.Length - run;
            if (run < 3 || rest < 1) return null;
            string one = lower.Substring(0, rest + 1), two = lower.Substring(0, rest + 2);
            if (one == "ah" || one == "eh" || one == "oh" || one == "uh" || one == "um" || one == "em" || one == "hm") return one;   // ahhhh
            return IsEnglishWord(one) ? one : IsEnglishWord(two) ? two : null;
        }

        /// <summary>단어 중간에 쌍자음·ㅒㅖ 키만 Shift 로 침 (wOrk = 쟤가, roT = 갰). 영어는 그 자리에 대문자를 쓰지 않음 → 한국어라는 단서</summary>
        static bool KoreanShift(IList<Stroke> keys)
        {
            bool any = false;
            for (int i = 0; i < keys.Count; i++)
            {
                if (!keys[i].Shift) continue;
                if (i == 0 || "qwertop".IndexOf(keys[i].Key) < 0) return false;
                any = true;
            }
            return any;
        }

        static HashSet<string> Set(string words) { return new HashSet<string>(words.Split(' ')); }
        /// <summary>줄임말에서 ' 뒤에 오는 말 → 앞에 올 수 있는 말. 's 는 John's 처럼 아무 영어 단어나 되므로 따로 봄</summary>
        static readonly Dictionary<string, HashSet<string>> ShortForms = new Dictionary<string, HashSet<string>>
        {
            { "t", Set("don doesn didn can couldn won wouldn shouldn isn aren wasn weren hasn haven hadn ain mustn needn mightn shan") },
            { "m", Set("i") },
            { "re", Set("i you we they who what where there how these those") },
            { "ve", Set("i you we they who could would should might must") },
            { "ll", Set("i you he she it we they that this there who what") },
            { "d", Set("i you he she it we they that there who what how where") },
            { "all", Set("y") }, { "am", Set("ma") }, { "clock", Set("o") }, { "em", Set("let") },
        };

        /// <summary>한글 상태에서 친 영어 줄임말 (애ㅜ'ㅅ = don't, ㅑ'ㅡ = I'm)이면 바꾼 결과, 아니면 null. head: ' 앞, rest: ' 뒤</summary>
        public Decision Contraction(IList<Stroke> head, IList<int> headSegs, IList<Stroke> rest, IList<int> restSegs)
        {
            if (head.Count == 0 || rest.Count == 0) return null;
            foreach (var k in head) if (k.Caps) return null;   // 한글 모드 + Caps Lock 이면 화면 글자를 알 수 없음
            foreach (var k in rest) if (k.Caps) return null;
            string he = EnglishText(head), re = EnglishText(rest), h = he.ToLowerInvariant(), r = re.ToLowerInvariant();
            HashSet<string> heads;
            bool ok = r == "s" ? head.Count >= 2 && (IsEnglishWord(h) || Decide(head, true, headSegs).Kind == ConvertKind.ToEnglish)
                               : ShortForms.TryGetValue(r, out heads) && heads.Contains(h);
            if (!ok || Ignore.Contains(h + r) || SessionIgnore.Contains(h + r)) return null;
            List<Syllable> a = Hangul.Compose(head, headSegs), b = Hangul.Compose(rest, restSegs);
            return new Decision
            {
                Kind = ConvertKind.ToEnglish, Converted = he + "'" + re, Original = Hangul.Join(a) + "'" + Hangul.Join(b),
                DisplayedLength = a.Count + 1 + b.Count, KeyString = h + r
            };
        }

        /// <summary>
        /// 선택한 글 변환. 한글과 영문이 섞여 있으면 잘못 친 조각만 골라 바꾸고 (dkssud 하세요 → 안녕 하세요),
        /// 골라낼 것이 없으면 영문 조각을 모두 한글로 바꿈 (스크린tit을 → 스크린샷을). 한 가지 글자뿐이면 통째로 반대로.
        /// </summary>
        public string ConvertSelection(string s, out bool toHangul)
        {
            string whole = Hangul.ConvertText(s, out toHangul);
            if (toHangul || !Regex.IsMatch(s, "[A-Za-z]")) return whole;
            bool found = false, last = true;
            string r = Regex.Replace(s, "[A-Za-z]+|[가-힣ㄱ-ㆎ]+", m =>
            {
                bool latin = m.Value[0] < 128, any;
                var keys = new List<Stroke>();
                foreach (char c in latin ? m.Value : Hangul.ConvertText(m.Value, out any)) keys.Add(new Stroke(char.ToLowerInvariant(c), char.IsUpper(c), false));
                Decision d = DecideAfter(null, m.Index > 0 && char.IsDigit(s[m.Index - 1]), keys, !latin);
                if (d.Kind == ConvertKind.None) return m.Value;
                found = true; last = d.Kind == ConvertKind.ToHangul;
                return d.Converted;
            });
            toHangul = last;
            bool h;
            return found ? r : Regex.Replace(s, "[A-Za-z]+", m => Hangul.ConvertText(m.Value, out h));
        }

        /// <summary>판단 없이 반대 모드로 바꾼 결과 ("지금 바로 변환" 단축키용). 바꿀 수 없으면 null</summary>
        /// <param name="segs">한글 상태에서 화면에 보이는 글자 조각 (Backspace 로 생긴 확정 경계). 없으면 null</param>
        public Decision Flip(IList<Stroke> keys, bool hangulMode, IList<int> segs = null)
        {
            if (keys.Count == 0) return null;
            string eng = EnglishText(keys);
            List<Syllable> syl = hangulMode ? Hangul.Compose(keys, segs) : Hangul.Compose(keys);
            string han = Hangul.Join(syl);
            string lower = eng.ToLowerInvariant();
            if (!hangulMode)
                return new Decision { Kind = ConvertKind.ToHangul, Converted = han, Original = eng, DisplayedLength = keys.Count, KeyString = lower, Forced = true };
            foreach (var k in keys) if (k.Caps) return null;   // 한글 모드 + Caps Lock 이면 화면 글자를 알 수 없음
            return new Decision { Kind = ConvertKind.ToEnglish, Converted = eng, Original = han, DisplayedLength = syl.Count, KeyString = lower, Forced = true };
        }

        // 영어 단어 바로 뒤에 붙는 조사·서술격 조사 (ai가, pc에서, app을, api는, usb예요)
        // 참고: 조사 목록은 표준국어대사전의 격조사·보조사·접속조사 중 채팅에서 영어 낱말 뒤에 흔히 붙는 것만 골랐음.
        //   한영 자동 변환 오픈소스(inko, kortype, korean-utils 등)는 자판 변환만 하고 '영어 + 조사' 나눔은 없어서 직접 구현.
        static readonly HashSet<string> Josa = new HashSet<string>(new[] {
            "가", "이", "은", "는", "을", "를", "에", "의", "와", "과", "도", "로", "으로", "만", "에서", "에게", "한테", "께",
            "랑", "이랑", "까지", "부터", "처럼", "보다", "마다", "밖에", "조차", "이나", "나", "이든", "든", "이라도", "라도",
            "야", "이야", "요", "이요", "예요", "이에요", "인", "인데", "이고", "고", "이라", "라", "이라고", "라고", "이랑은",
            "이다", "다", "였다", "입니다", "입니까", "이라는", "라는", "이란", "인가", "인가요", "이었다", "에선", "에서는", "에는", "으로는", "로는", "한테는", "이는", "이가", "에요" });

        /// <summary>키로 보면 영어 단어 끝에 거의 없는 조사 (Tom은 = Tomdms). 도(eh)·다(ek)·요(dy) 는 영어 끝과 헷갈려서 뺌 (Halteh, burek)</summary>
        static readonly HashSet<string> ClearJosa = Set("은 는 이 가 을 를 의 에 와 과 에서 에게 한테 이랑 까지 부터 처럼 보다 입니다 입니까 이에요 이라는 라는 이라고 라고 에는 에서는");

        /// <summary>글쇠가 영어 단어에 안 나오는 조사(라고 = fkrh, 에서 = dptj, 는 = sms)와 라고·라는 뒤에 이어 쓴 말(라고했어, 라는게)</summary>
        static bool StrongJosa(string s) { return s.Length > 1 && ClearJosa.Contains(s) || "은는을를의와과만".Contains(s) || Quote(s); }
        static bool Quote(string s) { s = s.TrimStart('이'); return s.StartsWith("라고") || s.StartsWith("라는"); }

        /// <summary>영어+숫자 뒤에 이어 친 말(gpt4라고, win11에서)을 한글로 바꿔도 되는지. 비밀번호·코드(a1b)가 바뀌지 않게 조사만</summary>
        public static bool AfterCode(string s) { return ClearJosa.Contains(s) || Quote(s) || s == "도" || s == "로" || s == "으로" || s == "만"; }

        /// <summary>영문으로 친 '영어+숫자' 뒤에 이어 친 말(gpt4라고, a4용지). 조사이거나 두 글자 넘는 한국어 낱말일 때만 바꿈</summary>
        public Decision DecideAfterCode(IList<Stroke> keys)
        {
            Decision d = Decide(keys, false);
            return d.Kind == ConvertKind.ToHangul && (AfterCode(d.Converted) || !d.Mixed && d.Converted.Length > 1 && (Korean.Contains(d.Converted) || EnglishScore(d.KeyString) < -5)) ? d : new Decision { Kind = ConvertKind.None };
        }

        /// <summary>한글 상태에서 숫자 바로 앞에 친 깨진 글자가 영어인지 (ㅁ4 = a4, ㄴ24 = s24, ㅔㄴ4 = ps4, ㅎㅅㅁ5 = gta5). ㅡ0ㅡ 표정과 ㅅ1발 ㅁ1친 ㅂ2 같은 말은 아님</summary>
        bool CodeHead(IList<Stroke> keys, List<Syllable> syl, string lower, string tail, string next)
        {
            if (tail.Length == 0 || tail[0] < '1' || tail[0] > '9' || !syl.TrueForAll(s => !s.Complete)) return false;
            if (lower.Trim(lower[0]) == "" && keys.Count > 1 || ChatJamo.Contains(lower)) return false;   // ㅋㅋ2, ㄹㅇ21세기
            if (keys.Count > 1) return IsEnglishWord(lower) || CapsAcronyms.Contains(lower) || Units.Contains(lower) || !OnlyConsonants(syl) && lower.IndexOfAny("qwertasdfgzxcv".ToCharArray()) >= 0;
            if (!keys[0].Shift && LaughJamo.Contains(syl[0].Text)) return false;
            bool josa = Josa.Contains(next);
            if (!keys[0].Shift && "qwt".IndexOf(lower[0]) >= 0) return josa;   // ㅅ8, ㅂ2
            return josa || tail[0] != '1' || "qwta".IndexOf(lower[0]) < 0 || next == "" && tail != "18";
        }

        /// <summary>영문 상태에서 숫자 앞에 친 말이 한국어일 수 있는지. 혼자서는 안 바꾸는 말(제1회 의 제 = wp)도 포함</summary>
        public bool KoreanHead(IList<Stroke> keys)
        {
            return Decide(keys, false).Kind != ConvertKind.None || !PlainEnglish(EnglishText(keys).ToLowerInvariant()) && LooksKoreanInContext(keys);
        }

        /// <summary>숫자를 끼고 붙여 친 말의 한 조각 (시즌2의 = 시즌+2, 의)</summary>
        public sealed class Piece { public IList<Stroke> Keys; public IList<int> Segs; public string Tail; }

        /// <summary>
        /// 숫자를 끼고 붙여 친 말(시즌2의, 별5개, a4용지, ps4로)의 판단. 마지막 조각 뒤의 숫자는 결과에 안 넣음.
        /// 영문 상태에서는 모든 조각이 한국어(또는 숫자 뒤의 단위)일 때만 바꿈
        /// </summary>
        public Decision DecidePieces(IList<Piece> pieces, bool hangulMode)
        {
            var none = new Decision { Kind = ConvertKind.None };
            string conv = "", orig = "", key = "";
            int shown = 0;
            bool changed = false, korean = false, mixed = false;
            for (int i = 0; i < pieces.Count; i++)
            {
                Piece p = pieces[i];
                bool last = i == pieces.Count - 1, afterDigit = i > 0 && char.IsDigit(pieces[i - 1].Tail[pieces[i - 1].Tail.Length - 1]);
                foreach (var k in p.Keys) if (k.Caps) return none;
                List<Syllable> syl = hangulMode ? Hangul.Compose(p.Keys, p.Segs) : Hangul.Compose(p.Keys);
                string eng = EnglishText(p.Keys), lower = eng.ToLowerInvariant(), han = Hangul.Join(syl), text = hangulMode ? han : eng;
                Decision d = DecideAfter(null, afterDigit, p.Keys, hangulMode, p.Segs);
                if (hangulMode)
                {
                    List<Syllable> next = last ? null : Hangul.Compose(pieces[i + 1].Keys, pieces[i + 1].Segs);
                    if (i == 0 && (next == null || AllCommon(next)) && CodeHead(p.Keys, syl, lower, p.Tail, next == null ? "" : Hangul.Join(next))) { text = eng; changed = korean = true; }
                    // 한국어 뒤에서는 단위나 확실한 영어만 (별5개ㅋ → roz, 쳇ㅡ3ㅡ → m 방지)
                    else if (d.Kind == ConvertKind.ToHangul || d.Kind == ConvertKind.ToEnglish && (i == 0 || changed || SureEnglish.Contains(lower)
                             || Units.Contains(lower) && pieces[i - 1].Keys[pieces[i - 1].Keys.Count - 1].Key != p.Keys[0].Key)) { text = d.Converted; changed = true; korean |= d.Kind == ConvertKind.ToHangul; }
                    else korean = true;
                }
                else if (d.Kind != ConvertKind.None) { text = d.Converted; changed = true; mixed |= d.Mixed; }
                else if (i > 0 && afterDigit && Units.Contains(lower)) mixed = true;   // 용량16gb
                else if (i > 0 ? LooksKoreanInContext(p.Keys) : KoreanHead(p.Keys)) text = han;
                else return none;
                conv += text + (last ? "" : p.Tail);
                orig += (hangulMode ? han : eng) + (last ? "" : p.Tail);
                key += lower + (last && pieces.Count > 1 ? "" : p.Tail);
                shown += (hangulMode ? syl.Count : p.Keys.Count) + (last ? 0 : p.Tail.Length);
            }
            if (!changed || Ignore.Contains(key) || SessionIgnore.Contains(key)) return none;
            bool toHangul = !hangulMode || korean;
            return new Decision
            {
                Kind = toHangul ? ConvertKind.ToHangul : ConvertKind.ToEnglish, Converted = conv, Original = orig, DisplayedLength = shown, KeyString = key,
                Mixed = mixed || hangulMode && korean, SameMode = hangulMode && korean
            };
        }

        /// <summary>StrongJosa 앞의 말이 영어인지. 목록에 없는 말(snich라고)과 드문 단어(loading라고)도 봄</summary>
        bool EnglishHead(List<Stroke> head, string p, List<Syllable> syl, string josa, bool hangulMode, string lower)
        {
            if (josa[0] == '라' && p.EndsWith("dl")) return false;   // appledl + 라고 가 아니라 apple + 이라고
            // 라고·라는 은 받침 뒤에 안 붙음(이라고) → 랙라고 는 for라고. ㄹ 은 말라고·달라고 가 있어서 뺌
            Syllable end = syl[syl.Count - 1];
            int final = end.Complete ? (end.Text[0] - 0xAC00) % 28 : 0;
            bool caps = head.TrueForAll(k => k.Shift);
            if (josa[0] == '라' && final != 0 && final != 8 && (caps || IsEnglishWord(p))) return true;   // SKT라고 (났라고)
            if (AllCommon(syl)) return p.Length >= 4 && (hangulMode ? SureEnglish.Contains(p) : PlainEnglish(p)) && !Korean.Contains(Hangul.Join(syl));   // work라고 (재가라고)
            bool known = IsEnglishWord(p);
            // 목록에 없는 말은 긴 조사부터: Maga이라는 을 Magadlfk는 으로 자르지 않게
            if (!known) for (int i = head.Count - 1; i > 1; i--)
            {
                string longer = Hangul.Join(Hangul.Compose(Part(head, i, head.Count))) + josa;
                if (Josa.Contains(longer) || Tails.Contains(longer) || Quote(longer)) return false;
            }
            // 통째로도 영어로 바뀔 말이면(brexitrk) 나누는 쪽이 나음
            if (hangulMode) return (known || EnglishScore(p) > 5 || EnglishScore(lower) > 2) && Decide(head, true).Kind == ConvertKind.ToEnglish;
            return known || caps || LooksEnglish(p) && EnglishScore(p) > 0;
        }

        /// <summary>받침 있는 한글 한 글자와 키가 겹치는 약어: 눈 맨 운 펜 센 롱 봉 폰 친 궁. 낫는(skt)·신는(tls)·든가(ems) 처럼 틀린 조사가 말이 되는 것은 뺌</summary>
        static readonly HashSet<string> Clashing = Set("sns aos dns vps tps fhd qhd vhs cls rnd");

        /// <summary>받침 있는 글자 뒤에 올 수 없는 조사인지 (눈는, 눈를 → sns는, sns를)</summary>
        static bool WrongJosa(List<Syllable> syl, string josa)
        {
            int final = (syl[syl.Count - 1].Text[0] - 0xAC00) % 28;
            return final > 0 && ("는를가와".Contains(josa) || josa == "로" && final != 8);
        }

        /// <summary>영어 뒤에 붙는 하다·되다·시키다 (commit했어, update되면, test시켜줘)와 Josa 에 없는 조사 (api지만, github면)</summary>
        static readonly HashSet<string> Tails = MakeTails();

        static HashSet<string> MakeTails()
        {
            var t = Set("하고 하고는 하고도 하면 께서 께서는 으로서 로서 으로써 로써 에도 에만 에까지 에서만 에서도 에서의 에서부터 까지도 까지는 까지만 부터는 부터도 만이 만은 만을 만의 만도 만으로 로만 으로만 로도 으로도 로부터 으로부터 와는 와도 과는 과도 와의 과의 보다는 보다도 처럼은 한테도 한테서 에게는 에게도 "
                      + "란 이며 이자 이든지 든지 거나 이거나 마저 대로 만큼 만큼은 만큼이나 끼리 씩 째 짜리 이야말로 야말로 같은 같이 같아 같아요 같은데 말고 말고는 빼고 이니 이어서 여서 일 일까 일까요 인지 인거 인듯 인데요 인데도 이신 이었던 였던");
            foreach (string s in "지만 니까 네 네요 죠 라서 라면 면 라도 라니 었어 었어요 었는데 었습니다 었지 거든 거든요 잖아 잖아요 긴 기도 구나 군요".Split(' '))
            {
                t.Add("이" + s);
                t.Add(s.StartsWith("었") ? "였" + s.Substring(1) : s);
            }
            string[] after = {
                "다 고 고는 고도 고서 고요 고자 구 구요 는 는데 는데요 는지 는건 는게 는거 는걸 면 면서 면서도 니 니까 기 기만 기도 기로 기는 기가 기에 지 지만 지도 지는 지마 자 자고 자는 자마자 게 게끔 려고 려면 려는 러 거나 거든 든 든지 던 던데 네 네요 냐 냐고 나 나요 도록 신 시는 시면 시고 시죠 시나요 실 세요 며 므로 라 라고 라는 라면 다가 다보니 겠다 겠어 겠어요 겠네 겠네요 겠습니다 겠지 겠지만 겠는데 죠 지요",
                " 요 서 서는 도 도되 야 야지 야돼 야해 야함 야할 야겠다 야죠 야만 줘 줘요 줘서 주세요 주면 주고 주는 주니 주네 주지 줄 준 줬 줬어 줬는데 줌 드림 드려 드릴 드립니다 봐 봐요 봐야 보고 보자 보면 보니 보니까 본 볼 봤 봤어 봤는데 봤더니 놓고 놓은 놨어 둬 둔 두고 뒀어 버려 버렸 버렸어 버린 버림 라 라고",
                "다 다가 다고 다는 다면 다며 어 어요 어서 어도 어야 으면 으니 으니까 을 을때 음 는데 는데요 는지 네 네요 나 나요 냐 냐고 고 고요 지 지만 죠 지요 던 던데 습니다 습니까 거든 거든요 잖아 잖아요 구나 더니 더라 더라고 더라고요 더라구요 었던 었는데 었다",
                " 까 까요 게 게요 거 건 걸 께 께요 지 지도 때 때는 때도 때마다 수 수록 수가 수도 수는 래 래요 려고 텐데 뿐 만 만한 듯 뻔 거야 거예요 거고 거임 거니까",
                " 다 다고 다는 다면 다며 다음 뒤 뒤에 후 후에 지 채 거 건 것 걸 게 거야 테 번 듯 대 대요 데 데요 적 상태",
                " 이 을 은 과 으로 에",
                "니다 니다만 니까 시다" };
            foreach (string stems in new[] { "하 해 했 할 한 함 합", "되 돼 됐 될 된 됨 됩", "시키 시켜 시켰 시킬 시킨 시킴 시킵" })
            {
                string[] stem = stems.Split(' ');
                for (int i = 0; i < stem.Length; i++) foreach (string a in after[i].Split(' ')) t.Add(stem[i] + a);
            }
            return t;
        }

        /// <summary>앞부분이 한국어 단어이거나 한 글자라도 영어로 볼 묶음 (for문 = 랙문, sns계정 = 눈계정, x축, k팝)</summary>
        static readonly HashSet<string> Pairs = Set("for문 if문 while문 else문 switch문 case문 try문 catch문 throw문 return문 import문 print문 select문 insert문 update문 delete문 where문 sql문 qr코드 dna검사 dna정보 dna분석 sns계정 sns광고 sns마케팅 sns채널 sns게시물 sns게시글 sns인증 dns서버 dns주소 dns설정 x축 y축 z축 x좌표 y좌표 z좌표 x선 a팀 b팀 c팀 a급 b급 c급 s급 a형 b형 o형 a안 b안 e메일 k팝 t셔츠 u턴 c언어 s사이즈 m사이즈 l사이즈 xl사이즈 a급영화 b급영화 c급영화");

        /// <summary>한국어 문장 속의 짧은 영어(C, OO): 글자만 영어로 바꾸고 한글 상태는 그대로 ('ai가' 와 같은 방식)</summary>
        static Decision KeepHangul(Decision d) { d.Kind = ConvertKind.ToHangul; d.Mixed = d.SameMode = true; return d; }

        static bool Circles(string eng) { return eng.Length > 1 && eng.Trim('O') == ""; }

        /// <summary>영어 뒤에 붙을 수 있는 말인지: 하다·조사(Tails), 또는 명사와 그 뒤의 조사 (파일, 파일을). noun: 명사 부분</summary>
        bool IsTail(string head, string s, out string noun)
        {
            noun = "";
            if (Tails.Contains(s)) return true;
            for (int k = Math.Min(s.Length, 5); k > 0; k--)
            {
                string rest = s.Substring(k);
                noun = s.Substring(0, k);
                if ((Nouns.Contains(noun) || Pairs.Contains(head + noun)) && (rest == "" || Josa.Contains(rest) || Tails.Contains(rest))) return true;
            }
            return false;
        }

        /// <summary>
        /// '영어 단어 + 조사' 로 나눠 볼 수 있으면 앞은 영어, 뒤는 한글로 바꾼 결과 (airk → ai가, 한글 상태의 먀가 → ai가). 아니면 null.
        /// 앞부분은 영어 단어 목록(또는 사용자가 예외로 둔 단어)에 있어야 하고, 한국어로도 말이 되는 경우(sork = 내가, tofh = 새로)는 한국어를 우선.
        /// </summary>
        /// <param name="unit">숫자 바로 뒤에 친 말: 앞부분을 단위로만 봄 (16gb로)</param>
        Decision MixedJosa(IList<Stroke> keys, bool hangulMode, string eng, string lower, string han, int shown, bool unit = false)
        {
            if (!unit && (Korean.Contains(han) || Josa.Contains(han))) return null;   // 통째로 조사인 말(으로=dm+로, 에는, 보다)은 안 나눔
            // 첫 글자가 쌍자음이고 전부 멀쩡한 한글이면 한국어 (쏟는 → The는 이던 문제)
            bool korean = keys.Count > 1 && keys[0].Shift && "qwert".IndexOf(keys[0].Key) >= 0 && char.IsLower(eng[1]) && AllCommon(Hangul.Compose(keys));
            int max = Math.Min(keys.Count - 1, 24);
            for (int n = 1; n <= max; n++)
            {
                int split = keys.Count - n;
                var tailKeys = new List<Stroke>(n);
                for (int i = split; i < keys.Count; i++) tailKeys.Add(keys[i]);
                List<Syllable> tsyl = Hangul.Compose(tailKeys);
                bool complete = true;
                foreach (var s in tsyl) if (!s.Complete) complete = false;
                if (!complete) continue;
                string josa = Hangul.Join(tsyl), noun = "";
                if (josa == "로" && lower.Substring(0, split).EndsWith("dm")) continue;   // m으로 를 mdm로 로 나누지 않음
                bool plain = Josa.Contains(josa);
                string p = lower.Substring(0, split), shownHead = eng.Substring(0, split);
                // 3d영화, sf영화. 영문 상태에서는 vrey(very) 같은 영어 오타를 vr됴 로 나누지 않게 한국어다울 때만
                bool mixer = (unit ? Units : Mixers).Contains(p) && EnglishScore(lower) < (hangulMode ? 4 : -3) && !(p.Length == 2 && eng == eng.ToUpperInvariant()) && !IsEnglishWord(lower) && AllCommon(tsyl) && !AllCommon(Hangul.Compose(Part(keys, 0, split))) && josa != "어";   // tv어 는 싶어 의 오타
                // 조사까지 붙였을 때 영어다움이 떨어지는 정도. 안 떨어지면 통째로 이름이나 드문 말 (wikileaks = wikile만, minsk = min나)
                double drop = EnglishScore(p) - EnglishScore(lower);
                bool whole = !hangulMode && drop < (IsEnglishWord(p) ? 0 : 4);
                bool strong = !unit && split > 1 && StrongJosa(josa) && !(whole && josa.Length == 1) && AllCommon(tsyl);
                // 목록에 없는 말 + 가 이 에 도 로: 조사까지 붙이면 영어다움이 뚝 떨어질 때 (brexitrk = brexit가)
                if (!strong && !unit && plain && split >= 4 && josa.Length == 1 && "가이에도로".Contains(josa) && !IsEnglishWord(p) && AllCommon(tsyl))
                    strong = drop > (hangulMode ? 2 : 4);
                if (korean && !strong || !(Circles(shownHead) && AllCommon(tsyl)) && !plain && !mixer && !strong && !IsTail(p, josa, out noun)) continue;

                bool circles = Circles(shownHead) && AllCommon(tsyl);   // OOO기, OO는
                bool known = circles || mixer || noun != "" && Pairs.Contains(p + noun) || unit && Units.Contains(p);
                if (!known && (unit || split < 2)) continue;   // 영어는 2글자 이상
                // sns(눈)·aos(맨) 는 한글과 겹쳐서 단어 목록에 없음: 받침에 안 맞는 조사(맨를, 눈라고)면 영어. 눈가·센가·친가 는 있는 말
                if (Clashing.Contains(p) && (plain && (keys[0].Shift && PlainKey(p[0]) || WrongJosa(Hangul.Compose(Part(keys, 0, split)), josa) && han != "눈가" && han != "센가" && han != "친가") || josa[0] == '라' && Quote(josa))) known = true;
                if (josa.Length > 1 && Joined(p) && !AllCommon(Hangul.Compose(Part(keys, 0, split)))) known = true;   // wutheringwaves하지마. 밋밋했지만(alt+alt+got)은 한국어
                // 대문자가 뒤쪽에만 있으면 영어가 아니라 쌍받침을 친 한국어 (쳤다 = cuTek → cuT다, 했을 = goTdmf → goT을 이던 문제)
                if (shownHead != p && shownHead != p.ToUpperInvariant() && shownHead.Substring(1) != p.Substring(1)
                    && split < 5 && !EnglishShift(Part(keys, 0, split))) continue;   // iPhone은, GitHub에 는 나눔
                List<Syllable> hsyl = Hangul.Compose(Part(keys, 0, split));
                if (!known && !(strong && EnglishHead(Part(keys, 0, split), p, hsyl, josa, hangulMode, lower)))
                {
                    if (korean) continue;
                    // 다(ek)·요(dy)·야(di)·나(sk) 는 이름 끝과 겹쳐서 드문 단어 뒤에서는 안 나눔 (dalek, mundy, fendi)
                    bool more = MoreEnglish.Contains(p) && plain && (whole && josa.Length == 1 || p.Length < 5 && (AllCommon(Hangul.Compose(keys)) || josa.Length == 1 && !"은는이가을를에의와과도로만".Contains(josa)));
                    if ((!IsEnglishWord(p) || more) && !Ignore.Contains(p) && !SessionIgnore.Contains(p)) continue;
                    // 하다·명사 꼬리는 앞부분이 한글로 깨지거나 확실한 영어일 때만 (행해 = god해, 약하고 = dir하고 로 안 나눔)
                    if (!plain && AllCommon(hsyl) && !SureEnglish.Contains(p)) continue;
                    if (josa == "해" && !hangulMode && split < 4) continue;   // fargo, ringo
                    // 두 글자 영어는 한국어 오타와 헷갈림 (ㅡㄱ들 = 그들, ㅁㅅ해 = 못해) → 한글 상태에서는 두 글자 이상 낱말(ui버튼)만
                    if (hangulMode && !plain && noun.Length < 2 && split == 2 && !TwoLetters.Contains(p)) continue;   // ㅁ라해(afk해) = 말해
                    // 한글 상태에서 통째로 멀쩡한 글자면 짧은 약자(ai, api)나 확실한 영어만 나눔 (리마는 → flak는, 무민은 → anals은 이던 문제)
                    if (hangulMode && p.Length > 3 && !SureEnglish.Contains(p) && AllCommon(Hangul.Compose(keys))) continue;
                    if (Korean.Contains(Hangul.Join(hsyl)) && !(split > 2 && SureEnglish.Contains(p) && plain && WrongJosa(hsyl, josa))) continue;   // so=내, go=해, to=새 → 내가 · 해는 · 새로
                }

                return new Decision
                {
                    Kind = ConvertKind.ToHangul, Converted = eng.Substring(0, split) + josa,
                    Original = hangulMode ? han : eng, DisplayedLength = shown, KeyString = lower,
                    Mixed = true, SameMode = hangulMode
                };
            }
            return null;
        }

        /// <param name="segs">한글 상태에서 화면에 보이는 글자 조각 (Backspace 로 생긴 확정 경계). 없으면 null</param>
        public Decision Decide(IList<Stroke> keys, bool hangulMode, IList<int> segs = null)
        {
            var none = new Decision { Kind = ConvertKind.None };
            if (keys.Count == 0) return none;
            if (!hangulMode && keys[0].Caps && !keys[keys.Count - 1].Caps)
            {
                // Caps Lock 으로 친 영어 뒤에 끄고 이어 친 한국어 (NASA라고): 화면 글자가 같은 Shift 로 바꿔서 봄
                var shifted = new List<Stroke>(keys.Count);
                foreach (var k in keys) shifted.Add(new Stroke(k.Key, char.IsUpper(k.EnglishChar), false));
                Decision c = Decide(shifted, false);
                return c.Mixed ? c : none;
            }
            foreach (var k in keys) if (k.Caps) return none;

            string eng = EnglishText(keys);
            string lower = eng.ToLowerInvariant();
            if (Ignore.Contains(lower) || SessionIgnore.Contains(lower)) return none;

            List<Syllable> syl = hangulMode ? Hangul.Compose(keys, segs) : Hangul.Compose(keys);
            string han = Hangul.Join(syl);

            // 사용자가 지정한 "항상 바꿀 단어"는 판단 규칙보다 우선
            if (!hangulMode && ForceHangul.Contains(lower))
                return new Decision { Kind = ConvertKind.ToHangul, Converted = han, Original = eng, DisplayedLength = keys.Count, KeyString = lower, Forced = true };
            if (hangulMode && ForceEnglish.Contains(lower))
                return new Decision { Kind = ConvertKind.ToEnglish, Converted = eng, Original = han, DisplayedLength = syl.Count, KeyString = lower, Forced = true };

            // 대문자 한 글자 (K, I, 비타민 C). 시프트를 눌러도 한글이 같은 글쇠라 한국어면 누를 이유가 없음. ㅋ ㅎ ㅠ ㅜ 는 채팅에서 혼자 써서 뺌
            // OO, OOO (이름·욕을 가린 동그라미): ㅒㅒ 라는 한국어는 없음
            if (Circles(eng)) return hangulMode ? KeepHangul(new Decision { Converted = eng, Original = han, DisplayedLength = syl.Count, KeyString = lower }) : none;
            if (hangulMode && Level > 0 && keys.Count == 1 && keys[0].Shift && "qwertopzgbn".IndexOf(lower[0]) < 0)
                return new Decision { Kind = ConvertKind.ToEnglish, Converted = eng, Original = han, DisplayedLength = 1, KeyString = lower };
            if (keys.Count < (Level == 0 ? 3 : 2)) return none;

            Decision caps = Level > 0 ? CapsThenKorean(keys, hangulMode, eng, lower, han, hangulMode ? syl.Count : keys.Count) : null;
            if (caps == null && Level > 0 && keys.Count > 3 && !AllCommon(syl) && !IsEnglishWord(lower)) caps = KoreanThenAcronym(keys, hangulMode, eng, lower, han, hangulMode ? syl.Count : keys.Count);
            if (caps != null) return caps;

            if (!hangulMode)
            {
                if (Terminal && Commands.Contains(lower)) return none;
                // 영문 상태에서 친 글자 -> 한글로 바꿀지
                // Shift 를 잘못 눌러도(QLdir) 쌍자음이 없는 키(L=ㅣ 등)는 한글이 똑같으므로 그대로 판단 → 삐약
                bool koreanShift = KoreanShift(keys) && AllCommon(syl);
                if (!koreanShift && (TypedEnglish(lower, han) || Unstretched(lower) != null || Level < 2 && (Acronym(keys, lower, syl) || CapitalOne(keys, syl)))) return none;
                Decision mixed = MixedJosa(keys, false, eng, lower, han, keys.Count);
                if (koreanShift && syl.Count > 1) return mixed ?? new Decision { Kind = ConvertKind.ToHangul, Converted = han, Original = eng, DisplayedLength = keys.Count, KeyString = lower };
                // ㅋㅋㅋㅋ ㅠㅠㅠ 만 친 경우: 영어로는 안 쓰는 길이만 (zzz, ggg 는 그대로)
                bool laughOnly = RunAtEnd(lower) == lower.Length && (lower[0] == 'b' ? keys.Count >= 3 : "zgn".IndexOf(lower[0]) >= 0 && keys.Count >= 4);
                int from, to;
                if (laughOnly || Level > 0 && ChatCore(keys, lower, out from, out to) && (KoreanCore(keys, lower, from, to, out han) || from >= 3 && KoreanCore(keys, lower, from - 1, to, out han)))   // 뒤쪽: ㅎㅎ해요 처럼 웃음과 첫소리가 같은 말
                    return new Decision { Kind = ConvertKind.ToHangul, Converted = han, Original = eng, DisplayedLength = keys.Count, KeyString = lower };
                if (mixed != null) return mixed;
                if (!IsValidKorean(syl) || NotKorean.Contains(lower)) return none;
                if (Level < 2 && !Korean.Contains(han) && EnglishScore(lower) > (EnglishShift(keys) ? CapitalKeep : EnglishKeep)) return none;   // 목록에 없는 이름·신조어 (shanti = 노무샤)
                return new Decision
                {
                    Kind = ConvertKind.ToHangul, Converted = han, Original = eng,
                    DisplayedLength = keys.Count, KeyString = lower
                };
            }
            else
            {
                // 한글 상태에서 친 글자 -> 영문으로 바꿀지
                Decision name = Level > 0 && keys[0].Shift && !IsEnglishWord(lower) ? MixedJosa(keys, true, eng, lower, han, syl.Count) : null;   // Mary가
                if (name != null) return name;
                if (Level > 0 && Acronym(keys, lower, syl) || EnglishShift(keys) && !OnlyOneJamoKind(lower) && (IsEnglishWord(lower) || Level > 0 && !Korean.Contains(han) && LooksEnglish(lower) && EnglishScore(lower) > CapitalKeep))
                    return new Decision { Kind = ConvertKind.ToEnglish, Converted = eng, Original = han, DisplayedLength = syl.Count, KeyString = lower };
                if (Korean.Contains(han)) return none;
                // Then = 쏘두, Work = 째가: 대문자로 시작하는 흔한 영어이고 한국어 낱말은 아님
                if (Level > 0 && keys.Count >= 4 && keys[0].Shift && eng.Substring(1) == lower.Substring(1) && PlainEnglish(lower))
                    return new Decision { Kind = ConvertKind.ToEnglish, Converted = eng, Original = han, DisplayedLength = syl.Count, KeyString = lower };
                // ㅠㅠ모두, 좀ㅎㅎ, 진짜ㅏㅏㅏ: 꾸밈을 떼면 멀쩡한 한국어
                if (!IsEnglishWord(lower) && KoreanChat(keys, lower)) return none;
                // yesss, noooo: 늘여 쓴 영어 단어
                string plain = Level > 0 ? Unstretched(lower) : null;
                if (plain != null && !AllCommon(Hangul.Compose(Part(keys, 0, plain.Length))))
                    return new Decision { Kind = ConvertKind.ToEnglish, Converted = eng, Original = han, DisplayedLength = syl.Count, KeyString = lower };
                // 마지막 글자만 Shift 이고 글자는 완성됨 (햬 = gO, 냬 = sO): 영어를 그렇게 쓰지 않으니 한국어 오타
                if (char.IsUpper(eng[eng.Length - 1]) && eng.Substring(0, eng.Length - 1) == lower.Substring(0, eng.Length - 1) && syl.TrueForAll(s => s.Complete)) return none;
                // 해ㅠ, 내ㅜ, ㅇㅁㅇ. 얘ㅜ(dOn)·걔ㅠ(rOb) 처럼 중간의 쌍자음·ㅒㅖ 키만 Shift 로 친 것도 한국어
                if (HangulKeep.Contains(eng) || syl.Count == 2 && syl[0].Complete && "ㅠㅜㅡ".Contains(syl[1].Text) && KoreanShift(keys)) return none;
                if (IsShiftSlipTypo(keys, segs)) return none;   // 떄문, 뺴고, 썌 처럼 Shift 를 덜 뗀 한국어 오타
                Decision mixed = IsEnglishWord(lower) ? null : MixedJosa(keys, true, eng, lower, han, syl.Count);   // week → we다 방지
                if (mixed != null) return mixed;
                int invalid = 0, broken = 0;
                foreach (var s in syl)
                {
                    if (!s.Complete) broken++;
                    if (!s.Complete || !Hangul.IsCommonOrChat(s.Text[0])) invalid++;   // 됬 처럼 채팅에서 흔한 글자는 멀쩡한 한글로 봄
                }
                if (invalid == 0 && !SureEnglish.Contains(lower)) return none;
                bool typing = MaybeTypingKorean(keys, segs);
                bool dict = IsEnglishWord(lower);
                if (typing && OddCase(eng)) return none;   // 했ㅇ(goTd), 했ㄴ(goTs)
                // ㅋㅋ, ㅇㅇ, ㅠㅠ 같은 자음/모음 놀이 보호. 사전 단어는 한글 쪽에 자음과 모음이 섞여 있으면 허용 (html=ㅗ싀, thx=솥, btw=ㅠㅅㅈ)
                if (!HasVowel(lower) && (!dict || OnlyOneJamoKind(lower)) && !SureEnglish.Contains(lower)) return none;

                // 깨진 글자가 있고 철자가 영어에 가까우면 영어로 봄 (누ㅑ초 = snich): 신중은 사전 단어만, 보통·적극은 3글자 이상 (적극이 더 낮은 기준)
                // 깨진 글자 비율만 보던 때는 한국어 오타(안ㅕㅇ, 그래ㅛㅇ)의 7% 가 영어로 바뀌고 누ㅑ초 는 안 바뀌었음. 기준을 낮출수록 드문 이름을 더 살리고 오타를 더 바꿈 (지금 오타의 2%)
                // 단, 완성된 글자 하나뿐이면(돍, 냬, 똠) 영어보다 한글 오타일 가능성이 높아서 사전 단어일 때만
                // 모든 글자가 완성된 한글이면(드문 글자가 섞여도) 사전 단어일 때만: 딮기 · 롤챔스 같은 신조어·줄임말을 영어로 바꾸지 않음 (딮기 → elvrl)
                bool oneSyllable = syl.Count == 1 && syl[0].Complete;
                bool consonant = lower.IndexOfAny("qwertasdfgzxcv".ToCharArray()) >= 0;   // 모음만 친 것(ㅗㅜㅑ)은 한국어 채팅
                bool garbage = oneSyllable || broken == 0 || typing || !consonant ? false   // 빈ㄷ, 당ㅅ 은 치는 중이거나 한글 오타
                             : Level == 1 ? keys.Count >= 3 && !OnlyConsonants(syl) && LooksEnglish(lower) && EnglishScore(lower) > 2
                             : Level == 2 ? keys.Count >= 3 && !OnlyConsonants(syl) && LooksEnglish(lower) && EnglishScore(lower) > 1
                             : false;
                // 멀쩡한 글자가 하나도 없으면(ㄹㄷㅇㄷㄱㄷㄱ = federer, ㅑㅙㅔ = ihop) 짧거나 점수가 낮아도 영어. 모음만 친 것(ㅗㅜㅑ)은 한국어 채팅
                if (Level > 0 && broken > 0 && invalid == syl.Count && keys.Count >= 3 && !typing && !OnlyConsonants(syl) && consonant && LooksEnglish(lower) && EnglishScore(lower) > 0) garbage = true;
                // Aiyah = 먀ㅛ모: 첫 글자를 대문자로 친 깨진 말
                if (Level > 0 && broken > 0 && keys.Count >= 3 && EnglishShift(keys) && !OnlyOneJamoKind(lower) && LooksEnglish(lower)) garbage = true;
                if (!dict && !garbage) return none;
                return new Decision
                {
                    Kind = ConvertKind.ToEnglish, Converted = eng, Original = han,
                    DisplayedLength = syl.Count, KeyString = lower
                };
            }
        }
    }
}
