param([string]$Src = "ui/art/icons", [string]$Dst = "icons/taskbar")
# The owner's pictures for the buttons on the window's preview in the Windows taskbar
# (task-prev.png, task-play.png, task-pause.png, task-next.png, 64 px), made small:
# Windows shows such a button at 16 px, and bigger on a screen that is scaled
# (20 px at 125 %, 24 px at 150 %, 32 px at 200 %). src/taskbar.rs carries these
# files inside the app. Run again after the owner changes a picture.
Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force $Dst | Out-Null
$made = 0
foreach ($name in 'prev', 'play', 'pause', 'next') {
  $from = [System.Drawing.Image]::FromFile((Resolve-Path (Join-Path $Src "task-$name.png")).Path)
  foreach ($size in 16, 20, 24, 32, 48) {
    $small = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($small)
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'; $g.CompositingQuality = 'HighQuality'
    $wrap = New-Object System.Drawing.Imaging.ImageAttributes
    $wrap.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
    $g.DrawImage($from, (New-Object System.Drawing.Rectangle 0, 0, $size, $size), 0, 0, $from.Width, $from.Height, [System.Drawing.GraphicsUnit]::Pixel, $wrap)
    $g.Dispose()
    $small.Save((Join-Path (Resolve-Path $Dst).Path "$name-$size.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $small.Dispose(); $made++
  }
  $from.Dispose()
}
"$made pictures -> $Dst"
