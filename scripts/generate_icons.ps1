# Run with Windows PowerShell 5.1 (powershell.exe) for built-in System.Drawing support.
param(
    [string]$SvgPath = (Join-Path $PSScriptRoot "..\assets\icons\peek-logo.svg"),
    [string]$OutDir  = (Join-Path $PSScriptRoot "..\assets\icons")
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$edge = Get-Item "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", "C:\Program Files\Microsoft\Edge\Application\msedge.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $edge) { throw "msedge.exe not found for SVG rasterization" }

$SvgPath = (Resolve-Path $SvgPath).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path

$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("peek_icon_" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tempDir | Out-Null

try {
    $svgContent = [System.IO.File]::ReadAllText($SvgPath, [System.Text.Encoding]::UTF8)
    $wrapperPath = Join-Path $tempDir "render.html"
    $html = @"
<!doctype html>
<html>
<head>
<meta charset="utf-8"/>
<style>
  html, body { margin: 0; padding: 0; width: 512px; height: 512px; overflow: hidden; background: transparent !important; }
  svg { display: block; width: 512px; height: 512px; }
</style>
</head>
<body>$svgContent</body>
</html>
"@
    [System.IO.File]::WriteAllText($wrapperPath, $html, [System.Text.Encoding]::UTF8)

    $png512 = Join-Path $OutDir "peek-512.png"
    $fileUrl = "file:///" + ($wrapperPath -replace '\\', '/')
    $userData = Join-Path $tempDir "edge_profile"
    $args = @(
        "--headless=new",
        "--disable-gpu",
        "--user-data-dir=$userData",
        "--default-background-color=00000000",
        "--hide-scrollbars",
        "--force-device-scale-factor=1",
        "--window-size=512,512",
        "--screenshot=$png512",
        $fileUrl
    )
    $proc = Start-Process -FilePath $edge.FullName -ArgumentList $args -Wait -PassThru -NoNewWindow
    if ($proc.ExitCode -ne 0 -or -not (Test-Path $png512)) {
        throw "Edge screenshot failed (exit=$($proc.ExitCode))"
    }

    function Resize-Png([System.Drawing.Bitmap]$src, [int]$size) {
        $dst = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $g = [System.Drawing.Graphics]::FromImage($dst)
        try {
            $g.Clear([System.Drawing.Color]::Transparent)
            $g.CompositingMode = [System.Drawing.Drawing2D.CompositingMode]::SourceOver
            $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
            $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
            $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $g.DrawImage($src, 0, 0, $size, $size)
        } finally {
            $g.Dispose()
        }
        return $dst
    }

    function ConvertTo-DibBytes([System.Drawing.Bitmap]$bmp) {
        $w = $bmp.Width
        $h = $bmp.Height
        $andStride = [int]([math]::Ceiling($w / 32.0) * 4)
        $xorLen = $w * $h * 4
        $andLen = $andStride * $h
        $ms = New-Object System.IO.MemoryStream
        $bw = New-Object System.IO.BinaryWriter($ms)
        # BITMAPINFOHEADER (40 bytes), height is doubled (XOR + AND masks)
        $bw.Write([uint32]40)
        $bw.Write([int32]$w)
        $bw.Write([int32]($h * 2))
        $bw.Write([uint16]1)
        $bw.Write([uint16]32)
        $bw.Write([uint32]0)
        $bw.Write([uint32]($xorLen + $andLen))
        $bw.Write([int32]0)
        $bw.Write([int32]0)
        $bw.Write([uint32]0)
        $bw.Write([uint32]0)
        # Bottom-up BGRA pixels
        for ($y = $h - 1; $y -ge 0; $y--) {
            for ($x = 0; $x -lt $w; $x++) {
                $c = $bmp.GetPixel($x, $y)
                $bw.Write([byte]$c.B)
                $bw.Write([byte]$c.G)
                $bw.Write([byte]$c.R)
                $bw.Write([byte]$c.A)
            }
        }
        # AND mask (1 bit = transparent when alpha == 0)
        for ($y = $h - 1; $y -ge 0; $y--) {
            $rowBytes = New-Object byte[] $andStride
            for ($x = 0; $x -lt $w; $x++) {
                if ($bmp.GetPixel($x, $y).A -eq 0) {
                    $byteIdx = [int][math]::Floor($x / 8)
                    $bitMask = [byte](0x80 -shr ($x % 8))
                    $rowBytes[$byteIdx] = $rowBytes[$byteIdx] -bor $bitMask
                }
            }
            $bw.Write($rowBytes)
        }
        $bw.Flush()
        return ,$ms.ToArray()
    }

    function ConvertTo-PngBytes([System.Drawing.Bitmap]$bmp) {
        $ms = New-Object System.IO.MemoryStream
        $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        return ,$ms.ToArray()
    }

    $src = [System.Drawing.Bitmap]::new($png512)
    try {
        # Pixel sanity checks on 512x512 master
        $corner = $src.GetPixel(0, 0)
        $body   = $src.GetPixel(256, 60)
        $center = $src.GetPixel(275, 256)
        Write-Output "peek-512 corner=(0,0) RGBA=($($corner.R),$($corner.G),$($corner.B),$($corner.A))"
        Write-Output "peek-512 body=(256,60) RGBA=($($body.R),$($body.G),$($body.B),$($body.A))"
        Write-Output "peek-512 play=(275,256) RGBA=($($center.R),$($center.G),$($center.B),$($center.A))"
        if ($corner.A -ne 0) { throw "Expected transparent outer corner on peek-512.png, got alpha=$($corner.A)" }
        if ($body.A -ne 255 -or $body.R -lt 220 -or $body.G -lt 215 -or $body.B -lt 205) { throw "Unexpected body porcelain pixel: $body" }
        if ($center.A -ne 255 -or $center.G -le $center.R -or $center.G -le $center.B) { throw "Unexpected center sage play pixel: $center" }

        $png256 = Join-Path $OutDir "peek-256.png"
        $png64  = Join-Path $OutDir "peek-64.png"

        $sizes = @(16, 24, 32, 48, 64, 128, 256)
        $entries = @()
        foreach ($sz in $sizes) {
            $bmp = Resize-Png $src $sz
            try {
                if ($sz -eq 256) {
                    $bmp.Save($png256, [System.Drawing.Imaging.ImageFormat]::Png)
                    $data = ConvertTo-PngBytes $bmp
                } elseif ($sz -eq 64) {
                    $bmp.Save($png64, [System.Drawing.Imaging.ImageFormat]::Png)
                    $c64 = $bmp.GetPixel(0, 0)
                    Write-Output "peek-64 corner=(0,0) RGBA=($($c64.R),$($c64.G),$($c64.B),$($c64.A))"
                    if ($c64.A -ne 0) { throw "Expected transparent outer corner on peek-64.png" }
                    $data = ConvertTo-DibBytes $bmp
                } else {
                    $data = ConvertTo-DibBytes $bmp
                }
                $entries += [pscustomobject]@{ Size = $sz; Data = $data }
            } finally {
                $bmp.Dispose()
            }
        }

        $icoPath = Join-Path $OutDir "peek.ico"
        $fs = [System.IO.File]::Create($icoPath)
        $bw = New-Object System.IO.BinaryWriter($fs)
        try {
            # ICONDIR header
            $bw.Write([uint16]0)
            $bw.Write([uint16]1)
            $bw.Write([uint16]$entries.Count)
            $offset = 6 + (16 * $entries.Count)
            foreach ($e in $entries) {
                $dimByte = if ($e.Size -ge 256) { [byte]0 } else { [byte]$e.Size }
                $bw.Write($dimByte)            # width
                $bw.Write($dimByte)            # height
                $bw.Write([byte]0)             # color count
                $bw.Write([byte]0)             # reserved
                $bw.Write([uint16]1)           # planes
                $bw.Write([uint16]32)          # bit count
                $bw.Write([uint32]$e.Data.Length)
                $bw.Write([uint32]$offset)
                $offset += $e.Data.Length
            }
            foreach ($e in $entries) {
                [byte[]]$buf = $e.Data
                $bw.Write($buf, 0, $buf.Length)
            }
            $bw.Flush()
        } finally {
            $bw.Dispose()
            $fs.Dispose()
        }

        $icoLen = (Get-Item $icoPath).Length
        if ($icoLen -lt 50000) { throw "peek.ico unexpectedly small: $icoLen B" }
        Write-Output "Generated:"
        Get-Item $png512, $png256, $png64, $icoPath | ForEach-Object {
            Write-Output ("  {0} ({1} B)" -f $_.FullName, $_.Length)
        }
    } finally {
        $src.Dispose()
    }
} finally {
    Remove-Item $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
