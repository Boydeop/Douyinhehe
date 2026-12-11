param([string]$Evidence = (Join-Path $PSScriptRoot '..\evidence-windows'))
$ErrorActionPreference = 'Stop'
$env:PYTHONUTF8 = '1'
$manifest = Join-Path $PSScriptRoot '..\Cargo.toml'
New-Item -ItemType Directory -Force -Path $Evidence | Out-Null
$Evidence = (Resolve-Path $Evidence).Path
. (Join-Path $PSScriptRoot 'checked.ps1')
if (-not $env:LIBCLANG_PATH -and (Test-Path 'C:\Program Files\LLVM\bin\libclang.dll')) {
    $env:LIBCLANG_PATH = 'C:\Program Files\LLVM\bin'
}
foreach ($tool in @('cargo', 'ffmpeg', 'ffprobe')) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "Missing required tool: $tool" }
}
Invoke-DouyinChecked 'Playback formatting' { & cargo fmt --manifest-path $manifest --check } $Evidence
Invoke-DouyinChecked 'Playback clippy' { & cargo clippy --manifest-path $manifest --all-targets -- -D warnings } $Evidence
Invoke-DouyinChecked 'Playback integration tests' { & cargo test --manifest-path $manifest -- --test-threads=1 } $Evidence
$first = Join-Path $Evidence 'Vietnamese đậm dấu first.mp4'
$second = Join-Path $Evidence 'second clip.mp4'
foreach ($item in @(@($first, 440), @($second, 880))) {
    Invoke-DouyinChecked "Fixture $($item[1])" { & ffmpeg -v error -nostdin -y -f lavfi -i 'testsrc2=size=320x180:rate=30:duration=6' -f lavfi -i "sine=frequency=$($item[1]):sample_rate=48000:duration=6" -c:v mpeg4 -threads 1 -q:v 4 -c:a aac $item[0] } $Evidence
}
Invoke-DouyinChecked 'Native spike build' { & cargo build --manifest-path $manifest } $Evidence
$metadata = & cargo metadata --manifest-path $manifest --format-version 1 --no-deps | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
$binary = Join-Path $metadata.target_directory 'debug\douyinhehe-desktop-spike.exe'
$env:SPIKE_SCREENSHOT_DIR = $Evidence
$env:FFMPEG = (Get-Command ffmpeg).Source
$env:FFPROBE = (Get-Command ffprobe).Source
Invoke-DouyinChecked 'Native embedded playback smoke' { & $binary --audio-null --ui-smoke $first $second } $Evidence
$screenshots = @(Get-ChildItem $Evidence -Filter 'embedded-*.png')
if ($screenshots.Count -lt 2) { Write-Host "::error::Native renderer returned $($screenshots.Count) screenshot(s); expected at least two."; throw 'Native renderer did not return both screenshots' }
Write-Host 'Native Windows/null-sink smoke passed. Audible hardware audio acceptance is still required.'
