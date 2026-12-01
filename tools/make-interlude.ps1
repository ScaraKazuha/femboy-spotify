param([string]$Src = "docs/plan/anim-bases/interlude-base.png", [string]$Dst = "ui/art/icons", [int]$Size = 128)
# Makes the three pictures of an interlude's mark ("pretty lyrics") from the owner's
# base drawing: a paw's outline on a green screen.
#   interlude-1.png  the outline, its pads empty
#   interlude-2.png  the big pad filled
#   interlude-3.png  every pad filled
# The green outside the paw becomes transparent; the green inside a pad becomes
# transparent or pink. The outline itself is not redrawn: it is the owner's.
Add-Type -AssemblyName System.Drawing
if (-not ('PawFrames' -as [type])) {
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System; using System.Collections.Generic; using System.Drawing; using System.Drawing.Drawing2D; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public static class PawFrames {
  const int KEY = 70;   // how much greener than red and blue a pixel of the screen is
  static int Spill(byte[] p, int i) { return p[i + 1] - Math.Max(p[i], p[i + 2]); }

  // Labels every screen pixel: 1 = outside the paw, 2.. = the inside of one pad.
  static int[] Regions(byte[] p, int w, int h, out List<int> areas) {
    int[] label = new int[w * h]; areas = new List<int> { 0, 0 };
    Queue<int> q = new Queue<int>();
    for (int pass = 0; pass < 2; pass++) {
      for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
        bool edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
        int at = y * w + x;
        if (label[at] != 0 || Spill(p, at * 4) <= KEY || (pass == 0 && !edge)) continue;
        int id = pass == 0 ? 1 : areas.Count; if (pass == 1) areas.Add(0);
        label[at] = id; q.Enqueue(at);
        while (q.Count > 0) {
          int c = q.Dequeue(); areas[id]++;
          int cx = c % w, cy = c / w;
          for (int d = 0; d < 4; d++) {
            int nx = cx + (d == 0 ? 1 : d == 1 ? -1 : 0), ny = cy + (d == 2 ? 1 : d == 3 ? -1 : 0);
            if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
            int n = ny * w + nx;
            if (label[n] == 0 && Spill(p, n * 4) > KEY) { label[n] = id; q.Enqueue(n); }
          }
        }
      }
    }
    return label;
  }

  public static string Make(string src, string dstDir, int size) {
    Bitmap b0 = new Bitmap(src); int w = b0.Width, h = b0.Height;
    Bitmap b = new Bitmap(w, h, PixelFormat.Format32bppArgb);
    using (Graphics g = Graphics.FromImage(b)) g.DrawImage(b0, 0, 0, w, h);
    b0.Dispose();
    BitmapData d = b.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
    byte[] p = new byte[d.Stride * h]; Marshal.Copy(d.Scan0, p, 0, p.Length); b.UnlockBits(d); b.Dispose();
    List<int> areas; int[] label = Regions(p, w, h, out areas);
    // (specks of screen caught inside the line are not pads)
    int big = 2; for (int i = 2; i < areas.Count; i++) if (areas[i] > areas[big]) big = i;
    int pads = 0; for (int i = 2; i < areas.Count; i++) if (areas[i] > 2000) pads++;
    // the pad nearest to every pixel of the line: its edge is mixed with that pad's colour
    int[] near = new int[w * h];
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
      int at = y * w + x; if (label[at] != 0) { near[at] = label[at]; continue; }
      if (Spill(p, at * 4) <= 0) continue;
      int best = 0, bestD = 99;
      for (int dy = -4; dy <= 4; dy++) for (int dx = -4; dx <= 4; dx++) {
        int nx = x + dx, ny = y + dy; if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
        int l = label[ny * w + nx]; int dist = dx * dx + dy * dy;
        if (l != 0 && dist < bestD) { bestD = dist; best = l; }
      }
      near[at] = best;
    }
    // what is not screen, to cut the pictures to
    int x0 = w, y0 = h, x1 = 0, y1 = 0;
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) if (label[y * w + x] != 1) { x0 = Math.Min(x0, x); y0 = Math.Min(y0, y); x1 = Math.Max(x1, x); y1 = Math.Max(y1, y); }
    int side = Math.Max(x1 - x0, y1 - y0) + 1; int pad = side / 28; side += 2 * pad;
    int ox = (x0 + x1) / 2 - side / 2, oy = (y0 + y1) / 2 - side / 2;
    for (int frame = 1; frame <= 3; frame++) {
      byte[] o = new byte[p.Length];
      for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
        int at = y * w + x, i = at * 4; int l = label[at];
        // the pink a filled pad has at this height: lighter at its top
        double t = (double)(y - y0) / Math.Max(1, y1 - y0);
        double pr = 255, pg = 176 - 34 * t, pb = 208 - 26 * t;
        bool filledHere = l >= 2 && (frame == 3 || (frame == 2 && l == big));
        if (l == 1 || (l >= 2 && !filledHere)) { continue; }
        if (l >= 2) { o[i] = (byte)pb; o[i + 1] = (byte)pg; o[i + 2] = (byte)pr; o[i + 3] = 255; continue; }
        // the line: the green that shines through its edge is taken out
        int spill = Spill(p, i);
        double a = spill <= 0 ? 1 : Math.Max(0, 1 - spill / (double)KEY);
        double r = p[i + 2], g = Math.Min(p[i + 1], Math.Max(p[i], p[i + 2])), bl = p[i];
        int n = near[at]; bool overPink = n >= 2 && (frame == 3 || (frame == 2 && n == big));
        if (overPink) { r = r * a + pr * (1 - a); g = g * a + pg * (1 - a); bl = bl * a + pb * (1 - a); a = 1; }
        o[i] = (byte)bl; o[i + 1] = (byte)g; o[i + 2] = (byte)r; o[i + 3] = (byte)Math.Round(a * 255);
      }
      Bitmap full = new Bitmap(w, h, PixelFormat.Format32bppArgb);
      BitmapData fd = full.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
      Marshal.Copy(o, 0, fd.Scan0, o.Length); full.UnlockBits(fd);
      Bitmap small = new Bitmap(size, size, PixelFormat.Format32bppArgb);
      using (Graphics g2 = Graphics.FromImage(small)) {
        g2.Clear(Color.Transparent); g2.InterpolationMode = InterpolationMode.HighQualityBicubic; g2.PixelOffsetMode = PixelOffsetMode.HighQuality; g2.CompositingQuality = CompositingQuality.HighQuality;
        using (ImageAttributes wrap = new ImageAttributes()) { wrap.SetWrapMode(WrapMode.TileFlipXY);
          g2.DrawImage(full, new Rectangle(0, 0, size, size), ox, oy, side, side, GraphicsUnit.Pixel, wrap); }
      }
      small.Save(System.IO.Path.Combine(dstDir, "interlude-" + frame + ".png"), ImageFormat.Png);
      small.Dispose(); full.Dispose();
    }
    return pads + " pads found, the big one has " + areas[big] + " px; cut to " + side + " px, saved at " + size + " px";
  }
}
"@
}
[PawFrames]::Make((Resolve-Path $Src).Path, (Resolve-Path $Dst).Path, $Size)
