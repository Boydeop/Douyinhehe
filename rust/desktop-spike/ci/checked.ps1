function ConvertTo-DouyinAnnotation([string]$Text) {
    return $Text.Replace('%', '%25').Replace("`r", '%0D').Replace("`n", '%0A')
}

function Get-DouyinAnnotationBytes([string]$Text) {
    return [System.Text.Encoding]::UTF8.GetByteCount((ConvertTo-DouyinAnnotation $Text))
}

# Bound encoded UTF-8, including GitHub's percent/newline escaping. Grapheme
# boundaries keep Vietnamese text and surrogate pairs intact when trimming.
function Get-DouyinBoundedText {
    param([string]$Text, [int]$Budget, [switch]$FromEnd)
    if ((Get-DouyinAnnotationBytes $Text) -le $Budget) { return $Text }
    $indices = [System.Globalization.StringInfo]::ParseCombiningCharacters($Text)
    $builder = [System.Text.StringBuilder]::new()
    $used = 0
    if ($FromEnd) {
        for ($i = $indices.Length - 1; $i -ge 0; $i--) {
            $end = if ($i + 1 -lt $indices.Length) { $indices[$i + 1] } else { $Text.Length }
            $element = $Text.Substring($indices[$i], $end - $indices[$i])
            $size = Get-DouyinAnnotationBytes $element
            if ($used + $size -gt $Budget) { break }
            [void]$builder.Insert(0, $element)
            $used += $size
        }
    } else {
        for ($i = 0; $i -lt $indices.Length; $i++) {
            $end = if ($i + 1 -lt $indices.Length) { $indices[$i + 1] } else { $Text.Length }
            $element = $Text.Substring($indices[$i], $end - $indices[$i])
            $size = Get-DouyinAnnotationBytes $element
            if ($used + $size -gt $Budget) { break }
            [void]$builder.Append($element)
            $used += $size
        }
    }
    return $builder.ToString()
}

function Write-DouyinFailureAnnotations {
    param([string]$Title, [int]$ExitCode, [string]$Log)
    $safe = ($Title -replace '[^A-Za-z0-9_-]', '-')
    if ($safe.Length -gt 80) { $safe = $safe.Substring(0, 80) }
    $chunks = [System.Collections.Generic.List[string]]::new()
    $current = ''
    foreach ($line in @(Get-Content -LiteralPath $Log -Tail 80 -ErrorAction SilentlyContinue)) {
        $bounded = [string]$line
        if ((Get-DouyinAnnotationBytes $bounded) -gt 1100) {
            $head = Get-DouyinBoundedText $bounded 500
            $tail = Get-DouyinBoundedText $bounded 500 -FromEnd
            $bounded = "$head ... [long line shortened; full text in log] ... $tail"
        }
        $candidate = if ($current.Length) { "$current`n$bounded" } else { $bounded }
        if ((Get-DouyinAnnotationBytes $candidate) -gt 2300 -and $current.Length) {
            $chunks.Add($current)
            $current = $bounded
        } else { $current = $candidate }
    }
    if ($current.Length) { $chunks.Add($current) }
    if (-not $chunks.Count) { $chunks.Add('[No captured output; inspect full step log.]') }
    # Preserve the most recent diagnostics and bound total annotation count.
    $first = [Math]::Max(0, $chunks.Count - 12)
    $header = Get-DouyinBoundedText "$Title failed (exit $ExitCode). Full log: $Log" 400
    for ($i = $first; $i -lt $chunks.Count; $i++) {
        $part = $i - $first + 1
        $count = $chunks.Count - $first
        $message = ConvertTo-DouyinAnnotation "$header`nDiagnostic tail part $part/$count`n$($chunks[$i])"
        Write-Host "::error title=$safe-part-$part-of-$count::$message"
    }
}

function Invoke-DouyinChecked {
    param([string]$Title, [scriptblock]$Command, [string]$Evidence)
    $safe = $Title -replace '[^A-Za-z0-9_-]', '-'
    $log = Join-Path $Evidence "$safe.log"
    Write-Host "::group::$Title"
    $exitCode = 0
    $caught = $null
    try {
        & $Command 2>&1 | Tee-Object -FilePath $log
        $exitCode = $LASTEXITCODE
    } catch {
        $caught = $_.ToString()
        $nativeExit = $_.Exception.PSObject.Properties['ExitCode']
        $exitCode = if ($null -ne $nativeExit) { [int]$nativeExit.Value } else { 1 }
        $caught | Out-File -FilePath $log -Append -Encoding utf8
    }
    Write-Host '::endgroup::'
    if ($exitCode -ne 0 -or $caught) {
        Write-DouyinFailureAnnotations $Title $exitCode $log
        throw "$Title failed; see $log and the GitHub failure annotations."
    }
}
