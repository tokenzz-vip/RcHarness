# Build in Cargo's OUT_DIR using Windows PowerShell and the Windows SDK.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$rc = (Get-Command rc.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
if (-not $rc) {
    $sdk = $env:WindowsSdkDir
    if (-not $sdk) {
        $sdk = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots').KitsRoot10
    }
    $rc = Get-ChildItem -LiteralPath (Join-Path $sdk 'bin') -Directory |
        Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
        Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName 'x64\rc.exe' } |
        Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $rc) { throw 'Cannot find rc.exe in the Windows SDK' }
}

# Each ICO entry contains a transparent PNG rendered directly from the source.
$sizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
$source = [Drawing.Image]::FromFile($env:RCH_ICON_SOURCE)
$writer = [IO.BinaryWriter]::new([IO.File]::Create('RcHarness.ico'))
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    $offset = 6 + 16 * $sizes.Count
    foreach ($size in $sizes) {
        $bitmap = [Drawing.Bitmap]::new($size, $size)
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        $png = [IO.MemoryStream]::new()
        try {
            $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $graphics.DrawImage($source, 0, 0, $size, $size)
            $bitmap.Save($png, [Drawing.Imaging.ImageFormat]::Png)
            # A zero size byte denotes 256 pixels. Color count and reserved are zero.
            $writer.Write([byte]($size % 256))
            $writer.Write([byte]($size % 256))
            $writer.Write([uint16]0)
            $writer.Write([uint16]1)
            $writer.Write([uint16]32)
            $writer.Write([uint32]$png.Length)
            $writer.Write([uint32]$offset)
            $next = $writer.BaseStream.Position
            $writer.BaseStream.Position = $offset
            $writer.Write($png.ToArray())
            $offset += $png.Length
            $writer.BaseStream.Position = $next
        } finally {
            $png.Dispose()
            $graphics.Dispose()
            $bitmap.Dispose()
        }
    }
} finally {
    $writer.Dispose()
    $source.Dispose()
}

# GPUI loads the window class icon from resource ID 1 in the executable.
Set-Content -LiteralPath RcHarness.rc -Encoding ASCII -Value '1 ICON "RcHarness.ico"'
& $rc /nologo /fo RcHarness.res RcHarness.rc
exit $LASTEXITCODE
