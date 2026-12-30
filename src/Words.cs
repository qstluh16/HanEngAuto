// 단어 목록은 exe 안에 리소스로 들어 있음 (src\words_en.txt, src\words_en_more.txt, src\words_ko.txt, src\words_en_sure.txt, src\words_community.tsv, src\words_acronym.txt, src\words_noun.txt)
using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Text;

namespace HanEngAuto
{
    public static class Words
    {
        public static string[] English() { var l = new List<string>(Load("words_en.txt")); l.AddRange(Load("words_en_more.txt")); l.AddRange(Community(false)); return l.ToArray(); }
        public static string[] Korean() { var l = new List<string>(Load("words_ko.txt")); l.AddRange(Community(true)); return l.ToArray(); }

        public static string[] MoreEnglish() { return Load("words_en_more.txt"); }
        public static string[] SureEnglish() { return Load("words_en_sure.txt"); }
        public static string[] Acronyms() { return Load("words_acronym.txt"); }

        /// <summary>exe 안의 단어 목록을 모두 넣은 판정기</summary>
        public static Detector NewDetector() { return new Detector(English(), Korean(), SureEnglish(), MoreEnglish(), Acronyms(), Load("words_noun.txt")); }

        static IEnumerable<string> Lines(string name)
        {
            using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
            {
                if (s == null) yield break;
                using (var r = new StreamReader(s, Encoding.UTF8))
                {
                    string line;
                    while ((line = r.ReadLine()) != null)
                        if (!line.StartsWith("#")) yield return line;
                }
            }
        }

        static string[] Load(string name)
        {
            var list = new List<string>();
            foreach (string line in Lines(name))
                list.AddRange(line.Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries));
            return list.ToArray();
        }

        /// <summary>커뮤니티 단어장(탭 구분): korean=true 면 표기·별칭(한글), false 면 영문 표기(알파벳 3글자 이상)</summary>
        public static List<string> Community(bool korean)
        {
            var list = new List<string>();
            foreach (string line in Lines("words_community.tsv"))
            {
                string[] f = line.Split('\t');
                if (f.Length < 4) continue;
                string words = korean ? f[0] + "," + f[2] : f[3];
                foreach (string w in words.Split(new[] { ',' }, StringSplitOptions.RemoveEmptyEntries))
                {
                    string t = w.Trim();
                    if (korean ? t.Length >= 2 && AllHangul(t) : t.Length >= 3 && AllLetters(t)) list.Add(korean ? t : t.ToLowerInvariant());
                }
            }
            return list;
        }

        static bool AllHangul(string s) { foreach (char c in s) if (c < 0xAC00 || c > 0xD7A3) return false; return true; }
        static bool AllLetters(string s) { foreach (char c in s) if (!(c >= 'a' && c <= 'z') && !(c >= 'A' && c <= 'Z')) return false; return true; }
    }
}
