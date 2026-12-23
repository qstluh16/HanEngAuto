// Generates src\app.ico (PNG-compressed, 16/24/32/48/64/256 px) and tools\icon_preview.png.
// Design: blue keyboard key with a white "한" and a small light-blue "A"; 24px and below show only "한".
// Build & run: see build.bat (only runs when src\app.ico is missing).
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;

static class MakeIcon
{
    static GraphicsPath RoundRect(float x, float y, float w, float h, float r)
    {
        var p = new GraphicsPath();
        float d = r * 2;
        p.AddArc(x, y, d, d, 180, 90);
        p.AddArc(x + w - d, y, d, d, 270, 90);
        p.AddArc(x + w - d, y + h - d, d, d, 0, 90);
        p.AddArc(x, y + h - d, d, d, 90, 90);
        p.CloseFigure();
        return p;
    }

    static void FillGlyph(Graphics g, string text, string font, FontStyle style, float cx, float cy, float height, Brush brush)
    {
        using (var ff = new FontFamily(font))
        using (var path = new GraphicsPath())
        {
            path.AddString(text, ff, (int)style, 100f, PointF.Empty, StringFormat.GenericTypographic);
            RectangleF bb = path.GetBounds();
            float s = height / bb.Height;
            using (var m = new Matrix())
            {
                m.Translate(cx - (bb.X + bb.Width / 2) * s, cy - (bb.Y + bb.Height / 2) * s);
                m.Scale(s, s);
                path.Transform(m);
            }
            g.FillPath(brush, path);
        }
    }

    static void Fill(Graphics g, float x, float y, float w, float h, float r, Color c)
    {
        using (var p = RoundRect(x, y, w, h, r)) using (var b = new SolidBrush(c)) g.FillPath(b, p);
    }

    static Bitmap Draw(int size)
    {
        var bmp = new Bitmap(size, size);
        using (var g = Graphics.FromImage(bmp))
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
            float f = size;
            bool small = size <= 24;   // 작은 크기: '한' 하나만 크게
            float top = (float)Math.Round(f * (small ? 0.87f : 0.84f));   // 윗면 높이는 온전한 픽셀로: 작아도 옆면이 또렷하게
            Fill(g, 0, 0, f, f, f * 0.22f, Color.FromArgb(24, 68, 178));
            Fill(g, 0, 0, f, top, f * 0.22f, Color.FromArgb(37, 99, 235));
            if (small) { FillGlyph(g, "한", "Malgun Gothic", FontStyle.Bold, f / 2, top / 2, f * 0.60f, Brushes.White); return bmp; }
            FillGlyph(g, "한", "Malgun Gothic", FontStyle.Bold, f * 0.37f, f * 0.39f, f * 0.44f, Brushes.White);
            using (var sb = new SolidBrush(Color.FromArgb(200, 217, 253))) FillGlyph(g, "A", "Segoe UI", FontStyle.Bold, f * 0.76f, f * 0.60f, f * 0.26f, sb);
        }
        return bmp;
    }

    static void Main(string[] args)
    {
        string ico = args.Length > 0 ? args[0] : "app.ico";
        string preview = args.Length > 1 ? args[1] : null;
        int[] sizes = { 16, 24, 32, 48, 64, 256 };
        var pngs = new List<byte[]>();
        foreach (int s in sizes)
        {
            using (Bitmap b = Draw(s))
            using (var ms = new MemoryStream())
            {
                b.Save(ms, ImageFormat.Png);
                pngs.Add(ms.ToArray());
                if (s == 256 && preview != null) b.Save(preview, ImageFormat.Png);
            }
        }
        using (var w = new BinaryWriter(File.Create(ico)))
        {
            w.Write((ushort)0); w.Write((ushort)1); w.Write((ushort)sizes.Length);
            int offset = 6 + 16 * sizes.Length;
            for (int i = 0; i < sizes.Length; i++)
            {
                byte dim = (byte)(sizes[i] >= 256 ? 0 : sizes[i]);
                w.Write(dim); w.Write(dim); w.Write((byte)0); w.Write((byte)0);
                w.Write((ushort)1); w.Write((ushort)32); w.Write((uint)pngs[i].Length); w.Write((uint)offset);
                offset += pngs[i].Length;
            }
            foreach (byte[] p in pngs) w.Write(p);
        }
        Console.WriteLine("wrote " + ico);
    }
}
