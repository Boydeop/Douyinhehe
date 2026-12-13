param([string]$Evidence = (Join-Path ([System.IO.Path]::GetTempPath()) 'douyin-checked-tests'))
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'checked.ps1')
New-Item -ItemType Directory -Force -Path $Evidence | Out-Null
$log = Join-Path $Evidence 'synthetic-compiler.log'
$longPath = 'PATH=' + ('C:\extremely-long-build-tool-path;' * 3000) + ' cuối đường dẫn 🦀'
$raw = @($longPath) + (1..50 | ForEach-Object { "compiler context $_ " + ('mô tả 🦀 % ' * 12) }) + @('fatal error: FreeType header missing; preserve this actual tail', 'native exit code remains 7')
$raw | Set-Content -LiteralPath $log -Encoding utf8
$annotations = @(Write-DouyinFailureAnnotations 'Compiler Unicode regression' 7 $log 6>&1)
if ($annotations.Count -lt 2 -or $annotations.Count -gt 12) { throw "Expected bounded multiple annotations; got $($annotations.Count)" }
foreach ($annotation in $annotations) {
    $text = $annotation.ToString()
    $bytes = [System.Text.Encoding]::UTF8.GetByteCount($text)
    if ($bytes -gt 3500) { throw "Oversized annotation: $bytes UTF-8 bytes" }
    if ($text.Contains([char]0xfffd)) { throw 'Trimming damaged Unicode' }
    if ($text -notmatch '^::error title=') { throw 'Missing diagnostic annotation' }
}
$combined = ($annotations | ForEach-Object { $_.ToString() }) -join "`n"
if (-not $combined.Contains('fatal error: FreeType header missing')) { throw 'Actual compiler tail was lost' }
if (-not $combined.Contains('(exit 7)')) { throw 'Native exit code was lost' }
if ((Get-Content -LiteralPath $log -Raw).Length -lt $longPath.Length) { throw 'Full raw log was modified' }
$shell = [System.Environment]::ProcessPath
Invoke-DouyinChecked 'Native success regression' { & $shell -NoLogo -NoProfile -Command 'exit 0' } $Evidence
$failed = $false
try {
    Invoke-DouyinChecked 'Native exit regression' { & $shell -NoLogo -NoProfile -Command "Write-Output 'actual compiler tail'; exit 7" } $Evidence 6>$null
} catch {
    if ($_ -notmatch 'Native exit regression failed;') { throw }
    $failed = $true
}
if (-not $failed) { throw 'Native failure was swallowed' }
$previousNativePreference = $PSNativeCommandUseErrorActionPreference
try {
    $PSNativeCommandUseErrorActionPreference = $true
    $nativeAnnotations = @(& {
        try {
            Invoke-DouyinChecked 'Native throw regression' { & $shell -NoLogo -NoProfile -Command 'exit 9' } $Evidence
        } catch {
            if ($_ -notmatch 'Native throw regression failed;') { throw }
        }
    } 6>&1)
    if (-not (($nativeAnnotations | ForEach-Object { $_.ToString() }) -join "`n").Contains('(exit 9)')) {
        throw 'Native exception lost its original exit code'
    }
} finally { $PSNativeCommandUseErrorActionPreference = $previousNativePreference }
Write-Host "Checked helper regressions passed: $($annotations.Count) bounded Unicode annotations, actual tail and native failure preserved."
