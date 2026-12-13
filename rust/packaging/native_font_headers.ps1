# Build-only workaround for freetype-sys 0.23.0's relative libz header path.
# Dot-source this file, then call Set-DouyinNativeFontHeaders before Cargo.
function Set-DouyinNativeFontHeaders {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$ManifestPath,
        [Parameter(Mandatory)][string]$Evidence,
        [ValidateSet('x86_64-pc-windows-msvc')][string]$Target = 'x86_64-pc-windows-msvc',
        [string[]]$Features = @()
    )
    $manifest = [IO.Path]::GetFullPath($ManifestPath)
    New-Item -ItemType Directory -Force $Evidence | Out-Null
    $metadataErrors = Join-Path $Evidence 'NATIVE_FONT_HEADERS_METADATA.stderr'
    $metadataArgs = @('metadata','--locked','--format-version','1','--filter-platform',$Target,'--manifest-path',$manifest)
    if ($Features.Count -gt 0) { $metadataArgs += @('--features',($Features -join ',')) }
    $json = @(& cargo @metadataArgs 2> $metadataErrors)
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) {
        $tail = (Get-Content -LiteralPath $metadataErrors -Tail 35 -ErrorAction SilentlyContinue) -join "`n"
        if ($tail.Length -gt 8000) { $tail = $tail.Substring($tail.Length-8000) }
        throw "Font-header Cargo metadata failed (exit $exitCode): $tail"
    }
    $metadata = ($json -join "`n") | ConvertFrom-Json
    $freetype = @($metadata.packages | Where-Object { $_.name -eq 'freetype-sys' -and $_.version -eq '0.23.0' })
    $zlib = @($metadata.packages | Where-Object { $_.name -eq 'libz-sys' -and $_.version -eq '1.1.33' })
    if ($freetype.Count -ne 1 -or $zlib.Count -ne 1) { throw 'Expected locked freetype-sys 0.23.0 and libz-sys 1.1.33.' }
    $ftNode = @($metadata.resolve.nodes | Where-Object { $_.id -eq $freetype[0].id })
    $zNode = @($metadata.resolve.nodes | Where-Object { $_.id -eq $zlib[0].id })
    if ($ftNode.Count -ne 1 -or $zNode.Count -ne 1 -or @($ftNode[0].deps | Where-Object { $_.pkg -eq $zlib[0].id }).Count -ne 1 -or $ftNode[0].features -notcontains 'bundled') {
        throw 'Locked bundled FreeType must resolve directly to the selected stock zlib.'
    }
    $zFeatures = @($zNode[0].features)
    if (($zFeatures -contains 'zlib-ng' -or $zFeatures -contains 'zlib-ng-no-cmake-experimental-community-maintained') -and $zFeatures -notcontains 'stock-zlib') {
        throw 'zlib-ng headers cannot be replaced by stock zlib headers.'
    }
    $ftRoot = Split-Path -Parent $freetype[0].manifest_path
    $ftHeader = Get-Content -Raw -LiteralPath (Join-Path $ftRoot 'freetype2/include/freetype/freetype.h')
    foreach ($part in @(@('MAJOR','2'),@('MINOR','13'),@('PATCH','2'))) {
        if ($ftHeader -notmatch "(?m)^#define\s+FREETYPE_$($part[0])\s+$($part[1])\s*$") { throw 'Expected unchanged FreeType 2.13.2 sources.' }
    }
    $pngHeader = Get-Content -Raw -LiteralPath (Join-Path $ftRoot 'libpng/png.h')
    if ($pngHeader -notmatch '#define\s+PNG_LIBPNG_VER_STRING\s+"1\.6\.44"') { throw 'Expected unchanged bundled libpng 1.6.44.' }
    $headers = Join-Path (Split-Path -Parent $zlib[0].manifest_path) 'src/zlib'
    $provenance = @()
    foreach ($item in @(
        @('zlib.h','2c404dcaa08709c2a129aea18f3dad4fb5acc5cb52ef12b6223bf8e78c195801'),
        @('zconf.h','1e91041e94e3f13a12b770be849c4c674e37caddf94e37acddf853bb54a09adf')
    )) {
        $path = Join-Path $headers $item[0]
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing locked stock-zlib header: $path" }
        $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant()
        if ($sha -cne $item[1]) { throw "Locked stock-zlib header differs: $path" }
        $provenance += [ordered]@{path=$path;sha256=$sha}
    }
    # cc 1.13 uses shlex only with this explicit parser switch. Forward slashes
    # avoid treating Windows backslashes as escapes; quotes keep spaces in one /I.
    $includePath = [IO.Path]::GetFullPath($headers).Replace('\','/')
    if ($includePath.Contains('"')) { throw 'Header path cannot contain a quote.' }
    $includeFlag = '/I"' + $includePath + '"'
    $name = 'CFLAGS_x86_64_pc_windows_msvc'
    $previousFlags = [Environment]::GetEnvironmentVariable($name,'Process')
    $previousParser = [Environment]::GetEnvironmentVariable('CC_SHELL_ESCAPED_FLAGS','Process')
    $flags = if ($previousFlags -and $previousFlags.Contains($includeFlag)) { $previousFlags } elseif ($previousFlags) { $previousFlags + ' ' + $includeFlag } else { $includeFlag }
    $record = [ordered]@{
        schema='douyin/native-font-headers@1';target=$Target;manifest=$manifest
        freetype_sys='0.23.0';freetype='2.13.2';libpng='1.6.44';libz_sys='1.1.33';libz_features=$zFeatures
        freetype_manifest=$freetype[0].manifest_path;libz_manifest=$zlib[0].manifest_path;headers=$provenance
        target_flags_name=$name;previous_target_flags=$previousFlags;target_flags=$flags;previous_parser=$previousParser;parser='true'
    }
    $lock = Join-Path (Split-Path -Parent $manifest) 'Cargo.lock'
    if (Test-Path -LiteralPath $lock) { $record.lock_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $lock).Hash.ToLowerInvariant() }
    $record | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8 (Join-Path $Evidence 'NATIVE_FONT_HEADERS.json')
    [Environment]::SetEnvironmentVariable($name,$flags,'Process')
    [Environment]::SetEnvironmentVariable('CC_SHELL_ESCAPED_FLAGS','true','Process')
    Write-Host "Native font headers: FreeType 2.13.2 / libpng 1.6.44 / locked stock libz-sys 1.1.33 at $includePath"
    return [pscustomobject]$record
}
