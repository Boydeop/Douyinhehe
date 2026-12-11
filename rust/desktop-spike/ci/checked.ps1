function ConvertTo-DouyinAnnotation([string]$Text) {
    return $Text.Replace('%', '%25').Replace("`r", '%0D').Replace("`n", '%0A')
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
        $exitCode = 1
        $caught | Out-File -FilePath $log -Append -Encoding utf8
    }
    Write-Host '::endgroup::'
    if ($exitCode -ne 0 -or $caught) {
        $tail = (Get-Content -LiteralPath $log -Tail 55 -ErrorAction SilentlyContinue) -join "`n"
        if ($tail.Length -gt 12000) { $tail = $tail.Substring($tail.Length - 12000) }
        $message = ConvertTo-DouyinAnnotation "$Title failed (exit $exitCode).`n$tail"
        Write-Host "::error title=$($safe)::$message"
        throw "$Title failed; see $log and the GitHub failure annotation."
    }
}
