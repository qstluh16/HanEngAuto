// 업데이트: 깃허브 릴리스에서 새 버전을 찾아 받고(SHA-256 확인) exe 를 바꿔 끼움. 숨은 보조 프로그램은 쓰지 않음 (백신 오탐 방지)
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Security.Cryptography;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;

namespace HanEngAuto
{
    sealed class Release { public string Version, Url, Sha; public long Size; }

    static class Updater
    {
        const string Repo = "qstluh16/HanEngAuto";
        const string Api = "https://api.github.com/repos/" + Repo + "/releases/latest";
        const string Files = "https://github.com/qstluh16/";     // 저장소 이름이 바뀌어도 업데이트가 되게 계정까지만 확인
        const string Page = "https://github.com/" + Repo + "/releases/latest";

        /// <summary>로그인 때 실행되는 사본과 이 클래스의 메모가 있는 폴더</summary>
        public static readonly string Home = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "HanEngAuto");
        static readonly string SourceNote = Path.Combine(Home, "source.txt"), AskedNote = Path.Combine(Home, "update_asked.txt"),
                               OldNote = Path.Combine(Home, "update_old.txt");

        public static Func<Form> Window;    // 설정 창 (없으면 null)
        public static Func<string> Args;    // 다시 시작할 때 더 붙일 인수
        public static Action Quit;
        static bool autoDone, busy;

        // ── GitHub ──
        static byte[] Get(string url, long max)
        {
            ServicePointManager.SecurityProtocol |= (SecurityProtocolType)3072;     // TLS 1.2
            var request = (HttpWebRequest)WebRequest.Create(url);
            request.UserAgent = "HanEngAuto";
            request.Timeout = request.ReadWriteTimeout = 15000;
            using (var response = request.GetResponse())
            using (var stream = response.GetResponseStream())
            using (var memory = new MemoryStream())
            {
                var buffer = new byte[65536];
                int n;
                while ((n = stream.Read(buffer, 0, buffer.Length)) > 0)
                {
                    memory.Write(buffer, 0, n);
                    if (memory.Length > max) throw new InvalidDataException("받은 파일의 크기가 다릅니다.");
                }
                return memory.ToArray();
            }
        }

        static Release Latest() { return Newer(System.Text.Encoding.UTF8.GetString(Get(Api, 2000000)), AppInfo.Version); }

        /// <summary>깃허브 응답의 릴리스가 current 보다 새 버전이면 그것, 아니면 null</summary>
        public static Release Newer(string json, string current)
        {
            var d = (Dictionary<string, object>)new JavaScriptSerializer().DeserializeObject(json);
            var version = new Version(((string)d["tag_name"]).TrimStart('v'));
            if (version <= new Version(current.TrimEnd('b'))) return null;   // 1.4.3b = 1.4.3 다음 배포를 준비하는 베타
            foreach (Dictionary<string, object> a in (object[])d["assets"])
            {
                string url = (string)a["browser_download_url"];
                object digest;
                a.TryGetValue("digest", out digest);
                string sha = digest as string;
                if (!url.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) continue;
                if (!url.StartsWith(Files, StringComparison.Ordinal) || sha == null || !sha.StartsWith("sha256:")) break;
                return new Release { Version = version.ToString(), Url = url, Sha = sha.Substring(7), Size = Convert.ToInt64(a["size"]) };
            }
            throw new InvalidDataException("새 버전 v" + version + " 이 있지만 파일을 확인할 수 없습니다.");
        }

        // ── 파일 바꾸기 ──
        /// <summary>"앱 v1.2.3.exe" → "앱 v1.3.0.exe" (버전이 없는 이름은 그대로)</summary>
        public static string NewName(string path, string version)
        {
            return Path.Combine(Path.GetDirectoryName(path), new Regex(@"\d+\.\d+\.\d+b?").Replace(Path.GetFileName(path), version, 1));
        }

        static bool Same(string a, string b) { return string.Equals(Path.GetFullPath(a), Path.GetFullPath(b), StringComparison.OrdinalIgnoreCase); }

        /// <summary>새 exe 를 target 옆에 둠. 실행 중인 exe 는 덮어쓸 수 없지만 이름은 바꿀 수 있음. olds: 나중에 치울 파일</summary>
        public static string Place(byte[] data, string target, string version, List<string> olds)
        {
            string dest = NewName(target, version), part = dest + ".part", aside = dest + ".old";
            try
            {
                File.WriteAllBytes(part, data);
                if (File.Exists(dest)) { File.Delete(aside); File.Move(dest, aside); olds.Add(aside); }
                File.Move(part, dest);
            }
            catch
            {
                try { File.Delete(part); } catch { }
                if (olds.Contains(aside)) File.Move(aside, dest);
                throw;
            }
            if (!Same(dest, target)) olds.Add(target);
            return dest;
        }

        /// <summary>사용자가 여는 exe 를 기억: 로그인 사본에서 업데이트해도 그 파일이 바뀌게</summary>
        public static void SaveSource(string exe)
        {
            try { Directory.CreateDirectory(Home); File.WriteAllText(SourceNote, exe); } catch { }
        }

        static string Target()
        {
            string exe = Application.ExecutablePath;
            try
            {
                if (Same(Path.GetDirectoryName(exe), Home))
                {
                    string source = File.ReadAllText(SourceNote).Trim();
                    if (File.Exists(source)) return source;
                }
            }
            catch { }
            return exe;
        }

        static void Install(Release r, string args)
        {
            byte[] data = Get(r.Url, r.Size);
            string sha;
            using (var h = SHA256.Create()) sha = BitConverter.ToString(h.ComputeHash(data)).Replace("-", "");
            if (data.Length != r.Size || !sha.Equals(r.Sha, StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException("받은 파일이 깃허브의 파일과 다릅니다.");
            var olds = new List<string>();
            string dest = Place(data, Target(), r.Version, olds);
            try
            {
                Directory.CreateDirectory(Home);
                File.WriteAllLines(OldNote, olds);
                Process.Start(new ProcessStartInfo(dest, "--updated=" + Process.GetCurrentProcess().Id + args) { UseShellExecute = false }).Dispose();
            }
            catch
            {
                File.Delete(OldNote);
                File.Delete(dest);
                if (olds.Contains(dest + ".old")) File.Move(dest + ".old", dest);
                throw;
            }
        }

        /// <summary>시작할 때 가장 먼저: 앞 버전이 끝나기를 기다렸다가 그 파일을 휴지통으로 보냄</summary>
        public static void AfterUpdate(string[] args)
        {
            foreach (string a in args)
            {
                if (!a.StartsWith("--updated=")) continue;
                try { using (var p = Process.GetProcessById(int.Parse(a.Substring(10)))) p.WaitForExit(15000); } catch { }
            }
            try
            {
                if (!File.Exists(OldNote)) return;
                foreach (string old in File.ReadAllLines(OldNote))
                {
                    if (!File.Exists(old) || Same(old, Application.ExecutablePath)) continue;
                    using (File.Open(old, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) { }     // 아직 쓰는 중이면 다음 실행 때
                    Microsoft.VisualBasic.FileIO.FileSystem.DeleteFile(old, Microsoft.VisualBasic.FileIO.UIOption.OnlyErrorDialogs,
                                                                       Microsoft.VisualBasic.FileIO.RecycleOption.SendToRecycleBin);
                }
                File.Delete(OldNote);
            }
            catch { }
        }

        // ── 화면 ──
        static void Run<T>(Func<T> work, Action<T, Exception> done)
        {
            var ui = SynchronizationContext.Current;
            ThreadPool.QueueUserWorkItem(delegate
            {
                T result = default(T);
                Exception error = null;
                try { result = work(); } catch (Exception e) { error = e; }
                ui.Post(delegate { done(result, error); }, null);
            });
        }

        static string Asked() { try { return File.ReadAllText(AskedNote).Trim(); } catch { return ""; } }

        static bool MarkAsked(string version)
        {
            try { Directory.CreateDirectory(Home); File.WriteAllText(AskedNote, version); return true; } catch { return false; }
        }

        /// <summary>창이 처음 떴을 때: 새 버전이 있으면 알려 줌. 버전마다 한 번만. 인터넷이 안 되면 조용히 넘어감</summary>
        public static void AutoCheck()
        {
            if (autoDone) return;
            autoDone = true;
            Run<Release>(Latest, (r, e) => { if (r != null) Offer(r); });
        }

        static void Offer(Release r)
        {
            if (busy || Asked() == r.Version) return;
            var w = Window();
            if (w == null || !w.CanFocus || w.WindowState == FormWindowState.Minimized)
            {
                // 트레이로 닫았거나 다른 창이 떠 있으면 창이 돌아올 때까지 기다림
                var t = new System.Windows.Forms.Timer { Interval = 1000 };
                t.Tick += delegate { t.Dispose(); Offer(r); };
                t.Start();
                return;
            }
            if (!MarkAsked(r.Version)) return;      // 기억할 수 없으면 매번 묻게 되므로 묻지 않음
            if (Ask(w, r, "[아니요]를 누르면 이 버전은 다시 알리지 않습니다.\n나중에 설정 창의 일반에 있는 [업데이트 확인]에서 할 수 있습니다.")) Start(w, r, null);
        }

        static bool Ask(Form w, Release r, string note)
        {
            return MessageBox.Show(w, "새 버전 v" + r.Version + " 이 있습니다. (지금 v" + AppInfo.Version + ")\n업데이트할까요? 받은 뒤 프로그램이 다시 켜집니다.\n\n" + note,
                                   AppInfo.Name + " 업데이트", MessageBoxButtons.YesNo, MessageBoxIcon.Information) == DialogResult.Yes;
        }

        static void Start(Form w, Release r, Action failed)
        {
            busy = true;
            w.UseWaitCursor = true;
            string args = Args();
            Run<bool>(() => { Install(r, args); return true; }, (ok, e) =>
            {
                busy = false;
                if (e == null) { Quit(); return; }
                if (w.IsDisposed) return;
                w.UseWaitCursor = false;
                if (failed != null) failed();
                MessageBox.Show(w, "업데이트하지 못했습니다. 지금 버전을 그대로 씁니다.\n(" + e.Message + ")\n\n직접 받기: " + Page,
                                AppInfo.Name + " 업데이트", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            });
        }

        /// <summary>[업데이트 확인] 버튼</summary>
        public static void Check(Form w, Control button)
        {
            if (busy) return;
            busy = true;
            string text = button.Text;
            Action<string> label = t => { button.Text = t; button.Invalidate(); };
            label("확인하는 중…");
            Run<Release>(Latest, (r, e) =>
            {
                busy = false;
                if (w.IsDisposed) return;
                label(text);
                if (e != null)
                    MessageBox.Show(w, "깃허브에서 새 버전을 확인하지 못했습니다.\n인터넷 연결을 확인하고 다시 눌러 주세요.\n(" + e.Message + ")",
                                    AppInfo.Name + " 업데이트", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                else if (r == null)
                    MessageBox.Show(w, "최신 버전입니다. (v" + AppInfo.Version + ")", AppInfo.Name + " 업데이트", MessageBoxButtons.OK, MessageBoxIcon.Information);
                else
                {
                    MarkAsked(r.Version);
                    if (!Ask(w, r, "설정과 단어 목록은 그대로 남습니다.")) return;
                    label("받는 중…");
                    Start(w, r, () => label(text));
                }
            });
        }
    }
}
