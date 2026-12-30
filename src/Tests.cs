// 핵심 로직 테스트 (콘솔용): build.bat test
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Text;

namespace HanEngAuto
{
    static class Tests
    {
        static int fail;

        static List<Stroke> K(string s)
        {
            var l = new List<Stroke>();
            foreach (char c in s) l.Add(new Stroke(char.ToLowerInvariant(c), char.IsUpper(c), false));
            return l;
        }

        static void Compose(string keys, string expect)
        {
            string got = Hangul.Join(Hangul.Compose(K(keys)));
            Check(got == expect, "compose " + keys + " -> " + got + " (기대: " + expect + ")");
        }

        static void Decide(Detector d, string keys, bool hangul, ConvertKind expect, string expectText)
        {
            var r = d.Decide(K(keys), hangul);
            bool ok = r.Kind == expect && (expect == ConvertKind.None || r.Converted == expectText);
            Check(ok, (hangul ? "[한] " : "[영] ") + keys + " -> " + r.Kind + (r.Converted != null ? " '" + r.Converted + "' del=" + r.DisplayedLength : ""));
        }

        static void Check(bool ok, string msg)
        {
            if (!ok) fail++;
            Console.WriteLine((ok ? "  ok   " : "  FAIL ") + msg);
        }

        static int Main()
        {
            Console.OutputEncoding = Encoding.UTF8;
            Console.WriteLine("== 조합 ==");
            Compose("dkssudgktpdy", "안녕하세요");
            Compose("rkatkgkqslek", "감사합니다");
            Compose("ghkdlxld", "화이팅");
            Compose("dkswdk", "앉아");
            Compose("rt", "ㄳ");
            Compose("rtk", "ㄱ사");
            Compose("Tkfkd", "사랑".Replace("사", "싸"));
            Compose("dhkd", "왕");
            Compose("ehfr", "돍");
            Compose("ehfrdl", "돍이");
            Compose("ehfrl", "돌기");
            Compose("hello", "ㅗ디ㅣㅐ");
            Compose("zzz", "ㅋㅋㅋ");
            Compose("rkqt", "값");
            Compose("rkqtdl", "값이");
            Compose("dmlwk", "의자");

            Console.WriteLine("== 2350자 판정 ==");
            Check(Hangul.IsCommonSyllable('가'), "가 = 일반");
            Check(!Hangul.IsCommonSyllable('똠'), "똠 = 비일반");
            Check(!Hangul.IsCommonSyllable('뷁'), "뷁 = 비일반");

            var d = Words.NewDetector();
            Console.WriteLine("== 영문 상태 -> 한글 ==");
            Decide(d, "dkssudgktpdy", false, ConvertKind.ToHangul, "안녕하세요");
            Decide(d, "rkatkgkqslek", false, ConvertKind.ToHangul, "감사합니다");
            Decide(d, "dkssudzzz", false, ConvertKind.ToHangul, "안녕ㅋㅋㅋ");
            Decide(d, "skrk", false, ConvertKind.ToHangul, "나가");
            Decide(d, "Tkfkd", false, ConvertKind.ToHangul, "싸랑");
            Decide(d, "hello", false, ConvertKind.None, null);
            Decide(d, "the", false, ConvertKind.None, null);
            Decide(d, "go", false, ConvertKind.None, null);
            Decide(d, "and", false, ConvertKind.None, null);
            Decide(d, "when", false, ConvertKind.None, null);
            Decide(d, "work", false, ConvertKind.None, null);
            Decide(d, "Seoul", false, ConvertKind.None, null);
            Decide(d, "zzz", false, ConvertKind.None, null);
            Decide(d, "a", false, ConvertKind.None, null);

            Console.WriteLine("== 한글 상태 -> 영문 ==");
            Decide(d, "hello", true, ConvertKind.ToEnglish, "hello");
            Decide(d, "Hello", true, ConvertKind.ToEnglish, "Hello");
            Decide(d, "python", true, ConvertKind.ToEnglish, "python");
            Decide(d, "computer", true, ConvertKind.ToEnglish, "computer");
            Decide(d, "keyboard", true, ConvertKind.ToEnglish, "keyboard");
            Decide(d, "dkssud", true, ConvertKind.None, null);
            Decide(d, "zzz", true, ConvertKind.None, null);
            Decide(d, "bb", true, ConvertKind.None, null);
            Decide(d, "dd", true, ConvertKind.None, null);
            Decide(d, "dkssu", true, ConvertKind.None, null);   // 안녀 (정상)
            Decide(d, "dkssudd", true, ConvertKind.None, null); // 안녕ㅇ (오타)

            Console.WriteLine("== 한 글자 / 한국어 단어 목록 ==");
            Decide(d, "dk", false, ConvertKind.ToHangul, "아");         // 목록에 있는 한 글자
            Decide(d, "sp", false, ConvertKind.ToHangul, "네");
            Decide(d, "dot", false, ConvertKind.None, null);            // 앳: 목록에 없는 한 글자
            Decide(d, "rhkd", false, ConvertKind.ToHangul, "광");
            Decide(d, "EhadidRnd", false, ConvertKind.ToHangul, "똠양꿍"); // 드문 글자(똠)지만 목록에 있음
            Decide(d, "rmfotj", false, ConvertKind.ToHangul, "그래서");

            Console.WriteLine("== 영어 + 조사 (ai가) ==");
            Decide(d, "airk", false, ConvertKind.ToHangul, "ai가");      // 영문 상태: rk 만 '가' 로
            Decide(d, "airk", true, ConvertKind.ToHangul, "ai가");       // 한글 상태: 먀가 → ai가
            var mj = d.Decide(K("airk"), true);
            Check(mj.Mixed && mj.SameMode && mj.Original == "먀가" && mj.DisplayedLength == 2, "[한] airk SameMode/Original/del -> " + mj.SameMode + " " + mj.Original + " " + mj.DisplayedLength);
            var mj2 = d.Decide(K("airk"), false);
            Check(mj2.Mixed && !mj2.SameMode && mj2.Original == "airk" && mj2.DisplayedLength == 4, "[영] airk SameMode/Original/del -> " + mj2.SameMode + " " + mj2.Original + " " + mj2.DisplayedLength);
            Decide(d, "appdmfh", false, ConvertKind.ToHangul, "app으로");
            Decide(d, "pcdptj", false, ConvertKind.ToHangul, "pc에서");
            Decide(d, "apisms", true, ConvertKind.ToHangul, "api는");
            Decide(d, "apidms", true, ConvertKind.ToHangul, "api은");
            Decide(d, "sork", false, ConvertKind.ToHangul, "내가");        // 한국어 단어가 먼저
            Decide(d, "tofh", false, ConvertKind.ToHangul, "새로");
            Decide(d, "gosms", false, ConvertKind.ToHangul, "해는");
            Decide(d, "sork", true, ConvertKind.None, null);               // 한글 상태 내가: 그대로
            Decide(d, "dkdl", false, ConvertKind.ToHangul, "아이");        // 영어 아님 → 통째로
            Decide(d, "gndp", true, ConvertKind.None, null);               // 한글 상태 후에: gn+에 로 안 바꿈
            Decide(d, "dork", true, ConvertKind.None, null);               // 애가
            Decide(d, "didml", true, ConvertKind.None, null);              // 양의
            Decide(d, "thxdp", true, ConvertKind.None, null);              // 솥에
            Decide(d, "gndp", false, ConvertKind.ToHangul, "후에");        // 영문 상태로 친 후에 → 통째로 한글
            Decide(d, "do", true, ConvertKind.None, null);                 // 한 글자 애 는 그대로
            Decide(d, "dmfh", true, ConvertKind.None, null);               // 한글 상태 으로: dm+로 로 안 나눔
            Decide(d, "dmfh", false, ConvertKind.ToHangul, "으로");        // 영문 상태로 친 으로 → 통째로 한글
            Decide(d, "dmdmfh", true, ConvertKind.ToHangul, "dm으로");     // dm 뒤 조사는 그대로 됨
            int josaBad = 0;   // 조사 하나만 친 경우는 어떤 상태든 영어+조사로 나누면 안 됨
            foreach (string j in new[] { "으로", "에는", "보다", "마다", "에서", "으로는", "에선", "이랑", "부터", "까지", "처럼", "한테", "에게" })
                foreach (bool hm in new[] { true, false })
                {
                    var r = d.Decide(K(Hangul.ToKeys(j)), hm);
                    if (r.Mixed) { josaBad++; Console.WriteLine("  나뉨: " + j + " -> " + r.Converted); }
                }
            Check(josaBad == 0, "조사만 친 경우 나누지 않음 (나뉜 것 " + josaBad + "개)");

            Console.WriteLine("== 예외 단어 ==");
            d.Ignore.Add("skrk");
            Decide(d, "skrk", false, ConvertKind.None, null);
            d.SessionIgnore.Add("rkatk");
            Decide(d, "rkatk", false, ConvertKind.None, null);
            Check(Hangul.ToKeys("안녕") == "dkssud", "ToKeys 안녕 -> " + Hangul.ToKeys("안녕"));
            Check(Hangul.ToKeys("값이 왜") == "rkqtdldho", "ToKeys 값이 왜 -> " + Hangul.ToKeys("값이 왜"));
            Check(Hangul.ToKeys("Rock") == "rock", "ToKeys Rock -> " + Hangul.ToKeys("Rock"));
            Check(Hangul.FromKeys("dkssud") == "안녕", "FromKeys dkssud -> " + Hangul.FromKeys("dkssud"));
            // 입력 위치 표시가 끌려가듯 따라가기: 0초면 그대로, 한 번에 넘어가지 않음, 0.15초면 95% 넘게 도착, 프레임 간격과 무관
            Check(!ModeRule.ShouldLearn(0, false, false, 1), "한/영 유지: 버튼에 머물기만 하면 '영'을 기억하지 않음");
            Check(ModeRule.ShouldLearn(0, true, false, 1) && ModeRule.ShouldLearn(0, false, true, 1), "한/영 유지: 글자를 치거나 한/영을 바꾸면 기억");
            Check(ModeRule.ShouldLearn(1, false, false, -1) && !ModeRule.ShouldLearn(-1, true, true, 1), "한/영 유지: 처음엔 그냥 기억, 모르는 상태는 안 기억");
            Check(ModeRule.FromScreen("가 dkssud", "dkssud", "안녕") == 0 && ModeRule.FromScreen("abc 안녕", "dkssud", "안녕") == 1, "화면 글자로 한/영 확인");
            Check(ModeRule.FromScreen(null, "dkssud", "안녕") == -1 && ModeRule.FromScreen("녕", "dkssud", "안녕") == -1 && ModeRule.FromScreen("", "r", "ㄱ") == -1, "화면 글자를 모르면 -1");
            Check(ModeRule.FromScreen("ㅗ디ㅣ", "hello", "ㅗ디ㅣㅐ") == 1, "조합 중인 마지막 글자가 빠져도 한글로 봄");
            Check(CaretMath.Unscaled(27, 26.6, 1.75) && !CaretMath.Unscaled(47, 26.6, 1.75) && CaretMath.Unscaled(27, 26.6, 1.25) && !CaretMath.Unscaled(33, 26.6, 1.25), "옛 WPF 글자 높이로 배율 여부 구분");
            Func<int, int, int, int, string> line = (x0, wd, top, bot) =>   // 13x28 흰 바탕(위아래 여유 4)에 검은 세로선을 그리고 찾음
            {
                var px = new int[13 * 28]; int st, wi;
                for (int i = 0; i < px.Length; i++) px[i] = i % 13 >= x0 && i % 13 < x0 + wd && i / 13 >= top && i / 13 < bot ? 0 : 0xFFFFFF;
                return CaretMath.FindLine(px, 13, 28, 4, 6, out st, out wi) ? st + "/" + wi : "-";
            };
            Check(line(7, 1, 4, 24) == "7/1" && line(6, 2, 4, 24) == "6/2" && line(5, 1, 4, 24) == "5/1", "캐럿 선을 픽셀로 찾음");
            Check(line(6, 1, 6, 18) == "-" && line(5, 1, 0, 28) == "-" && line(3, 1, 4, 24) == "-", "글자 획·테두리·먼 선은 캐럿으로 안 봄");
            foreach (string w in new[] { "audit", "dial", "spent", "width", "turkey", "Antivirus", "tornado" })
                Check(d.Decide(K(w), false).Kind == ConvertKind.None, "영문으로 친 영어는 그대로: " + w);
            foreach (string w in new[] { "togo", "goth", "dory" })
                Check(d.Decide(K(w), false).Kind == ConvertKind.ToHangul, "한국어와 키가 같은 드문 영어는 한글로: " + w);
            string scr = "rk 나 ";
            Check(ModeRule.TakeEnd(ref scr, "sk ", "나 ") == 1 && ModeRule.TakeEnd(ref scr, "rk ", "가 ") == 0 && scr == "" && ModeRule.TakeEnd(ref scr, "a", "ㅁ") == -1, "앞 단어들의 한/영을 화면 글자로 확인");
            Decide(d, "cuTek", true, ConvertKind.None, null);             // 쳤다 (cuT다 로 바뀌던 문제)
            Decide(d, "cuTek", false, ConvertKind.ToHangul, "쳤다");
            Decide(d, "goTdmf", true, ConvertKind.None, null);            // 했을
            Decide(d, "AIrk", true, ConvertKind.ToHangul, "AI가");        // 대문자 약자·첫 글자 대문자는 그대로 나눔
            Decide(d, "if", true, ConvertKind.ToEnglish, "if");
            Decide(d, "was", true, ConvertKind.ToEnglish, "was");
            Check(ForceWord.Target("dot") == "앳" && ForceWord.Target("Dot") == "앳", "항상 바꿀: dot 을 적으면 앳으로 바뀜");
            Check(ForceWord.Target("go") == "해" && ForceWord.Target("앳") == "dot", "항상 바꿀: go→해, 앳→dot");
            Check(ForceWord.Target("") == "" && ForceWord.Target("a1") == "", "항상 바꿀: 빈칸·숫자는 거절");
            Check(CaretMath.Refine(new Rectangle(488, 154, 1, 28), new Rectangle(489, 152, 1, 30)).X == 489, "Refine: 엇갈리면 큰 쪽 (UIA)");
            Check(CaretMath.Refine(new Rectangle(4653, 848, 1, 20), new Rectangle(4652, 847, 1, 21)).X == 4653, "Refine: 엇갈리면 큰 쪽 (MSAA)");
            Check(CaretMath.Refine(new Rectangle(488, 154, 1, 28), new Rectangle(600, 152, 1, 30)).X == 488, "Refine: 먼 UIA 값은 무시");
            Check(CaretMath.Stretch(new Rectangle(13, 1, 1, 28), new Point(4415, 100), 1.25) == Rectangle.FromLTRB(4431, 101, 4433, 137), "Stretch: 늘려 그린 창");
            Check(CaretMath.Stretch(new Rectangle(13, 1, 1, 28), new Point(4415, 100), 1) == new Rectangle(4428, 101, 1, 28), "Stretch: 비율 1이면 그대로");
            Check(CaretMath.RangeX(4610, 4612, true) == 4610 && CaretMath.RangeX(1241, 1244, true) == 1241, "RangeX: 빈 칸은 네모 왼쪽 끝");
            Check(CaretMath.RangeX(1264, 1289, false) == 1289 && CaretMath.RangeX(488, 489, false) == 488, "RangeX: 글자는 오른쪽 끝");
            Check(CaretMath.Refine(new Rectangle(488, 154, 1, 28), null).X == 488, "Refine: UIA 없으면 MSAA");
            Check(CaretMath.Ease(0, 100, 0, 0.045) == 0, "Ease dt=0 -> 안 움직임");
            float e1 = CaretMath.Ease(0, 100, 0.016, 0.045), e2 = CaretMath.Ease(CaretMath.Ease(0, 100, 0.008, 0.045), 100, 0.008, 0.045), e3 = CaretMath.Ease(0, 100, 0.15, 0.045);
            Check(e1 > 0 && e1 < 100 && Math.Abs(e1 - e2) < 0.01f && e3 > 95 && e3 < 100, "Ease " + e1 + " " + e2 + " " + e3);

            Console.WriteLine("== Shift 를 잘못 누른 경우 ==");
            Decide(d, "QLdir", false, ConvertKind.ToHangul, "삐약");    // L 에 Shift: ㅣ 는 그대로
            Decide(d, "DKssud", false, ConvertKind.ToHangul, "안녕");
            Decide(d, "Hello", false, ConvertKind.None, null);          // 대문자로 시작하는 영어 단어는 그대로
            Decide(d, "Then", false, ConvertKind.None, null);

            Console.WriteLine("== 지금 바로 변환 (판단 없이 반대로) ==");
            var f1 = d.Flip(K("ipad"), true);       // 한글 상태에서 치면 ㅑㅔㅁㅇ → 영어 목록에 없어도 ipad
            Check(f1 != null && f1.Converted == "ipad" && f1.DisplayedLength == 4, "Flip [한] ipad -> " + (f1 == null ? "null" : f1.Converted + " del=" + f1.DisplayedLength));
            var f2 = d.Flip(K("go"), false);        // 영문 상태 go → 해 (원래는 영어 단어라 안 바뀜)
            Check(f2 != null && f2.Converted == "해" && f2.DisplayedLength == 2, "Flip [영] go -> " + (f2 == null ? "null" : f2.Converted + " del=" + f2.DisplayedLength));
            var f3 = d.Flip(K("dkssud"), true);     // 한글 상태 안녕 → dkssud
            Check(f3 != null && f3.Converted == "dkssud" && f3.DisplayedLength == 2, "Flip [한] 안녕 -> " + (f3 == null ? "null" : f3.Converted + " del=" + f3.DisplayedLength));

            Console.WriteLine("== 판단 민감도 ==");
            var lv = Words.NewDetector();
            lv.Level = 0;
            Decide(lv, "sp", false, ConvertKind.None, null);           // 신중: 한 글자는 안 바꿈
            Decide(lv, "dkssud", false, ConvertKind.ToHangul, "안녕");
            Decide(lv, "kotlinx", true, ConvertKind.None, null);        // 신중: 사전에 없으면 안 바꿈
            Decide(lv, "hello", true, ConvertKind.ToEnglish, "hello");
            lv.Level = 2;
            Decide(lv, "dot", false, ConvertKind.ToHangul, "앳");       // 적극: 목록에 없는 한 글자도
            Decide(lv, "zip", true, ConvertKind.ToEnglish, "zip");      // (사전 단어)
            Decide(lv, "kotlinx", true, ConvertKind.ToEnglish, "kotlinx");

            Console.WriteLine("== 앞 단어 다시 검사 ==");
            Console.WriteLine("== 영어 비속어·채팅 단어 (한글이 멀쩡하게 조합돼도 안 바꿈) ==");
            Decide(d, "fuck", false, ConvertKind.None, null);    // 려차
            Decide(d, "dick", false, ConvertKind.None, null);    // 야차
            Decide(d, "sucks", false, ConvertKind.None, null);   // 녀찬
            Decide(d, "gosh", false, ConvertKind.None, null);
            Decide(d, "rkwk", false, ConvertKind.ToHangul, "가자");

            Console.WriteLine("== 한글 상태: 쌍자음 뒤 Shift 를 덜 뗀 오타(떄 뺴 썌 쨰)는 영어로 안 바꿈 ==");
            Check(Hangul.Join(Hangul.Compose(K("EO"))) == "떄", "Shift 를 누른 채 E, O 는 떄");
            Decide(d, "EOans", true, ConvertKind.None, null);    // 떄문 (전에는 eoans 로 바뀜)
            Decide(d, "TO", true, ConvertKind.None, null);       // 썌 (전에는 영어 단어 to 로 바뀜)
            Decide(d, "QOrh", true, ConvertKind.None, null);     // 뺴고
            Decide(d, "WOfu", true, ConvertKind.None, null);     // 쨰려
            Decide(d, "ROsms", true, ConvertKind.None, null);    // 꺠는
            Decide(d, "TPdy", true, ConvertKind.None, null);     // 쎼요
            Check(!d.LooksEnglishInContext(K("TO")), "앞 단어 다시 검사도 썌 는 영어로 안 봄");
            Decide(d, "hello", true, ConvertKind.ToEnglish, "hello");   // 평소 영어는 그대로 바뀜
            Decide(d, "SO", true, ConvertKind.ToEnglish, "SO");         // 냬: ㄴ 은 쌍자음이 아니라 해당 없음 → 영어 so

            Console.WriteLine("== 영어 모음 없는 사전 단어 / 채팅 글자 / 한 글자 ==");
            Decide(d, "html", true, ConvertKind.ToEnglish, "html");   // ㅗ싀
            Decide(d, "btw", true, ConvertKind.ToEnglish, "btw");     // ㅠㅅㅈ
            Decide(d, "https", true, ConvertKind.ToEnglish, "https");
            Decide(d, "gg", true, ConvertKind.None, null);            // ㅎㅎ (자음 놀이)
            Decide(d, "bb", true, ConvertKind.None, null);            // ㅠㅠ
            Decide(d, "thx", true, ConvertKind.None, null);           // 솥 (멀쩡한 한글)
            Decide(d, "ehlT", true, ConvertKind.None, null);          // 됬 (채팅에서 흔한 글자)
            Decide(d, "ehfr", true, ConvertKind.None, null);          // 돍 (완성된 한 글자는 사전 단어만)
            Decide(d, "act", true, ConvertKind.ToEnglish, "act");     // ㅁㅊㅅ (a, e 는 두벌식 자음 키)

            Console.WriteLine("== 앞 단어 다시 검사 (계속) ==");
            Check(d.LooksKoreanInContext(K("rk")), "rk(가) 는 뒤 단어가 한글이면 한글");
            Check(d.LooksKoreanInContext(K("go")), "go(해) 는 한국어 단어이기도 해서 뒤 단어가 한글이면 한글 (go qhk → 해 봐)");
            Check(!d.LooksKoreanInContext(K("the")), "the 는 한국어 단어가 아니라 그대로");
            Check(d.LooksEnglishInContext(K("is")), "ㅑㄴ(is) 는 뒤 단어가 영어면 영어");
            Check(d.LooksEnglishInContext(K("to")), "새(to) 는 영어 단어이기도 해서 뒤 단어가 영어면 영어 (go to school)");
            Check(!d.LooksEnglishInContext(K("dkssud")), "안녕 은 그대로");

            Console.WriteLine("== 선택한 글 변환 ==");
            bool th;
            string c1 = Hangul.ConvertText("dkssudgktpdy, Rkrk 123!", out th);
            Check(c1 == "안녕하세요, 까가 123!" && th, "ConvertText 영→한: " + c1);
            string c2 = Hangul.ConvertText("ㅗ디ㅣㅐ 쑈ㅐ43", out th);
            Check(c2 == "hello Tyo43" && !th, "ConvertText 한→영: " + c2);

            Console.WriteLine("== 긴 단어 / 드문 글자 ==");
            Decide(d, "whgdmsgkfnehlTdjdy", false, ConvertKind.ToHangul, "좋은하루됬어요");          // 됬 (흔한 맞춤법 실수)
            Decide(d, "dlrjtdmsdkwnrlsrkfldjwkddmfdlfdmsrjtdlek", false, ConvertKind.ToHangul, "이것은아주긴가리어장을일은것이다");
            Check(Hangul.LastSyllableStart(K("rksk")) == 2, "LastSyllableStart rksk(가나) = 2");
            Check(Hangul.LastSyllableStart(K("dkss")) == 3, "LastSyllableStart dkss(안ㄴ) = 3");
            Check(Hangul.Join(Hangul.Compose(K("dksk"), new[] { 0, 3 })) == "안ㅏ", "조각 조합: 안 + ㅏ (Backspace 뒤 확정된 글자는 안 합쳐짐)");
            var fs = d.Flip(K("dksk"), true, new[] { 0, 3 });
            Check(fs != null && fs.DisplayedLength == 2, "조각이 있으면 지울 글자 수도 화면 기준 (2글자)");

            Console.WriteLine("== 항상 바꿀 단어 ==");
            Decide(d, "go", false, ConvertKind.None, null);         // 원래는 영어 단어라 안 바뀜
            d.ForceHangul.Add("go");
            Decide(d, "go", false, ConvertKind.ToHangul, "해");    // '해' 를 넣으면 바뀜
            Decide(d, "go", true, ConvertKind.None, null);          // 한글 상태 '해' 는 그대로
            Decide(d, "dot", true, ConvertKind.None, null);         // 앳: 정상 글자라 원래는 안 바뀜
            d.ForceEnglish.Add("dot");
            Decide(d, "dot", true, ConvertKind.ToEnglish, "dot");  // 'dot' 을 넣으면 바뀜
            d.Ignore.Add("dot");
            Decide(d, "dot", true, ConvertKind.None, null);         // 예외가 우선

            Console.WriteLine("== 영어 활용형 (girls → 햐긴 이던 문제) ==");
            foreach (int lvl in new[] { 0, 1, 2 })
            {
                var dl = Words.NewDetector(); dl.Level = lvl;
                foreach (string w in new[] { "girls", "Girls", "boys", "games", "played", "playing", "making", "cities", "stopped", "running", "airing", "streaming", "faster", "quickly" })
                    Decide(dl, w, false, ConvertKind.None, null);
                Decide(dl, "dkssudgktpdy", false, ConvertKind.ToHangul, "안녕하세요");   // 한국어는 그대로 바뀜
                Decide(dl, "dkssudzz", false, ConvertKind.ToHangul, "안녕ㅋㅋ");        // 같은 자모 반복은 웃음
                Decide(dl, "elvrl", true, ConvertKind.None, null);                       // 딮기 → elvrl 이던 문제
                Decide(dl, "fhfcotm", true, ConvertKind.None, null);                     // 롤챔스
                Decide(dl, "elvmffjtmrldk", true, ConvertKind.None, null);               // 디플러스기아
            }
            Decide(d, "elvrl", false, ConvertKind.ToHangul, "딮기");     // 영문 상태로 잘못 친 딮기는 바로잡음 (단어장)
            Decide(d, "dplus", false, ConvertKind.None, null);          // 영문 표기는 영어로 둠
            Decide(d, "Dplus", false, ConvertKind.None, null);
            Decide(d, "KIA", false, ConvertKind.None, null);
            Decide(d, "faker", true, ConvertKind.ToEnglish, "faker");   // 한글 상태로 친 선수 이름 → 영어
            Check(d.IsEnglishWord("girls") && d.IsEnglishWord("cities") && !d.IsEnglishWord("elvrl") && !d.IsEnglishWord("gksms"), "IsEnglishWord 활용형");

            Console.WriteLine("== 창/입력칸을 옮겨도 한/영 유지 ==");
            Check(ModeRule.ShouldRestore(true, true, true, false, 1, 0), "다른 창으로 옮겼더니 영문 → 한글로 맞춤");
            Check(ModeRule.ShouldRestore(true, false, true, false, 1, 0), "옮긴 직후 창이 스스로 영문으로 되돌림 → 다시 한글로 (이전에는 이걸 사용자가 바꾼 걸로 기억)");
            Check(!ModeRule.ShouldRestore(true, false, false, false, 1, 0), "옮긴 지 오래 지나 같은 칸에서 바뀐 건 그대로 둠");
            Check(!ModeRule.ShouldRestore(true, false, true, true, 1, 0), "사용자가 한/영 키로 바꾸면 그대로 둠");
            Check(!ModeRule.ShouldRestore(true, true, true, false, 1, -1), "한/영을 알 수 없는 창(UWP 등)은 건드리지 않음");
            Check(!ModeRule.ShouldRestore(false, true, true, false, 1, 0), "설정이 꺼져 있으면 안 맞춤");

            Console.WriteLine("== 커뮤니티 단어장 검사 ==");
            int clash = 0;
            var enOnly = new HashSet<string>(Words.English(), StringComparer.OrdinalIgnoreCase);
            foreach (string w in Words.Community(true))
            {
                bool tt; string keys = Hangul.ConvertText(w, out tt).ToLowerInvariant();
                if (enOnly.Contains(keys)) { clash++; Console.WriteLine("  영어 단어와 겹침: " + w + " = " + keys); }
            }
            Check(clash == 0, "단어장 표기의 자판 키가 영어 단어와 겹치지 않음 (" + Words.Community(true).Count + "개)");

            Console.WriteLine("== 한국어를 치는 중에는 영어로 보지 않음 (빈ㄷ → qlse 이던 문제) ==");
            foreach (int lvl in new[] { 0, 1, 2 })
            {
                var dt = Words.NewDetector(); dt.Level = lvl;
                foreach (string w in new[] { "빈ㄷ", "했ㅇ", "했ㄴ", "영ㅇ", "당ㅅ", "정ㅁ", "괜ㅊ", "약ㅇ", "행ㅇ", "여깄ㅇ" })
                { bool u; Decide(dt, Hangul.ConvertText(w, out u), true, ConvertKind.None, null); }
                foreach (string w in new[] { "hello", "today", "with", "soda", "alex", "stopped", "used", "week", "daddy" }) Decide(dt, w, true, ConvertKind.ToEnglish, w);
            }
            Check(Detector.AllShift(K("SNS")) && !Detector.AllShift(K("Sns")) && !Detector.AllShift(K("S")), "미리보기: 전부 Shift 로 친 말(SNS)은 한국어를 치는 중으로 안 봄");
            Check(Detector.MaybeTypingKorean(K("glad"), null) && Detector.MaybeTypingKorean(K("and"), null) && !Detector.MaybeTypingKorean(K("hello"), null), "미리보기: 힘ㅇ·뭉 은 치는 중으로 보고 숨김, hello 는 보임");
            Check(Detector.MaybeTypingKorean(K("dksk"), new[] { 0, 3 }) == false && Detector.MaybeTypingKorean(K("dkse"), new[] { 0, 3 }), "미리보기: 확정된 조각이 있어도 판단");

            Console.WriteLine("== 멀쩡한 한국어를 영어+조사로 나누지 않음 ==");
            foreach (string w in new[] { "소문이", "소문은", "애송이", "소견이", "해준다", "쏟는", "쏟고", "흐를", "재간이", "랙", "노모", "교무", "랙이" })
            { bool u; Decide(d, Hangul.ConvertText(w, out u), true, ConvertKind.None, null); }
            Decide(d, "Reactsms", true, ConvertKind.ToHangul, "React는");
            foreach (string w in new[] { "수", "넌", "가", "두", "중", "지" }) Decide(d, Hangul.ToKeys(w), false, ConvertKind.ToHangul, w);
            int sureBad = 0;
            foreach (string w in Words.SureEnglish()) if (!d.IsEnglishWord(w) || d.Korean.Contains(Hangul.FromKeys(w))) { sureBad++; Console.WriteLine("  확실한 영어 목록 오류: " + w); }
            Check(sureBad == 0, "확실한 영어 목록이 영어 단어장에 있고 한국어 단어장과 안 겹침 (" + Words.SureEnglish().Length + "개)");

            Console.WriteLine("== rap snich → ㄱ메 누ㅑ초 로 남던 문제 (v1.4.3) ==");
            foreach (string w in new[] { "rap", "snich", "snitch", "british", "smith", "kotlinx", "vietnam" }) Decide(d, w, true, ConvertKind.ToEnglish, w);
            foreach (string w in new[] { "reddy", "brody", "dna", "siri", "shanti", "ann", "ron", "rap", "snich" }) Decide(d, w, false, ConvertKind.None, null);
            foreach (string w in new[] { "의", "인", "친", "님", "최", "컵" }) Decide(d, Hangul.ToKeys(w), false, ConvertKind.ToHangul, w);
            foreach (string w in new[] { "믿고", "믿을", "묻는", "해주고", "내주고", "애교", "그래ㅛㅇ", "말이ㅑㅇ", "사ㅏㄻ이", "너ㅜㅁ", "안ㅕㅇ", "네ㅔ" })
            { bool u; Decide(d, Hangul.ConvertText(w, out u), true, ConvertKind.None, null); }
            foreach (string w in new[] { "ㅁㅊ", "ㅎㄷㄷ", "ㄷㄷ", "ㄹㅇ", "ㅇㅈ", "ㄱㅅ", "ㅈㅅ", "ㅊㅊ", "ㄴㄴ", "ㅇㅋ", "ㅁㅊㄴ", "ㅇㄱㄹㅇ", "ㅅㄱ", "ㄱㄷ" })
            {
                bool u; var k = K(Hangul.ConvertText(w, out u));
                Check(d.Decide(k, true).Kind == ConvertKind.None && !d.LooksEnglishInContext(k), "초성 채팅은 뒤 단어가 영어여도 그대로: " + w);
            }

            Console.WriteLine("== 앞 문맥 / 대문자 단서 ==");
            var dc = Words.NewDetector();   // 위에서 넣은 예외 단어가 없는 새 판정기
            Func<string, bool, int> ctx = (s, kb) => { var p = new List<List<Stroke>>(); foreach (string w in s.Split(' ')) p.Add(K(w)); return dc.ContextCount(p, ConvertKind.ToEnglish, kb); };
            Check(ctx("rhdqn go", false) == 0 && ctx("go", true) == 0, "공부 해 + 영어: 해 는 그대로");
            Check(ctx("so", false) == 0 && ctx("wp", false) == 0 && ctx("So", false) == 1, "내/제 + 영어: 그대로, So 는 영어");
            Check(ctx("go to", false) == 2 && ctx("rhdqn is to", false) == 2, "go to + 영어, 공부 is to + 영어: 영어로");
            foreach (string w in new[] { "Ziri", "So", "Go", "Shawi" }) { Decide(dc, w, true, ConvertKind.ToEnglish, w); Decide(dc, w, false, ConvertKind.None, null); }
            foreach (string w in new[] { "Dkssud", "Skrk", "Gksrnr" }) Decide(dc, w, false, ConvertKind.ToHangul, Hangul.FromKeys(w));
            foreach (string w in new[] { "리마는", "무민은" }) Decide(dc, Hangul.ToKeys(w), true, ConvertKind.None, null);

            Console.WriteLine("== Shift 를 눌러도 한글이 그대로인 키를 Shift 로 친 경우 (v1.5.0) ==");
            foreach (string w in new[] { "GitHub", "DirectX", "AirPods", "NASA", "FIFA", "KBS", "MBC", "LG", "SK", "GDP", "LTE" }) { Decide(dc, w, true, ConvertKind.ToEnglish, w); Decide(dc, w, false, ConvertKind.None, null); }
            // 쌍자음 앞뒤나 단어 끝에 묻은 Shift, 자모 놀이는 한국어로 둠: 떄문 따라 아빠 있다 얘기 / 뭐야? 나? / ㅇㅇ ㅋㅋㅠㅠ ㅁㅊ
            foreach (string w in new[] { "EOans", "EKfk", "EHdks", "dKQk", "dLTek", "DOrl", "anjdI", "sK", "gO", "TO", "DD", "ZZBB", "BB", "AC", "ZZZ", "BMB" }) Decide(dc, w, true, ConvertKind.None, null);
            foreach (string w in new[] { "EKfk", "dKQk", "dLTek", "DKssud", "anjdI" }) Decide(dc, w, false, ConvertKind.ToHangul, Hangul.Join(Hangul.Compose(K(w))));

            Console.WriteLine("== 영어 줄임말 (don't) ==");
            Func<string, Decision> sf = s => { string[] p = s.Split('\''); return dc.Contraction(K(p[0]), null, K(p[1]), null); };
            foreach (string w in new[] { "don't", "Don't", "can't", "won't", "didn't", "isn't", "I'm", "it's", "let's", "I'll", "we're", "you've", "he'd", "that's", "John's", "y'all", "o'clock" })
            { var r = sf(w); Check(r != null && r.Converted == w, "줄임말: " + w + " <- " + (r == null ? "null" : r.Original + " del=" + r.DisplayedLength)); }
            Check(sf("don't").Original == "애ㅜ'ㅅ" && sf("don't").DisplayedLength == 4, "애ㅜ'ㅅ → don't: 지울 글자 4개");
            foreach (string w in new[] { "dkssud'dms", "sork'fk", "dkssud's", "go'dy", "don'dms", "rk't", "zz'zz" }) Check(sf(w) == null, "줄임말 아님: " + w);

            Console.WriteLine("== 한국어 채팅·늘여 쓰기 (v1.5.0) ==");
            string[] chat = { "sorkzzz", "내가ㅋㅋㅋ", "zzzsork", "ㅋㅋㅋ내가", "sorkgg", "내가ㅎㅎ", "bbdho", "ㅠㅠ왜", "gkbbb", "하ㅠㅠㅠ", "wlsWkkkk", "진짜ㅏㅏㅏ", "dkssudzz", "안녕ㅋㅋ", "whggg", "좋ㅎㅎ", "gggody", "ㅎㅎ해요", "zzzz", "ㅋㅋㅋㅋ", "bbb", "ㅠㅠㅠ", "wOrk", "쟤가" };
            for (int i = 0; i < chat.Length; i += 2) { Decide(dc, chat[i], false, ConvertKind.ToHangul, chat[i + 1]); Decide(dc, chat[i], true, ConvertKind.None, null); }
            foreach (string w in new[] { "ㅠㅠ모두", "좀ㅎㅎ", "ㅎㅎ제가" }) { bool u; Decide(dc, Hangul.ConvertText(w, out u), true, ConvertKind.None, null); }
            foreach (string w in new[] { "zzz", "gg", "egg", "jazz", "buzz", "sooo", "tooo", "whennn", "yesss", "noooo", "hellooo", "Ann", "ahhhh" }) Decide(dc, w, false, ConvertKind.None, null);
            foreach (string w in new[] { "yesss", "noooo", "hellooo", "pleaseee", "jazz" }) Decide(dc, w, true, ConvertKind.ToEnglish, w);
            foreach (string w in new[] { "ㅠㅠ모두", "좀ㅎㅎ", "진짜ㅏㅏㅏ", "내가ㅋㅋㅋ" }) { bool u; Check(!dc.LooksEnglishInContext(K(Hangul.ConvertText(w, out u))), "뒤 단어가 영어여도 그대로: " + w); }
            Check(dc.LooksKoreanInContext(K("zzz")) && dc.LooksKoreanInContext(K("bb")) && !dc.LooksKoreanInContext(K("gg")), "ㅋㅋㅋ 는 뒤 단어가 한글이면 한글, gg 는 그대로");

            Console.WriteLine("== 약자+한글, 서수, 앞말 (v1.5.0) ==");
            foreach (string[] w in new[] { new[] { "SNSrk", "SNS가" }, new[] { "TVfmf", "TV를" }, new[] { "ADHDwmdtkddmf", "ADHD증상을" }, new[] { "PCqkd", "PC방" }, new[] { "Kvkqdmf", "K팝을" }, new[] { "Adhk", "A와" },
                                           new[] { "Tomdms", "Tom은" }, new[] { "Maryrk", "Mary가" }, new[] { "iPhonedms", "iPhone은" }, new[] { "GitHubdp", "GitHub에" } })
                foreach (bool h in new[] { false, true }) Decide(dc, w[0], h, ConvertKind.ToHangul, w[1]);
            foreach (string w in new[] { "TV", "CSS", "css", "wtf", "vs", "npx", "The", "Ziri" }) { Decide(dc, w, true, ConvertKind.ToEnglish, w); Decide(dc, w, false, ConvertKind.None, null); }
            foreach (string w in new[] { "THEdkwu", "EKfk", "cuTek", "goTdmf", "Thesms" }) Check(dc.Decide(K(w), true).Kind == ConvertKind.None, "한국어 그대로: " + w);
            foreach (string w in new[] { "burek", "scaredy" }) Check(!(dc.Decide(K(w), false).Converted ?? "").StartsWith("Halt도") && !(dc.Decide(K(w), false).Converted ?? "").StartsWith("bur다"), "조사로 안 나눔: " + w);
            Check(dc.DecideAfter(null, true, K("th"), false).Kind == ConvertKind.None && dc.DecideAfter(null, true, K("th"), true).Converted == "th", "29th 는 29소 가 아님");
            Check(dc.DecideAfter(null, false, K("th"), false).Converted == "소", "숫자 뒤가 아니면 소");
            Check(dc.DecideAfter(K("cap"), false, K("gown"), false).Kind == ConvertKind.None && dc.DecideAfter(null, false, K("gown"), false).Converted == "해주", "영어 단어 뒤의 gown 은 그대로");
            Check(dc.LooksKoreanInContext(K("dd")) && dc.LooksKoreanInContext(K("rt")) && !dc.LooksKoreanInContext(K("tv")), "ㅇㅇ 알겠어: 뒤 단어가 한글이면 한글");

            Console.WriteLine("== 영어 + 하다·조사·낱말 (v1.5.0) ==");
            foreach (string w in new[] { "commit했어", "update하고", "test해봐", "merge됐는데", "import시켜줘", "api들", "github지만", "server니까", "pdf파일", "sns계정", "for문", "ui버튼", "x축", "dna검사" })
            {
                bool u; string en = System.Text.RegularExpressions.Regex.Match(w, "^[a-z]+").Value, k = en + Hangul.ConvertText(w.Substring(en.Length), out u);
                foreach (bool h in new[] { false, true }) Decide(dc, k, h, ConvertKind.ToHangul, w);
            }
            foreach (string w in new[] { "works", "goals", "towns", "texans", "ringo", "fargo", "longo", "django" }) Decide(dc, w, false, ConvertKind.None, null);

            Console.WriteLine("== 숫자 + 단위 (v1.5.0) ==");
            Func<string, bool, string> num = (k, h) => { var r = dc.DecideAfter(null, true, K(k), h); return r.Kind == ConvertKind.None ? "그대로" : r.Converted; };
            foreach (string w in new[] { "gb", "fps", "kg", "cm", "px", "mb" }) Check(num(w, true) == w && num(w, false) == "그대로", "16" + w + " → " + num(w, true) + " / " + num(w, false));
            Check(num("gbfh", true) == "gb로" && num("gbfh", false) == "gb로", "16gb로");
            Check(num("cmd", false) == "층" && num("cmddp", false) == "층에" && num("vo", false) == "패" && num("cmd", true) == "그대로", "3층, 3층에, 2패");
            Check(num("dnjf", false) == "월" && num("rodnjf", true) == "그대로", "3월, 3개월");

            Console.WriteLine("== 약어·짧은 말·표정 (v1.5.0) ==");
            foreach (string w in new[] { "bgm", "apk", "smtp", "gpt", "ai", "end", "CSV", "NFL" }) { if (w != "bgm") Decide(dc, w, true, ConvertKind.ToEnglish, w); Decide(dc, w, false, ConvertKind.None, null); }
            Decide(dc, "BGM", true, ConvertKind.ToEnglish, "BGM");
            foreach (string w in new[] { "해ㅠ", "내ㅜ", "개ㅡ", "ㅇㅁㅇ", "ㅜㅁㅜ", "ㅈㅁㄴ", "ㄴ내", "ㅊㄴㅍ", "재가", "신", "눈" }) { bool u; string k = Hangul.ConvertText(w, out u); if (w != "ㅈㅁㄴ") Decide(dc, k, true, ConvertKind.None, null); }
            foreach (string w in new[] { "뭔", "뭘", "평", "봇", "팁", "넷" }) Decide(dc, Hangul.ToKeys(w), false, ConvertKind.ToHangul, w);
            var koSet = new HashSet<string>(); foreach (string w in Words.Korean()) koSet.Add(Hangul.ToKeys(w).ToLowerInvariant());
            foreach (string entry in Words.Acronyms()) if (entry[0] != '-') { string a = entry.TrimStart('+'); Check(char.IsUpper(a[0]) || a == "dna" || !koSet.Contains(a), "약어와 한국어 단어장이 겹침: " + a); }

            Console.WriteLine("== 명령어 창 (v1.5.0) ==");
            var dterm = Words.NewDetector();
            Decide(dterm, "cls", false, ConvertKind.ToHangul, "친");
            dterm.Terminal = true;
            foreach (string w in new[] { "cls", "rm", "cp", "dir", "sudo" }) { Decide(dterm, w, false, ConvertKind.None, null); Check(!dterm.LooksKoreanInContext(K(w)), "뒤 단어가 한글이어도 그대로: " + w); }
            Decide(dterm, "dkssud", false, ConvertKind.ToHangul, "안녕");
            Check(Detector.IsTerminal("ConsoleWindowClass") && Detector.IsTerminal("CASCADIA_HOSTING_WINDOW_CLASS") && !Detector.IsTerminal("Notepad"), "명령어 창 알아보기");

            Console.WriteLine("== 섞인 글 선택 변환 (v1.5.0) ==");
            foreach (string[] w in new[] { new[] { "스크린tit을", "스크린샷을" }, new[] { "dkssud 하세요", "안녕 하세요" }, new[] { "이건 xptmxm 입니다", "이건 테스트 입니다" }, new[] { "github에 dhffla", "github에 올림" },
                                           new[] { "dkssud", "안녕" }, new[] { "안녕", "dkssud" }, new[] { "용량 16gb dlqslek", "용량 16gb 입니다" }, new[] { "123 !?", "123 !?" } })
            { bool toHan; string got = dc.ConvertSelection(w[0], out toHan); Check(got == w[1], "선택 변환: " + w[0] + " → " + got + " (기대 " + w[1] + ")"); }

            Console.WriteLine("== 문장 흐름 (v1.5.0) ==");
            Func<string, bool, int, string> fl = (k, h, n) => { var r = dc.InFlow(dc.Decide(K(k), h), K(k), h, n); return r.Kind == ConvertKind.None ? "그대로" : r.Converted; };
            foreach (string w in new[] { "fo", "th", "rhe", "Seh" }) Check(fl(w, false, 0) != "그대로" && fl(w, false, 2) == "그대로", "영어를 치던 중의 오타: " + w + " (처음이면 " + fl(w, false, 0) + ")");
            foreach (string w in new[] { "안녕", "네", "왜", "내가", "나도", "있는", "듣고", "좋아", "떡볶이", "메롱", "했어", "감사합니다", "ㅋㅋㅋㅋ", "ㅠㅠㅠ", "내가ㅋㅋㅋ", "C를" })
            { bool u; string k = w == "C를" ? "Cfmf" : Hangul.ConvertText(w, out u); Check(fl(k, false, 3) == w, "영어 세 단어 뒤에도 한글로: " + w + " → " + fl(k, false, 3)); }
            Check(fl("dht", false, 1) == "옷" && fl("dht", false, 2) == "그대로", "한 글자 낱말은 영어가 길게 이어질수록 까다롭게: 옷");
            Check(fl("mrsms", true, 0) == "mr는" && fl("mrsms", true, -1) == "그대로" && fl("tvfmf", true, -1) == "tv를" && fl("cdfmf", true, -3) == "cd를", "한국어를 치던 중의 ㅡㄱ는 은 그대로, tv를·cd를 은 바꿈");
            foreach (string w in new[] { "hello", "yesss", "KBS", "github", "snich" }) Check(fl(w, true, -5) == w, "한국어를 치던 중에도 영어로: " + w);
            Check(dc.LanguageOf(K("want"), false) == 1 && dc.LanguageOf(K("to"), false) == 0 && dc.LanguageOf(K("thsi"), false) == 0 && dc.LanguageOf(K("dkssud"), true) == -1 && dc.LanguageOf(K("mr"), true) == 0, "안 바뀐 단어의 언어");
            Check(Detector.NextFlow(2, 1) == 3 && Detector.NextFlow(2, -1) == -1 && Detector.NextFlow(-2, 1) == 1 && Detector.NextFlow(-2, 0) == -2, "흐름 세기");
            Func<string, int[], int> back = (s, n) => { var p = new List<List<Stroke>>(); foreach (string w in s.Split(' ')) p.Add(K(w)); return dc.ContextCount(p, ConvertKind.ToHangul, false, n); };
            Check(back("to", new[] { 2 }) == 0 && back("to", new[] { 0 }) == 1 && back("so", new[] { 2 }) == 1 && back("to rk", new[] { 2, 2 }) == 1 && back("rk sms", new[] { 0, 0 }) == 2, "I want to 안녕 의 to 는 그대로, 내·가 는 바꿈");
            var dag = Words.NewDetector(); dag.Level = 2;
            Check(dag.InFlow(dag.Decide(K("fo"), false), K("fo"), false, 3).Converted == "래", "적극은 흐름을 안 봄");

            Console.WriteLine("== 한국어에 섞어 쓰는 영어 (v1.5.0) ==");
            foreach (string[] w in new[] { new[] { "cg", "cg" }, new[] { "CG", "CG" }, new[] { "tv", "tv" }, new[] { "gta", "gta" }, new[] { "dvd", "dvd" }, new[] { "cgrk", "cg가" }, new[] { "CGrk", "CG가" }, new[] { "sfdudghk", "sf영화" },
                                           new[] { "cgEoansdp", "cg때문에" }, new[] { "SFdudghk", "SF영화" }, new[] { "TVvks", "TV판" }, new[] { "EBSdptj", "EBS에서" }, new[] { "PSfh", "PS로" }, new[] { "AOS", "AOS" }, new[] { "asfmf", "as를" }, new[] { "mtkdlwm", "m사이즈" }, new[] { "brmqdudghk", "b급영화" } })
                Check(fl(w[0], true, -2) == w[1], "한국어를 치던 중의 영어: " + w[1] + " → " + fl(w[0], true, -2));
            // 한국어 오타·표정과 겹치는 것은 그대로: 네가(ㅔㄴ가) 오전(ㅗㅇ전) 싶어(ㅅㅍ어) ㅊㅊ ㅡㅠ 듄 티 팽 맨
            foreach (string w in new[] { "psrk", "hdwjs", "tvdj", "cc", "mb", "ebs", "xl", "vod", "aos" }) Check(fl(w, true, -2) == "그대로", "한국어로 둠: " + Hangul.FromKeys(w) + " → " + fl(w, true, -2));
            foreach (string w in new[] { "vrey", "avriety" }) Check(fl(w, false, 2) == "그대로", "영어 오타를 나누지 않음: " + w + " → " + fl(w, false, 2));
            Check(num("d", true) == "d" && num("D", true) == "D" && num("dfh", true) == "d로" && num("dudghk", true) == "그대로" && num("ddudghk", true) == "d영화" && num("gWkfl", true) == "g짜리" && num("L", true) == "L" && num("day", true) == "day", "3d, 3D, 3d로, 3d영화, 500g짜리, 2L, 2day");
            foreach (string w in new[] { "Q", "W", "E", "R", "T", "O" }) foreach (bool h in new[] { true, false }) Check(num(w, h) == "그대로", "숫자 뒤의 대문자 한 글자(3T)에서 오류가 안 남: " + w);

            Console.WriteLine("== 앞 단어 같이 고치기, 짧은 영어 (v1.5.0) ==");
            foreach (string w in new[] { "K", "S", "I", "k", "u", "smth", "mrng", "Thanx", "so" }) Check(ctx(w, false) == (w == "so" ? 0 : 1), "영어 앞의 말: " + Hangul.FromKeys(w) + " → " + w + " (so = 내 는 그대로)");
            foreach (string w in new[] { "z", "g", "b", "n", "h", "m", "Z", "N", "dd", "ss" }) Check(ctx(w, false) == 0, "영어 앞이라도 한국어 채팅은 그대로: " + Hangul.FromKeys(w));
            Check(back("to", new[] { 1 }) == 0 && back("for", new[] { 1 }) == 0 && back("So", new[] { 0 }) == 0 && back("For", new[] { 0 }) == 0 && back("so", new[] { 1 }) == 1, "want to 안녕, So 안녕 의 영어는 그대로");
            foreach (string w in new[] { "ihop", "nasdaq", "thanx", "smth", "vlog", "fab", "FDA" }) Check(fl(w, true, -2) == w, "한국어를 치던 중의 영어: " + Hangul.FromKeys(w) + " → " + fl(w, true, -2));
            // 채팅(ㅗㅜㅑ), 사람 이름·낱말(무현, 애차). 오타(ㅡ냥, 몯ㄴ, ㅕ친)는 드문 영어 이름을 살리려고 뺌
            foreach (string w in new[] { "hni", "csms", "angus", "dock" }) Check(fl(w, true, -2) == "그대로", "한국어로 둠: " + Hangul.FromKeys(w) + " → " + fl(w, true, -2));
            Check(dc.Ambiguous(K("go"), true) && !dc.Ambiguous(K("K"), true) && dc.Ambiguous(K("to"), false) && !dc.Ambiguous(K("rk"), false), "문장부호 건너: 해·to 는 그대로, ㅏ·rk 는 같이 고침");

            Console.WriteLine("== 영어 + 라고·조사 (v1.5.0) ==");
            // 큰 영어 단어장(words_en_more)에 있는 말 뒤의 조사를 안 나눠서 흔한 영어의 44% 뒤에서 라고·는·을 이 안 바뀌던 문제
            foreach (string w in new[] { "years", "games", "trying", "loading", "apple", "claude", "Today", "With", "The", "for" }) foreach (bool h in new[] { false, true })
                if (!h || w != "The") Check(fl(w + "fkrh", h, h ? -2 : 0) == w + "라고", w + "라고 " + (h ? "(한글 상태) " : "(영문 상태) ") + fl(w + "fkrh", h, h ? -2 : 0));
            foreach (string[] w in new[] { new[] { "gamessms", "games는" }, new[] { "loadingdmf", "loading을" }, new[] { "appledlfkrh", "apple이라고" }, new[] { "steamdlfksms", "steam이라는" }, new[] { "lovefkrhgoTdj", "love라고했어" }, new[] { "hellofksmsrp", "hello라는게" } })
                foreach (bool h in new[] { false, true }) Check(fl(w[0], h, 0) == w[1], "나눔: " + w[1] + " → " + fl(w[0], h, 0));
            foreach (string w in new[] { "snich", "foo", "SKT" }) Check(fl(w + "fkrh", false, 1) == w + "라고", "목록에 없는 말 뒤: " + fl(w + "fkrh", false, 1));
            foreach (string w in new[] { "no", "hi", "my" }) Check(fl(w + "fkrh", true, -2) == w + "라고", "한국어를 치던 중의 " + w + "라고: " + fl(w + "fkrh", true, -2));
            foreach (string w in new[] { "해라고", "내라고", "말라고", "달라고", "이라고", "하라고", "뭐라고", "사라는" }) { bool u; string k = Hangul.ConvertText(w, out u); Check(fl(k, false, 0) == w && fl(k, true, -2) == "그대로", "한국어는 그대로: " + w + " → " + fl(k, false, 0) + ", " + fl(k, true, -2)); }
            foreach (string w in new[] { "waphrqnxj", "anjwfkrh", "newark", "sandisk", "scaredy" }) Check(fl(w, w.Length > 7 && w[0] != 's', -2) == "그대로", "오타·영어는 안 나눔: " + w + " → " + fl(w, w.Length > 7 && w[0] != 's', -2));
            var caps = new List<Stroke>(); foreach (char c in "NASA") caps.Add(new Stroke(char.ToLower(c), false, true)); caps.AddRange(K("fkrh"));
            Check(dc.Decide(caps, false).Converted == "NASA라고" && dc.Decide(caps.GetRange(0, 4), false).Kind == ConvertKind.None, "Caps Lock 으로 친 NASA라고");
            Check(Detector.AfterCode("라고") && Detector.AfterCode("에서") && Detector.AfterCode("로") && !Detector.AfterCode("해") && !Detector.AfterCode("나"), "gpt4 뒤에는 조사만");

            Console.WriteLine("== 오타 때문에 막아 두었던 말 (v1.5.0) ==");
            foreach (string w in new[] { "guys", "kids", "laws", "fans" }) foreach (string[] j in new[] { new[] { "sms", "는" }, new[] { "dmf", "을" }, new[] { "rk", "가" }, new[] { "fkrh", "라고" } })
                foreach (bool h in new[] { false, true }) Check(fl(w + j[0], h, h ? -2 : 0) == w + j[1], w + j[1] + (h ? " (한글 상태) " : " (영문 상태) ") + fl(w + j[0], h, h ? -2 : 0));
            foreach (string w in new[] { "wikileaks", "minsk", "saleh", "hayek", "neologisms", "gandy", "selkirk", "Falkirk" }) Check(fl(w, false, 0) == "그대로" && fl(w, false, 2) == "그대로", "이름은 안 나눔: " + w + " → " + fl(w, false, 0));
            foreach (string w in new[] { "K", "I", "C", "A", "OO", "OOO", "Aiyah", "roadmap", "siri", "nfl", "rgb", "shi" }) Check(fl(w, true, -2) == w, "한글 상태의 " + w + " → " + fl(w, true, -2));
            foreach (int fw in new[] { -2, 0, 2 }) { Decision one = dc.InFlow(dc.Decide(K("C"), true), K("C"), true, fw), oo = dc.InFlow(dc.Decide(K("OO"), true), K("OO"), true, fw); Check(one.Converted == "C" && one.SameMode == (fw < 0) && oo.Converted == "OO" && oo.SameMode, "비타민 C 먹어: 한국어를 치던 중이면 한글 상태 유지 (흐름 " + fw + ")"); }
            Check(fl("OOOrl", true, -2) == "OOO기" && fl("OOsms", false, 0) == "OO는" && fl("OO", false, 0) == "그대로" && fl("Magadlfksms", false, 0) == "Maga이라는", "OOO기, OO는, Maga이라는: " + fl("OOOrl", true, -2) + " " + fl("OOsms", false, 0) + " " + fl("Magadlfksms", false, 0));
            foreach (string w in new[] { "ㅗㅜㅑ", "ㅋ", "ㅎ", "ㅠ", "ㅜ", "ㅏ", "ㅇㅈ", "ㅋㅋㅋ", "ㅡㅡ", "히야", "그에게", "해민이" }) { bool u; string k = Hangul.ConvertText(w, out u); Check(fl(k, true, -2) == "그대로" && fl(k, true, 0) == "그대로", "한국어·채팅은 그대로: " + w + " → " + fl(k, true, 0)); }
            foreach (string w in new[] { "Z", "G", "B", "N", "Q", "ZZZ", "BB" }) Check(fl(w, true, -2) == "그대로", "시프트를 덜 뗀 채팅·쌍자음은 그대로: " + w + " → " + fl(w, true, -2));

            Console.WriteLine("== 숫자를 낀 말 (v1.6.0) ==");
            // "tlwms2dml" → 조각(시즌+2, 의)으로 나눠서 판단. 마지막 조각 뒤의 숫자는 결과에 안 들어감
            Func<string, bool, string> pc = (t, h) =>
            {
                var l = new List<Detector.Piece>();
                foreach (System.Text.RegularExpressions.Match m in System.Text.RegularExpressions.Regex.Matches(t, "([A-Za-z]+)([0-9~^]*)")) l.Add(new Detector.Piece { Keys = K(m.Groups[1].Value), Tail = m.Groups[2].Value });
                Decision r = dc.DecidePieces(l, h);
                return r.Kind == ConvertKind.None ? "그대로" : r.Converted;
            };
            foreach (string[] w in new[] { new[] { "tlwms2dml", "시즌2의" }, new[] { "quf5ro", "별5개" }, new[] { "wp1ghl", "제1회" }, new[] { "vudwja10wja1", "평점10점" }, new[] { "dydfid16gb", "용량16gb" }, new[] { "win7fkrh", "그대로" }, new[] { "tlwms2hello", "그대로" } })
                Check(pc(w[0], false) == w[1], "영문 상태 " + w[0] + " → " + pc(w[0], false));
            foreach (string[] w in new[] { new[] { "a4dydwl", "a4용지" }, new[] { "ps4fh", "ps4로" }, new[] { "gta5rk", "gta5가" }, new[] { "s24", "s" }, new[] { "anrp10kg", "무게10kg" }, new[] { "KBS1dp", "KBS1에" }, new[] { "T1rk", "T1가" } })
                Check(pc(w[0], true) == w[1], "한글 상태 " + w[0] + " → " + pc(w[0], true));
            // ㅇ0ㅇ ㅡ3ㅡ ㅅ1발 ㅁ1친 ㅋㅋ2점 시즌2의 별5개ㅋ ㅂ2 ㅅ8
            foreach (string w in new[] { "d0d", "m3m", "t1qkf", "a1cls", "zz2wja", "tlwms2dml", "quf5roz", "q2", "t8" }) Check(pc(w, true) == "그대로", "한글 상태에서 그대로: " + w + " → " + pc(w, true));
            Func<string, string> code = t => { Decision r = dc.DecideAfterCode(K(t)); return r.Kind == ConvertKind.None ? "그대로" : r.Converted; };
            Check(code("fkrh") == "라고" && code("dydwl") == "용지" && code("sk") == "그대로" && code("ray") == "그대로" && code("cmd") == "그대로", "gpt4라고, a4용지, abc12sk, v2ray");

            Console.WriteLine("== 대문자와 붙여 쓴 말 (v1.6.0) ==");
            foreach (string[] w in new[] { new[] { "Mckddlssp", "M창인네" }, new[] { "Mckd", "M창" }, new[] { "Xrkxdms", "X같은" }, new[] { "Drmq", "D급" }, new[] { "Sfkdls", "S라인" }, new[] { "ABgud", "AB형" }, new[] { "FBIsi", "FBI냐" }, new[] { "zpdlqmfTVdptj", "케이블TV에서" },
                                           new[] { "rhwjsRPG", "고전RPG" }, new[] { "rpdlacgfh", "게임cg로" }, new[] { "snssms", "sns는" }, new[] { "Hahfkrh", "Hah라고" }, new[] { "Then", "Then" }, new[] { "Work", "Work" }, new[] { "SV", "SV" }, new[] { "tvekzb", "tv다큐" } })
                Check(fl(w[0], true, -2) == w[1], "한글 상태의 " + w[1] + " → " + fl(w[0], true, -2));
            foreach (string[] w in new[] { new[] { "Xrkxdms", "X같은" }, new[] { "zpdlqmfTVdptj", "케이블TV에서" }, new[] { "ABgud", "AB형" }, new[] { "skamm", "남ㅡㅡ" } }) Check(fl(w[0], false, 0) == w[1], "영문 상태의 " + w[1] + " → " + fl(w[0], false, 0));
            // 이름은 그대로: Geo → G대, Hahaha → H모모. 뭐해? 를 치다 Shift 를 일찍 누른 것, 껴요, 개ㅋ, 만들다니ㅎ
            foreach (string w in new[] { "Geo", "Neo", "Jane", "Hahaha", "Then", "comm", "qualcomm" }) Check(fl(w, false, 0) == "그대로", "영문 상태에서 그대로: " + w + " → " + fl(w, false, 0));
            foreach (string w in new[] { "anjGO", "ajrdjD", "Rudy", "roz", "aksemfeksrlg", "dlTRjems", "Ehsms" }) Check(fl(w, true, 0) == "그대로", "한글 상태에서 그대로: " + Hangul.FromKeys(w) + " → " + fl(w, true, 0));
            Check(back("SNS", new[] { 0 }) == 0 && back("sns", new[] { 0 }) == 1, "SNS 맞팔 의 SNS 는 눈으로 안 바꿈");

            Console.WriteLine("== 한글과 키가 겹치는 영어 (v1.6.1) ==");
            foreach (string[] w in new[] { new[] { "snsfkrh", "sns라고" }, new[] { "snsfksms", "sns라는" }, new[] { "snsdlfkrh", "눈이라고" }, new[] { "sns", "눈" }, new[] { "snsdptj", "눈에서" }, new[] { "wutheringwavesgkwlak", "wutheringwaves하지마" },
                                           new[] { "leagueoflegendsgkwk", "leagueoflegends하자" }, new[] { "decideddlfksms", "decided이라는" }, new[] { "altaltgoTwlaks", "밋밋했지만" }, new[] { "xl", "티" } })
                Check(fl(w[0], false, 0) == w[1], "영문 상태의 " + w[1] + " → " + fl(w[0], false, 0));
            foreach (string w in new[] { "gog", "digi", "rndm" }) Check(fl(w, false, 0) == "그대로" && back(w, new[] { 0 }) == 0, "영문 상태에서 그대로: " + w + " → " + fl(w, false, 0));

            Console.WriteLine("== Shift 를 눌러도 한글이 같은데 누른 말 (v1.6.2) ==");
            foreach (string w in new[] { "SNS", "Sns", "Xl", "QHD", "VPS", "GOG", "EP", "SP" }) Check(fl(w, false, 0) == "그대로", "영문 상태에서 그대로: " + w + " → " + fl(w, false, 0));
            foreach (string w in new[] { "SNS", "QHD", "VPS", "GOG", "EP" }) Check(fl(w, true, 0) == w, "한글 상태의 " + w + " → " + fl(w, true, 0));
            Check(back("Sns", new[] { 0 }) == 0 && fl("Snsdptj", false, 0) == "Sns에서", "Sns 맞팔, Sns에서");
            foreach (string[] w in new[] { new[] { "WKD", "짱" }, new[] { "THS", "쏜" }, new[] { "dO", "얘" }, new[] { "DP", "예" }, new[] { "Dkssud", "안녕" }, new[] { "ZZZZ", "ㅋㅋㅋㅋ" } }) Check(fl(w[0], false, 0) == w[1], "Shift 를 덜 뗀 " + w[1] + " → " + fl(w[0], false, 0));
            foreach (string w in new[] { "Sns", "WKD", "DO", "EO", "ZZZZ" }) Check(fl(w, true, 0) == "그대로", "한글 상태에서 그대로: " + Hangul.FromKeys(w) + " → " + fl(w, true, 0));

            Console.WriteLine("== 받침에 안 맞는 조사 (v1.6.2) ==");
            foreach (string[] w in new[] { new[] { "Qhddmf", "뽕을" }, new[] { "Qhddlfkd", "뽕이랑" }, new[] { "Tpsdms", "쎈은" } }) Check(fl(w[0], false, 0) == w[1] && fl(w[0], true, 0) == "그대로", "쌍자음은 Shift 가 필요한 한국어: " + w[1] + " → " + fl(w[0], false, 0));
            foreach (string w in new[] { "sns를", "aos를", "aos는", "dns가", "vps로", "tps는", "fhd와", "qhd라고", "vhs라는", "cls를", "rnd는" })
                foreach (bool h in new[] { false, true }) Check(fl(Hangul.ToKeys(w), h, 0) == w, (h ? "한글" : "영문") + " 상태의 " + w + " → " + fl(Hangul.ToKeys(w), h, 0));
            foreach (string w in new[] { "눈가", "눈은", "센가", "친가", "맨을", "롱은", "낫는", "신는", "든가", "한가", "국가" })
            {
                Check(fl(Hangul.ToKeys(w), false, 0) == w, "영문 상태의 " + w + " → " + fl(Hangul.ToKeys(w), false, 0));
                Check(fl(Hangul.ToKeys(w), true, 0) == "그대로", "한글 상태에서 그대로: " + w + " → " + fl(Hangul.ToKeys(w), true, 0));
            }

            Console.WriteLine("== 사전 단어 수 ==");
            Console.WriteLine("  영어 " + Words.English().Length + "개, 한국어 " + Words.Korean().Length + "개");

            Console.WriteLine(fail == 0 ? "\n모든 테스트 통과" : "\n실패: " + fail);
            return fail == 0 ? 0 : 1;
        }
    }
}
