// 원본(C#)의 판단 결과를 파일로 적음. examples/dump.rs 와 줄마다 똑같이 적어야 함 (사용법은 compare.sh)
using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Text;

namespace HanEngAuto
{
    static class Dump
    {
        static List<Stroke> K(string s) { return s.Where(c => c < 128 && char.IsLetter(c)).Select(c => new Stroke(char.ToLowerInvariant(c), char.IsUpper(c), false)).ToList(); }
        static string D(Decision d)
        {
            if (d == null) return "null";
            if (d.Kind == ConvertKind.None) return "-";
            return (d.Kind == ConvertKind.ToHangul ? "H" : "E") + d.Converted + "," + d.Original + "," + d.DisplayedLength + "," + d.KeyString + "," + (d.Forced ? "f" : "") + (d.Mixed ? "m" : "") + (d.SameMode ? "s" : "");
        }
        static string B(bool b) { return b ? "1" : "0"; }

        static void Main(string[] a)
        {
            var d = Words.NewDetector(); d.Level = int.Parse(a[2]);
            foreach (string w in "rkatk hello tlqkf api".Split(' ')) d.Ignore.Add(w);
            d.SessionIgnore.Add("skrk"); d.ForceHangul.Add("go"); d.ForceHangul.Add("dot"); d.ForceEnglish.Add("dot"); d.ForceEnglish.Add("dkssud");
            using (var o = new StreamWriter(a[1], false, new UTF8Encoding(false)) { NewLine = "\n" })
                foreach (string line in File.ReadLines(a[0], Encoding.UTF8))
                {
                    string s = line.Substring(2); var r = new List<string>(); bool th;
                    if (line[0] == 'W' || line[0] == 'X')
                    {
                        string t = s.Any(Hangul.IsHangulChar) ? Hangul.ConvertText(s, out th) : s;
                        var k = K(t); IList<int> segs = null;
                        if (line[0] == 'X') { for (int i = 0; i < k.Count / 2; i++) k[i] = new Stroke(k[i].Key, k[i].Shift, s.Length % 2 == 0); segs = new[] { 0, (k.Count + 1) / 2 }; }
                        d.Terminal = s.Length % 7 == 0;
                        foreach (bool h in new[] { false, true })
                        {
                            var x = d.Decide(k, h, h ? segs : null);
                            r.Add(D(x)); r.Add(D(d.DecideAfter(null, true, k, h, h ? segs : null))); r.Add(D(d.Flip(k, h, h ? segs : null)));
                            foreach (int f in new[] { -2, -1, 1, 2 }) r.Add(D(d.InFlow(d.Decide(k, h, h ? segs : null), k, h, f)));
                            r.Add(d.LanguageOf(k, h) + B(d.Ambiguous(k, h)));
                        }
                        r.Add(D(d.DecideAfterCode(k)) + B(d.LooksKoreanInContext(k)) + B(d.LooksEnglishInContext(k)) + B(d.KoreanHead(k)) + B(Detector.MaybeTypingKorean(k, segs)) + B(Detector.AllShift(k)) + Hangul.LastSyllableStart(k));
                        d.Terminal = false;
                    }
                    else if (line[0] == 'P')
                    {
                        var l = new List<Detector.Piece>();
                        foreach (System.Text.RegularExpressions.Match m in System.Text.RegularExpressions.Regex.Matches(s, "([A-Za-z]+)([0-9~^]*)")) l.Add(new Detector.Piece { Keys = K(m.Groups[1].Value), Tail = m.Groups[2].Value });
                        r.Add(D(d.DecidePieces(l, false))); r.Add(D(d.DecidePieces(l, true)));
                    }
                    else if (line[0] == 'C') { var p = s.Split('\''); r.Add(D(d.Contraction(K(p[0]), null, K(p[1]), null))); }
                    else if (line[0] == 'S')
                    {
                        r.Add(d.ConvertSelection(s, out th) + B(th)); r.Add(Hangul.ConvertText(s, out th) + B(th));
                        r.Add(Hangul.ToKeys(s)); r.Add(Hangul.FromKeys(s)); r.Add(ForceWord.Target(s));
                    }
                    else
                    {
                        var p = s.Split(' ').Select(K).ToList(); var fl = p.Select((x, i) => i % 3 - (s.Length % 2)).ToList();
                        foreach (var kind in new[] { ConvertKind.ToHangul, ConvertKind.ToEnglish }) foreach (bool kb in new[] { false, true }) { r.Add(d.ContextCount(p, kind, kb) + ""); r.Add(d.ContextCount(p, kind, kb, fl) + ""); }
                        r.Add(D(d.DecideAfter(p[0], false, p[p.Count - 1], false)));
                    }
                    o.WriteLine(string.Join("|", r));
                }
        }
    }
}
