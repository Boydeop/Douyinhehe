param([string]$Evidence = (Join-Path $PSScriptRoot '..\evidence-windows'))
$ErrorActionPreference = 'Stop'
$env:PYTHONUTF8 = '1'
$manifest = Join-Path $PSScriptRoot '..\Cargo.toml'
New-Item -ItemType Directory -Force -Path $Evidence | Out-Null
$Evidence = (Resolve-Path $Evidence).Path
if (-not $env:LIBCLANG_PATH -and (Test-Path 'C:\Program Files\LLVM\bin\libclang.dll')) {
    $env:LIBCLANG_PATH = 'C:\Program Files\LLVM\bin'
}
foreach ($tool in @('cargo', 'ffmpeg', 'ffprobe')) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "Missing required tool: $tool" }
}
& cargo fmt --manifest-path $manifest --check
if ($LASTEXITCODE -ne 0) { throw 'Formatting failed' }
& cargo clippy --manifest-path $manifest --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { throw 'Clippy failed' }
& cargo test --manifest-path $manifest -- --test-threads=1
if ($LASTEXITCODE -ne 0) { throw 'Playback integration tests failed' }
$first = Join-Path $Evidence 'Vietnamese đậm dấu first.mp4'
$second = Join-Path $Evidence 'second clip.mp4'
foreach ($item in @(@($first, 440), @($second, 880))) {
    & ffmpeg -v error -nostdin -y -f lavfi -i 'testsrc2=size=320x180:rate=30:duration=6' -f lavfi -i "sine=frequency=$($item[1]):sample_rate=48000:duration=6" -c:v mpeg4 -threads 1 -q:v 4 -c:a aac $item[0]
    if ($LASTEXITCODE -ne 0) { throw 'Fixture generation failed' }
}
& cargo build --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw 'Native spike build failed' }
$metadata = & cargo metadata --manifest-path $manifest --format-version 1 --no-deps | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
$binary = Join-Path $metadata.target_directory 'debug\douyinhehe-desktop-spike.exe'
$env:SPIKE_SCREENSHOT_DIR = $Evidence
$env:FFMPEG = (Get-Command ffmpeg).Source
$env:FFPROBE = (Get-Command ffprobe).Source
& $binary --audio-null --ui-smoke $first $second 2>&1 | Tee-Object -FilePath (Join-Path $Evidence 'native-smoke.log')
if ($LASTEXITCODE -ne 0) { throw 'Native embedded playback smoke failed' }
$screenshots = @(Get-ChildItem $Evidence -Filter 'embedded-*.png')
if ($screenshots.Count -lt 2) { throw 'Native renderer did not return both screenshots' }
Write-Host 'Native Windows/null-sink smoke passed. Audible hardware audio acceptance is still required.'
