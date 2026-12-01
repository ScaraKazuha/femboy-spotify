param([string]$Src, [string]$Dst, [string[]]$Only = @(), [string[]]$Skip = @(), [switch]$KeepLilac)
# Recolours the owner's drawn icons for the Skobeloff palette, pixel by pixel and by
# colour, not with one filter over everything:
#   pinks, roses and the dark plum outlines (hue 290..20)  -> teal (skobeloff, hue 180)
#   lilacs and purples (hue 240..290)                      -> mint (hue 160)
#   yellow, cream, skin, blue, white, grey                 -> untouched
# The shade of every pixel is kept (light stays light, an outline stays dark); the
# teal is a little calmer than the pink it stands in for, so it is not neon.
Add-Type -AssemblyName System.Drawing
if (-not ('Skob2' -as [type])) {
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public static class Skob2 {
  static double Ramp(double x, double a, double b) { if (x <= a) return 0; if (x >= b) return 1; return (x - a) / (b - a); }
  static void ToHsv(double r, double g, double b, out double h, out double s, out double v) {
    double max = Math.Max(r, Math.Max(g, b)), min = Math.Min(r, Math.Min(g, b)), d = max - min;
    v = max; s = max <= 0 ? 0 : d / max; h = 0;
    if (d > 0) { if (max == r) h = 60 * (((g - b) / d) % 6); else if (max == g) h = 60 * ((b - r) / d + 2); else h = 60 * ((r - g) / d + 4); }
    if (h < 0) h += 360;
  }
  static void ToRgb(double h, double s, double v, out double r, out double g, out double b) {
    double c = v * s, x = c * (1 - Math.Abs((h / 60) % 2 - 1)), m = v - c; r = g = b = 0;
    if (h < 60) { r = c; g = x; } else if (h < 120) { r = x; g = c; } else if (h < 180) { g = c; b = x; }
    else if (h < 240) { g = x; b = c; } else if (h < 300) { r = x; b = c; } else { r = c; b = x; }
    r += m; g += m; b += m;
  }
  public static Bitmap Recolor(Image src, bool keepLilac) {
    int w = src.Width, hgt = src.Height;
    Bitmap bmp = new Bitmap(w, hgt, PixelFormat.Format32bppArgb);
    using (Graphics g = Graphics.FromImage(bmp)) { g.Clear(Color.Transparent); g.DrawImage(src, 0, 0, w, hgt); }
    BitmapData d = bmp.LockBits(new Rectangle(0, 0, w, hgt), ImageLockMode.ReadWrite, PixelFormat.Format32bppArgb);
    byte[] p = new byte[d.Stride * hgt]; Marshal.Copy(d.Scan0, p, 0, p.Length);
    for (int i = 0; i < p.Length; i += 4) {
      if (p[i + 3] == 0) continue;
      double b = p[i] / 255.0, gr = p[i + 1] / 255.0, r = p[i + 2] / 255.0, h, s, v;
      ToHsv(r, gr, b, out h, out s, out v);
      // how much of a pink this pixel is (1 in the middle of the range, 0 outside), and how much of a lilac
      double pink = h >= 180 ? Ramp(h, 283, 298) : 1 - Ramp(h, 8, 24);
      double lilac = keepLilac ? 0 : Ramp(h, 236, 252) * (1 - Ramp(h, 283, 298));
      // nearly grey pixels have no colour to change
      double col = Ramp(s, 0.07, 0.17);
      pink *= col; lilac *= col;
      if (pink <= 0 && lilac <= 0) continue;
      double nh = h, ns = s, nv = v;
      if (pink >= lilac) {
        // the pinks keep their order among themselves: a rose stays a little apart from a magenta
        double off = h >= 180 ? (h - 335) : (h + 25);
        nh = 180 + off * 0.12;
        double light = Ramp(v, 0.45, 0.8); ns = Math.Min(1, s * (1 + 0.45 * light)); nv = v * (1 - 0.22 * light);
        double tr, tg, tb; ToRgb(((nh % 360) + 360) % 360, Math.Min(1, ns), nv, out tr, out tg, out tb);
        r = r + (tr - r) * pink; gr = gr + (tg - gr) * pink; b = b + (tb - b) * pink;
      } else {
        nh = 146 + (h - 268) * 0.15;
        ns = s * 0.78; nv = Math.Min(1, v * 1.03);
        double tr, tg, tb; ToRgb(((nh % 360) + 360) % 360, Math.Min(1, ns), nv, out tr, out tg, out tb);
        r = r + (tr - r) * lilac; gr = gr + (tg - gr) * lilac; b = b + (tb - b) * lilac;
      }
      p[i] = (byte)Math.Round(Math.Max(0, Math.Min(1, b)) * 255); p[i + 1] = (byte)Math.Round(Math.Max(0, Math.Min(1, gr)) * 255); p[i + 2] = (byte)Math.Round(Math.Max(0, Math.Min(1, r)) * 255);
    }
    Marshal.Copy(p, 0, d.Scan0, p.Length); bmp.UnlockBits(d);
    return bmp;
  }
}
"@
}
New-Item -ItemType Directory -Force $Dst | Out-Null
$n = 0
foreach ($f in (Get-ChildItem $Src -Filter *.png | Sort-Object Name)) {
  $name = $f.BaseName
  if ($Only.Count -gt 0 -and $Only -notcontains $name) { continue }
  if ($Skip | Where-Object { $name -like $_ }) { continue }
  $img = [System.Drawing.Image]::FromFile($f.FullName)
  $out = [Skob2]::Recolor($img, [bool]$KeepLilac); $img.Dispose()
  $out.Save((Join-Path $Dst $f.Name), [System.Drawing.Imaging.ImageFormat]::Png); $out.Dispose(); $n++
}
"$n pictures recoloured -> $Dst"

