#requires -Version 7.4
[CmdletBinding()]
param(
    [string]$WorkRoot = (Join-Path $env:TEMP 'DouyinheheRustBuild'),
    [string]$OutputRoot = (Join-Path $PSScriptRoot '../../dist/rust-windows')
)
$ErrorActionPreference = 'Stop'
$startLocation = Get-Location
$environmentBefore = @{}
foreach ($name in @('PATH','CARGO_TARGET_DIR','OPENCV_INCLUDE_PATHS','OPENCV_LINK_PATHS','OPENCV_LINK_LIBS','LIBCLANG_PATH','PYTHONPATH','PYTHONHOME','DOUYINHEHE_F2_ENGINE','RUST_ANYTHING_MODE','RUST_ANYTHING_UNIT_DOMAIN','ORT_DYLIB_PATH','DOUYINHEHE_HOME','FFMPEG','FFPROBE','UI_AUDIT_SCREENSHOTS','DOUYINHEHE_FONT','RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','CC','CXX','CFLAGS_x86_64_pc_windows_msvc','CC_SHELL_ESCAPED_FLAGS','DOUYINHEHE_CT2_BRIDGE','DOUYINHEHE_ASR_MATH_RUNTIME')) {
    $environmentBefore[$name] = [Environment]::GetEnvironmentVariable($name,'Process')
}
Set-StrictMode -Version Latest
$Repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$WorkRoot = [IO.Path]::GetFullPath($WorkRoot)
$OutputRoot = [IO.Path]::GetFullPath($OutputRoot)
$Bundle = Join-Path $OutputRoot 'DouyinhehePro-Rust'
$Evidence = Join-Path $OutputRoot 'evidence'
$Cache = Join-Path $WorkRoot 'downloads'
@($WorkRoot, $OutputRoot, $Evidence, $Cache) | ForEach-Object { New-Item -ItemType Directory -Force $_ | Out-Null }
. (Join-Path $PSScriptRoot '../desktop-spike/ci/checked.ps1')
. (Join-Path $PSScriptRoot 'native_font_headers.ps1')
$script:NativeCommandIndex = 0
function Invoke-Native([string]$File, [string[]]$Arguments) {
    $script:NativeCommandIndex += 1
    $operation = if ($Arguments.Count -gt 0) { $Arguments[0] } else { 'run' }
    $title = "packaging-$($script:NativeCommandIndex.ToString('0000'))-$([IO.Path]::GetFileNameWithoutExtension($File))-$operation"
    Write-Host "Native command: $File $($Arguments -join ' ')"
    # Reuse the checked process contract: merge native stdout/stderr into Tee,
    # preserve its exit code, retain a per-command file and annotate its tail.
    Invoke-DouyinChecked -Title $title -Command { & $File @Arguments } -Evidence $Evidence
}
function Fetch([string]$Url, [string]$File, [string]$Sha256) {
    if (-not (Test-Path -LiteralPath $File)) { Invoke-WebRequest -Uri $Url -OutFile $File }
    if ($Sha256 -and (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant() -ne $Sha256) { throw "SHA256 mismatch: $File" }
    return $File
}
function Extract-Zip([string]$Archive, [string]$Directory) {
    New-Item -ItemType Directory -Force $Directory | Out-Null
    [IO.Compression.ZipFile]::ExtractToDirectory($Archive, $Directory, $true)
}
function Copy-Tree([string]$From, [string]$To) {
    if (-not (Test-Path -LiteralPath $From)) { throw "Missing redistribution source: $From" }
    New-Item -ItemType Directory -Force $To | Out-Null
    Copy-Item -LiteralPath $From -Destination $To -Recurse -Force
}
function Copy-Licenses([string]$From, [string]$To) {
    $base = [IO.Path]::GetFullPath($From)
    Get-ChildItem -LiteralPath $base -Recurse -File | Where-Object { $_.Name -match '(LICENSE|LICENCE|COPYING|NOTICE|THIRD.?PARTY|EULA|(^|[_-])OFL([_.-]|$)|^(FTL|GPLv2)\.TXT$)' } | ForEach-Object {
        $relative = [IO.Path]::GetRelativePath($base, $_.FullName)
        $destination = Join-Path $To $relative
        New-Item -ItemType Directory -Force ([IO.Path]::GetDirectoryName($destination)) | Out-Null
        Copy-Item -LiteralPath $_.FullName -Destination $destination -Force
    }
}
function Convert-DouyinComparableWindowsPath([string]$Path) {
    # Only assertion-side Win32 spelling equivalence; retain raw provenance.
    if ($Path.StartsWith('\\?\UNC\',[StringComparison]::OrdinalIgnoreCase)) { return '\\' + $Path.Substring(8) }
    if ($Path -cmatch '^\\\\\?\\[A-Za-z]:\\') { return $Path.Substring(4) }
    return $Path
}

function Copy-DouyinCt2Runtime([string]$Source, [string]$Destination) {
    $metadata = Get-Content -Raw -LiteralPath (Join-Path $Source 'ct2-runtime.json') | ConvertFrom-Json
    if ($metadata.schema -ne 'douyinhehe/ct2-runtime@1' -or $metadata.ctranslate2_version -ne '4.9.1' -or $metadata.bridge_abi_version -ne 2 -or $metadata.python_runtime_required -ne $false) { throw 'Unexpected native CT2 runtime identity or Python dependency.' }
    $dlls = @('ctranslate2.dll','libiomp5md.dll','cudnn64_9.dll')
    $engineNames = @($metadata.engine_files.PSObject.Properties.Name)
    if ($engineNames.Count -ne $dlls.Count -or @($engineNames | Where-Object { $_ -notin $dlls }).Count -ne 0) { throw 'Native CT2 runtime component set differs.' }
    foreach ($name in $dlls) {
        $file = Get-Item -LiteralPath (Join-Path $Source $name)
        $expected = $metadata.engine_files.PSObject.Properties[$name].Value
        if ($file.Length -ne $expected.bytes -or (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName).Hash.ToLowerInvariant() -cne $expected.sha256) { throw "Native CT2 component changed: $name" }
    }
    $shim = Join-Path $Source 'douyin_ct2_bridge.dll'
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $shim).Hash.ToLowerInvariant() -cne $metadata.shim_sha256) { throw 'Native CT2 shim digest differs.' }
    $notices = Join-Path $Source 'notices'
    foreach ($notice in @('CTranslate2-LICENSE.txt','half-2.2.0-LICENSE.txt','intel-openmp-2025.3.0/LICENSE.txt','intel-openmp-2025.3.0/third-party-programs.txt','mkl-2025.3.0/LICENSE.txt','nvidia-cuDNN-9.10.2.21/License.txt')) {
        if (-not (Test-Path -LiteralPath (Join-Path $notices $notice) -PathType Leaf)) { throw "Missing native CT2 notice: $notice" }
    }
    New-Item -ItemType Directory -Force $Destination | Out-Null
    foreach ($name in ($dlls + @('douyin_ct2_bridge.dll','ct2-runtime.json'))) { Copy-Item -LiteralPath (Join-Path $Source $name) -Destination (Join-Path $Destination $name) -Force }
    Copy-Tree $notices $Destination
    if (@(Get-ChildItem -LiteralPath $Destination -Recurse -File | Where-Object { $_.Extension -in '.obj','.lib','.def','.exp','.pyd','.py','.pyc' }).Count -ne 0) { throw 'Build/Python artifacts leaked into the native CT2 runtime.' }
    return $metadata
}

function Copy-DouyinMathRuntime([string]$Source, [string]$Destination) {
    $metadata = Get-Content -Raw -LiteralPath (Join-Path $Source 'asr-math-runtime.json') | ConvertFrom-Json
    $pin = (Get-Content -Raw -LiteralPath (Join-Path $Repo 'rust/asr-math/ASSETS.json') | ConvertFrom-Json).windows_x86_64
    $name = [IO.Path]::GetFileName($pin.native_member)
    if ($metadata.schema -cne 'douyinhehe/asr-math-runtime@1' -or $metadata.numpy_version -cne '2.5.5' -or $metadata.platform -cne 'windows-x86_64' -or $metadata.python_runtime_required -ne $false -or $metadata.native_file -cne $name -or $metadata.native_sha256 -cne $pin.native_sha256 -or $metadata.wheel_sha256 -cne $pin.wheel_sha256) { throw 'Unexpected native ASR math runtime identity.' }
    $native = Get-Item -LiteralPath (Join-Path $Source $name)
    if ($native.Length -ne $metadata.native_bytes -or (Get-FileHash -Algorithm SHA256 -LiteralPath $native.FullName).Hash.ToLowerInvariant() -cne $pin.native_sha256) { throw 'Native ASR math asset changed.' }
    if (@($metadata.notices).Count -ne 2) { throw 'Missing native ASR math notices.' }
    foreach ($notice in $metadata.notices) {
        if ($notice.path -cnotmatch '^notices/[A-Za-z0-9_.-]+$') { throw 'Invalid native ASR math notice path.' }
        $file = Get-Item -LiteralPath (Join-Path $Source $notice.path)
        if ($file.Length -ne $notice.bytes -or (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName).Hash.ToLowerInvariant() -cne $notice.sha256) { throw 'Native ASR math notice changed.' }
    }
    New-Item -ItemType Directory -Force $Destination | Out-Null
    foreach ($file in @($name,'asr-math-runtime.json')) { Copy-Item -LiteralPath (Join-Path $Source $file) -Destination (Join-Path $Destination $file) -Force }
    foreach ($notice in $metadata.notices) {
        $to = Join-Path $Destination $notice.path
        New-Item -ItemType Directory -Force ([IO.Path]::GetDirectoryName($to)) | Out-Null
        Copy-Item -LiteralPath (Join-Path $Source $notice.path) -Destination $to -Force
    }
    return $metadata
}

function Test-OpenCvInstallCache([string]$Root, $Identity, [ref]$Reason) {
    try {
        $manifestPath = Join-Path $Root '.douyin-opencv-cache.json'
        if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) { throw 'No validated install manifest.' }
        $manifest = Get-Content -Raw -LiteralPath $manifestPath | ConvertFrom-Json
        if ($manifest.schema -ne 'douyin/opencv-install-cache@1') { throw 'Unknown install-cache schema.' }
        if (($manifest.identity | ConvertTo-Json -Depth 8 -Compress) -cne ($Identity | ConvertTo-Json -Depth 8 -Compress)) { throw 'Source, compiler, IPP, flags or CRT identity changed.' }
        $files = @(Get-ChildItem -LiteralPath $Root -Recurse -Force -File | Where-Object { $_.FullName -ne $manifestPath })
        if ($files.Count -ne @($manifest.files).Count) { throw 'Cached install file set changed.' }
        $paths = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        foreach ($record in $manifest.files) {
            if (-not $paths.Add([string]$record.path)) { throw 'Duplicate cached install path.' }
            $path = [IO.Path]::GetFullPath((Join-Path $Root $record.path))
            $relative = [IO.Path]::GetRelativePath($Root,$path)
            if ([IO.Path]::IsPathRooted($relative) -or $relative -eq '..' -or $relative.StartsWith("..$([IO.Path]::DirectorySeparatorChar)")) { throw 'Cached path escapes install directory.' }
            $file = Get-Item -LiteralPath $path -Force
            if (($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or $file.Length -ne $record.bytes -or (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant() -cne $record.sha256) { throw "Cached file hash/type/size changed: $($record.path)" }
        }
        foreach ($name in @('OPENCV_COMPILE_COMMANDS.txt','OPENCV_CMAKE_CACHE.txt','OPENCV_BUILDINFO.txt','OPENCV_CRT_VERIFIED.json','OPENCV_SOURCE_LICENSE.txt')) {
            if (-not $paths.Contains(".cache-proof/$name")) { throw "Missing cached native proof: $name" }
        }
        foreach ($file in $files) {
            $relative = [IO.Path]::GetRelativePath($Root,$file.FullName).Replace('\','/')
            if (-not $paths.Contains($relative)) { throw "Unrecorded cached install file: $relative" }
        }
        $Reason.Value = 'Exact native install identity, proof and every file hash matched.'
        return $true
    } catch {
        $Reason.Value = $_.Exception.Message
        return $false
    }
}
function Write-OpenCvInstallCache([string]$Root, $Identity) {
    $manifestPath = Join-Path $Root '.douyin-opencv-cache.json'
    $files = @(Get-ChildItem -LiteralPath $Root -Recurse -Force -File | Where-Object { $_.FullName -ne $manifestPath } | Sort-Object FullName | ForEach-Object {
        if (($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw "Cannot cache native install link: $($_.FullName)" }
        [ordered]@{path=[IO.Path]::GetRelativePath($Root,$_.FullName).Replace('\','/');bytes=$_.Length;sha256=(Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant()}
    })
    [ordered]@{schema='douyin/opencv-install-cache@1';identity=$Identity;files=$files} | ConvertTo-Json -Depth 12 | Set-Content -Encoding utf8 (Join-Path $Root '.douyin-opencv-cache.json')
    $reason = ''
    if (-not (Test-OpenCvInstallCache $Root $Identity ([ref]$reason))) { throw "Native cache publication failed: $reason" }
}
$transcriptStarted = $false
try {
    if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne [Runtime.InteropServices.Architecture]::X64) { throw 'Build on Windows x64 in a Visual Studio Developer PowerShell.' }
    Start-Transcript -Path (Join-Path $Evidence 'build-transcript.txt') -Force | Out-Null
    $transcriptStarted = $true
    Set-Location $Repo
    foreach ($command in @('cl.exe','cmake.exe','ninja.exe','dumpbin.exe','cargo.exe','python.exe')) { Get-Command $command -ErrorAction Stop | Out-Null }
    Invoke-Native rustc @('--version')
    if ((& rustc --version) -notmatch '^rustc 1\.100\.1 ') { throw 'This proof pins Rust 1.100.1.' }
    # The Windows runner can inherit clang/clang++ in CC/CXX. Pin the actual
    # requested MSVC compiler for OpenCV and every Cargo cc/cxx/CMake dependency.
    # LLVM remains the bindgen parser, not the native C++ ABI/compiler selection.
    if (-not $env:VCToolsInstallDir) { throw 'VCToolsInstallDir is required from the x64 VS Developer environment.' }
    $msvcCompiler = Join-Path $env:VCToolsInstallDir 'bin/Hostx64/x64/cl.exe'
    Get-Command $msvcCompiler -ErrorAction Stop | Out-Null
    $env:CC = $msvcCompiler
    $env:CXX = $msvcCompiler
    $env:CARGO_TARGET_DIR = Join-Path $WorkRoot 'cargo-target'
    # ct2rs-sys 0.12 builds its static CTranslate2 with /MT. Align Rust and all
    # cc/cxx target glue with that policy; an explicit target keeps proc-macro
    # host builds separate. Never suppress runtime-library linker mismatches.
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
    $env:RUSTFLAGS = (($environmentBefore['RUSTFLAGS'], '-C target-feature=+crt-static') | Where-Object { $_ }) -join ' '
    $target = 'x86_64-pc-windows-msvc'
    $release = Join-Path $env:CARGO_TARGET_DIR "$target/release"
    @{target=$target;cc=$msvcCompiler;cxx=$msvcCompiler;rustflags=$env:RUSTFLAGS;opencv_static_crt_requested=$true;ctranslate2_static_crt=$true;added_linker_mismatch_suppression=$false} | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $Evidence 'CRT_POLICY.json')
    $opencvBuild = Join-Path $WorkRoot 'opencv-build-msvc-static'
    $opencvFinalInstall = Join-Path $WorkRoot 'opencv-install-msvc-static'
    $opencvStagingInstall = Join-Path $WorkRoot 'opencv-install-msvc-staging'
    $requiredIppNotices = @('ippicv-EULA.rtf','ippiw-EULA.rtf','ippicv-third-party-programs.txt')
    $opencvDefinitions = @('-DOPENCV_INCLUDE_INSTALL_PATH=include/opencv5','-DOPENCV_LICENSES_INSTALL_PATH=share/licenses/opencv5','-DBUILD_LIST=core,imgproc,geometry','-DBUILD_SHARED_LIBS=ON','-DBUILD_WITH_STATIC_CRT=ON','-DCMAKE_POLICY_DEFAULT_CMP0091:STRING=NEW','-DCMAKE_MSVC_RUNTIME_LIBRARY:STRING=MultiThreaded','-DBUILD_TESTS=OFF','-DBUILD_PERF_TESTS=OFF','-DBUILD_EXAMPLES=OFF','-DBUILD_opencv_python3=OFF','-DBUILD_opencv_python2=OFF','-DWITH_IPP=ON','-DWITH_OPENCL=ON','-DWITH_TBB=OFF','-DWITH_FFMPEG=OFF','-DWITH_V4L=OFF','-DWITH_GTK=OFF','-DWITH_QT=OFF','-DCPU_BASELINE=SSE3','-DCPU_DISPATCH=SSE4_1,SSE4_2,AVX,FP16,AVX2,AVX_VNNI,AVX512_SKX,AVX512_CLX')
    $opencvIdentity = [ordered]@{
        source_version='5.1.0';source_sha256='638c1dae7e37e45afea21aa217dc667ad7cf57acc66cdf652c074f1e0e5ad6d2';ipp_version='2026.1.0'
        target=$target;crt_policy='msvc-release-static-v1';compiler=$msvcCompiler;compiler_sha256=(Get-FileHash -Algorithm SHA256 $msvcCompiler).Hash.ToLowerInvariant()
        compiler_file_version=(Get-Item $msvcCompiler).VersionInfo.FileVersion;vctools_version=$env:VCToolsVersion;sdk_version=$env:WindowsSDKVersion
        cmake_version=(& cmake --version | Select-Object -First 1);generator='Ninja';configuration='Release';definitions=$opencvDefinitions;required_ipp_notices=$requiredIppNotices
        cflags=$env:CFLAGS;cxxflags=$env:CXXFLAGS;cppflags=$env:CPPFLAGS;ldflags=$env:LDFLAGS
    }
    $cacheReason = ''
    $opencvCacheHit = Test-OpenCvInstallCache $opencvFinalInstall $opencvIdentity ([ref]$cacheReason)
    Write-Host "OpenCV install cache hit=$opencvCacheHit : $cacheReason"
    if ($opencvCacheHit) {
        $opencvInstall = $opencvFinalInstall
        $opencvProof = Join-Path $opencvInstall '.cache-proof'
        $opencvCommands = @(Get-Content -LiteralPath (Join-Path $opencvProof 'OPENCV_COMPILE_COMMANDS.txt'))
        $opencvCacheProof = Join-Path $opencvProof 'OPENCV_CMAKE_CACHE.txt'
        foreach ($name in @('OPENCV_COMPILE_COMMANDS.txt','OPENCV_CMAKE_CACHE.txt','OPENCV_CRT_VERIFIED.json')) { Copy-Item (Join-Path $opencvProof $name) (Join-Path $Evidence $name) -Force }
    } else {
        # A partial/invalid restore is never eligible for cache publication.
        if (Test-Path -LiteralPath $opencvFinalInstall) { Remove-Item -LiteralPath $opencvFinalInstall -Recurse -Force }
        if (Test-Path -LiteralPath $opencvStagingInstall) { Remove-Item -LiteralPath $opencvStagingInstall -Recurse -Force }
        $opencvInstall = $opencvStagingInstall
        $opencvArchive = Fetch 'https://github.com/opencv/opencv/archive/refs/tags/5.1.0.tar.gz' (Join-Path $Cache 'opencv-5.1.0.tar.gz') $opencvIdentity.source_sha256
        $opencvSource = Join-Path $WorkRoot 'opencv-5.1.0'
        # An install-cache miss gets a clean source/build tree from the verified
        # archive, so stale locally modified sources/objects cannot be certified.
        if (Test-Path -LiteralPath $opencvSource) { Remove-Item -LiteralPath $opencvSource -Recurse -Force }
        if (Test-Path -LiteralPath $opencvBuild) { Remove-Item -LiteralPath $opencvBuild -Recurse -Force }
        Invoke-Native tar @('-xzf',$opencvArchive,'-C',$WorkRoot)
        Invoke-Native cmake (@('-S',$opencvSource,'-B',$opencvBuild,'-G','Ninja',"-DCMAKE_C_COMPILER=$msvcCompiler","-DCMAKE_CXX_COMPILER=$msvcCompiler",'-DCMAKE_BUILD_TYPE=Release',"-DCMAKE_INSTALL_PREFIX=$opencvInstall") + $opencvDefinitions)
        $opencvCommands = @(& ninja -C $opencvBuild -t commands)
        if ($LASTEXITCODE -ne 0) { throw 'Cannot inspect actual OpenCV compile commands.' }
        $opencvCacheProof = Join-Path $opencvBuild 'CMakeCache.txt'
        $opencvCommands | Set-Content -Encoding utf8 (Join-Path $Evidence 'OPENCV_COMPILE_COMMANDS.txt')
    }
    # The OpenCV shared-library branch does not apply BUILD_WITH_STATIC_CRT by
    # itself. CMP0091 NEW + CMAKE_MSVC_RUNTIME_LIBRARY select /MT explicitly.
    $compileCommands = @($opencvCommands | Where-Object { $_ -match '(?i)\bcl\.exe\b' -and $_ -match '\s[/-]c\s' })
    $badCompileCommands = @($compileCommands | Where-Object { $_ -notmatch '\s[/-]MT(?:\s|$)' -or $_ -match '\s[/-]MDd?(?:\s|$)' })
    if ($compileCommands.Count -eq 0 -or $badCompileCommands.Count -ne 0) {
        $sampleCommands = if ($compileCommands.Count -eq 0) { @($opencvCommands | Select-Object -First 6) } else { @($badCompileCommands | Select-Object -First 6) }
        $samples = @($sampleCommands | ForEach-Object {
            [ordered]@{prefix=$_.Substring(0,[Math]::Min($_.Length,1000));runtime_tokens=@([regex]::Matches($_,'(?i)(?:^|\s)[/-]M[DT]d?(?=\s|$)') | ForEach-Object { $_.Value.Trim() });characters=$_.Length}
        })
        $cacheLines = @(Get-Content $opencvCacheProof | Where-Object { $_ -match '^(CMAKE_(C|CXX)_COMPILER|CMAKE_(C|CXX)_FLAGS|CMAKE_MSVC_RUNTIME_LIBRARY|BUILD_WITH_STATIC_CRT|BUILD_SHARED_LIBS):' } | Select-Object -First 20)
        $diagnostic = [ordered]@{ninja_commands=$opencvCommands.Count;selected_compile_commands=$compileCommands.Count;bad_compile_commands=$badCompileCommands.Count;samples=$samples;effective_cache=$cacheLines}
        $diagnostic | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8 (Join-Path $Evidence 'OPENCV_CRT_FAILURE.json')
        $message = $diagnostic | ConvertTo-Json -Depth 6 -Compress
        if ($message.Length -gt 12000) { $message = $message.Substring(0,12000) }
        $message = $message.Replace('%','%25').Replace("`r",'%0D').Replace("`n",'%0A')
        Write-Host "::error title=OpenCV CRT command diagnostic::$message"
        throw 'OpenCV compile commands do not consistently use release /MT.'
    }
    @{opencv_msvc_compile_commands=$compileCommands.Count;all_release_static_crt=$true} | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $Evidence 'OPENCV_CRT_VERIFIED.json')
    if (-not $opencvCacheHit) {
        Invoke-Native cmake @('--build',$opencvBuild,'--parallel','2')
        Invoke-Native cmake @('--install',$opencvBuild)
        $opencvProof = Join-Path $opencvInstall '.cache-proof'
        New-Item -ItemType Directory -Force $opencvProof | Out-Null
        foreach ($name in @('OPENCV_COMPILE_COMMANDS.txt','OPENCV_CRT_VERIFIED.json')) { Copy-Item (Join-Path $Evidence $name) (Join-Path $opencvProof $name) -Force }
        Copy-Item $opencvCacheProof (Join-Path $opencvProof 'OPENCV_CMAKE_CACHE.txt')
        Copy-Item (Join-Path $opencvSource 'LICENSE') (Join-Path $opencvProof 'OPENCV_SOURCE_LICENSE.txt')
    }
    if ((Get-Content -Raw $opencvCacheProof) -notmatch '(?m)^BUILD_WITH_STATIC_CRT:BOOL=ON\r?$') { throw 'OpenCV static CRT policy was not applied.' }
    Copy-Item $opencvCacheProof (Join-Path $Evidence 'OPENCV_CMAKE_CACHE.txt') -Force
    # Certify a complete development/runtime install before publishing a cache,
    # including the three import libraries, headers, DLLs and IPP notices.
    $candidateLibs = @(Get-ChildItem $opencvInstall -Recurse -File | Where-Object { $_.Name -match '^opencv_(core|imgproc|geometry)\d+\.lib$' })
    if ($candidateLibs.Count -ne 3 -or @($candidateLibs.DirectoryName | Select-Object -Unique).Count -ne 1) { throw 'Incomplete candidate OpenCV import libraries.' }
    foreach ($library in $candidateLibs) {
        if (@(Get-ChildItem $opencvInstall -Recurse -File -Filter "$($library.BaseName).dll").Count -ne 1) { throw "Missing candidate OpenCV DLL: $($library.BaseName)" }
    }
    foreach ($header in @('core.hpp','imgproc.hpp','geometry.hpp')) {
        if (-not (Test-Path -LiteralPath (Join-Path $opencvInstall "include/opencv5/opencv2/$header") -PathType Leaf)) { throw "Missing candidate OpenCV header: $header" }
    }
    $candidateNotices = @(Get-ChildItem $opencvInstall -Recurse -Directory | Where-Object { $_.Name -eq 'opencv5' -and $_.Parent.Name -eq 'licenses' })
    if ($candidateNotices.Count -ne 1 -or @(Get-ChildItem $candidateNotices[0].FullName -Recurse -File | Where-Object { $_.Name -in $requiredIppNotices }).Count -ne 3) { throw 'Incomplete candidate OpenCV/IPP redistribution notices.' }
    # Version/IPP execution is mandatory even for a byte-verified cache restore.
    $candidateVersion = @(Get-ChildItem $opencvInstall -Recurse -Filter opencv_version.exe -File)
    if ($candidateVersion.Count -ne 1) { throw 'Missing opencv_version.exe proof tool.' }
    $buildInfo = & $candidateVersion[0].FullName --verbose
    if ($LASTEXITCODE -ne 0 -or ($buildInfo -join "`n") -notmatch '\b5\.1\.0\b' -or ($buildInfo -join "`n") -notmatch '\b2026\.1\.0\b') { throw 'OpenCV 5.1.0 / IPP 2026.1.0 proof failed.' }
    $buildInfo | Set-Content -Encoding utf8 (Join-Path $Evidence 'OPENCV_BUILDINFO.txt')
    if (-not $opencvCacheHit) {
        Copy-Item (Join-Path $Evidence 'OPENCV_BUILDINFO.txt') (Join-Path $opencvProof 'OPENCV_BUILDINFO.txt')
        Write-OpenCvInstallCache $opencvInstall $opencvIdentity
        Move-Item -LiteralPath $opencvStagingInstall -Destination $opencvFinalInstall
        $opencvInstall = $opencvFinalInstall
        $opencvProof = Join-Path $opencvInstall '.cache-proof'
    }
    Copy-Item (Join-Path $opencvInstall '.douyin-opencv-cache.json') (Join-Path $Evidence 'OPENCV_INSTALL_CACHE.json') -Force
    @{hit=$opencvCacheHit;validation=$cacheReason;final_install=$opencvFinalInstall;manifest='.douyin-opencv-cache.json'} | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $Evidence 'OPENCV_CACHE_STATUS.json')
    $libs = @(Get-ChildItem $opencvInstall -Recurse -File | Where-Object { $_.Name -match '^opencv_(core|imgproc|geometry)\d+\.lib$' })
    if ($libs.Count -ne 3 -or @($libs.DirectoryName | Select-Object -Unique).Count -ne 1) { throw 'Expected exactly three compatible OpenCV import libraries in one directory.' }
    $env:OPENCV_INCLUDE_PATHS = Join-Path $opencvInstall 'include/opencv5'
    $env:OPENCV_LINK_PATHS = $libs[0].DirectoryName
    $env:OPENCV_LINK_LIBS = ($libs | Sort-Object Name | ForEach-Object { $_.BaseName }) -join ','
    $env:LIBCLANG_PATH = 'C:/Program Files/LLVM/bin'
    if (-not (Test-Path (Join-Path $env:LIBCLANG_PATH 'libclang.dll'))) { throw 'LLVM/libclang is required.' }
    $opencvVersion = @(Get-ChildItem $opencvInstall -Recurse -Filter opencv_version.exe -File)
    if ($opencvVersion.Count -ne 1) { throw 'Missing opencv_version.exe proof tool.' }
    $opencvDlls = @(Get-ChildItem $opencvInstall -Recurse -Filter '*.dll' -File)
    $env:PATH = "$($opencvVersion[0].DirectoryName);$env:LIBCLANG_PATH;$env:PATH"
    $fontHeaders = Set-DouyinNativeFontHeaders -ManifestPath (Join-Path $Repo 'rust/app/Cargo.toml') -Evidence $Evidence -Target $target -Features @('native-models')
    Invoke-Native cargo @('build','--locked','--release','--target',$target,'--manifest-path','rust/app/Cargo.toml','--features','native-models')
    Invoke-Native cargo @('build','--locked','--release','--target',$target,'--manifest-path','rust/f2-worker/Cargo.toml')
    Invoke-Native cargo @('build','--locked','--release','--target',$target,'--manifest-path','rust/desktop-spike/Cargo.toml')
    Invoke-Native cargo @('test','--locked','--target',$target,'--manifest-path','rust/f2-worker/Cargo.toml','--features','test-fixtures')
    Invoke-Native cargo @('build','--locked','--release','--target',$target,'--manifest-path','rust/media/Cargo.toml','--bin','media_oracle')
    Invoke-Native cargo @('build','--locked','--release','--target',$target,'--manifest-path','rust/media/Cargo.toml','--features','native-asr','--bin','asr_oracle')
    $ct2Runtime = Join-Path $WorkRoot 'ct2-runtime-build'
    $ct2Cache = Join-Path $Cache 'ctranslate2'
    # The Rust build tool creates a separate /MD shim against the exact native
    # wheel DLL. Caller-buffer C ABI keeps it isolated from the app/OpenCV /MT.
    Invoke-Native cargo @('run','--locked','--release','--target',$target,'--manifest-path','rust/ct2-engine/tools/Cargo.toml','--','--output',$ct2Runtime,'--cache',$ct2Cache)
    $mathRuntime = Join-Path $WorkRoot 'asr-math-runtime-build'
    Invoke-Native cargo @('run','--locked','--release','--target',$target,'--manifest-path','rust/asr-math/tools/Cargo.toml','--','--output',$mathRuntime,'--cache',(Join-Path $Cache 'math-wheels'))
    $previousTestBridge = [Environment]::GetEnvironmentVariable('DOUYINHEHE_CT2_BRIDGE','Process')
    $previousTestMath = [Environment]::GetEnvironmentVariable('DOUYINHEHE_ASR_MATH_RUNTIME','Process')
    try {
        $env:DOUYINHEHE_CT2_BRIDGE = Join-Path $ct2Runtime 'douyin_ct2_bridge.dll'
        $env:DOUYINHEHE_ASR_MATH_RUNTIME = Join-Path $mathRuntime 'asr-math-runtime.json'
        Invoke-Native cargo @('test','--locked','--target',$target,'--manifest-path','rust/media/Cargo.toml','--features','native-asr','--lib','models::asr::tests','--','--test-threads=1')
    } finally {
        [Environment]::SetEnvironmentVariable('DOUYINHEHE_CT2_BRIDGE',$previousTestBridge,'Process')
        [Environment]::SetEnvironmentVariable('DOUYINHEHE_ASR_MATH_RUNTIME',$previousTestMath,'Process')
    }

    $ct2Evidence = Join-Path $Evidence 'ct2-engine-build'
    New-Item -ItemType Directory -Force $ct2Evidence | Out-Null
    Get-ChildItem -LiteralPath $ct2Runtime -File | Where-Object { $_.Name -match '\.(stdout|stderr)\.txt$' -or $_.Name -eq 'ct2-runtime.json' } | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $ct2Evidence -Force }

    $layoutEnv = Join-Path $WorkRoot 'layout-oracle-env'
    if (-not (Test-Path (Join-Path $layoutEnv 'Scripts/python.exe'))) { Invoke-Native python @('-m','venv',$layoutEnv) }
    $layoutPython = Join-Path $layoutEnv 'Scripts/python.exe'
    Invoke-Native $layoutPython @('-m','pip','install','--disable-pip-version-check','Pillow==12.3.0')
    $env:PYTHONPATH = Join-Path $Repo 'src'
    Remove-Item Env:DOUYINHEHE_FONT -ErrorAction SilentlyContinue
    Invoke-Native $layoutPython @('-X','utf8','rust/media/ci/verify-layout.py','--binary',(Join-Path $release 'media_oracle.exe'),'--report',(Join-Path $Evidence 'layout-platform.json'))
    $layoutReport = Get-Content -Raw (Join-Path $Evidence 'layout-platform.json') | ConvertFrom-Json
    Write-Host "::notice title=Windows CTA parity::$($layoutReport.passed)/$($layoutReport.total) exact with Pillow $($layoutReport.layout_engine)"
    Remove-Item Env:PYTHONPATH -ErrorAction SilentlyContinue
    if (Test-Path $Bundle) { Remove-Item -LiteralPath $Bundle -Recurse -Force }
    @($Bundle,(Join-Path $Bundle 'bin'),(Join-Path $Bundle 'tools'),(Join-Path $Bundle 'models/ocr'),(Join-Path $Bundle 'models/asr'),(Join-Path $Bundle 'fonts'),(Join-Path $Bundle 'licenses')) | ForEach-Object { New-Item -ItemType Directory -Force $_ | Out-Null }
    Copy-Item (Join-Path $release 'douyinhehepro.exe') (Join-Path $Bundle 'DouyinhehePro.exe')
    Copy-Item (Join-Path $release 'DouyinF2Worker.exe') (Join-Path $Bundle 'bin/DouyinF2Worker.exe')
    Copy-Item (Join-Path $release 'douyinhehe-desktop-spike.exe') (Join-Path $Bundle 'tools/native-player-smoke.exe')
    Copy-Item (Join-Path $release 'asr_oracle.exe') (Join-Path $Bundle 'native-asr-check.exe')
    $ct2Destination = Join-Path $Bundle 'native/ctranslate2'
    $ct2Manifest = Copy-DouyinCt2Runtime $ct2Runtime $ct2Destination
    $mathDestination = Join-Path $Bundle 'native/asr-math'
    $mathManifest = Copy-DouyinMathRuntime $mathRuntime $mathDestination

    $opencvDlls | ForEach-Object { Copy-Item $_.FullName (Join-Path $Bundle $_.Name) -Force }
    $opencvNotices = @(Get-ChildItem $opencvInstall -Recurse -Directory | Where-Object { $_.Name -eq 'opencv5' -and $_.Parent.Name -eq 'licenses' })
    if ($opencvNotices.Count -ne 1) { throw 'Expected the complete installed OpenCV license tree.' }
    $ippNotices = @(Get-ChildItem $opencvNotices[0].FullName -Recurse -File | Where-Object { $_.Name -in $requiredIppNotices })
    if ($ippNotices.Count -ne 3) { throw 'Missing installed IPP redistribution terms.' }
    Copy-Tree $opencvNotices[0].FullName (Join-Path $Bundle 'licenses/opencv-5.1.0')
    Copy-Item (Join-Path $opencvProof 'OPENCV_SOURCE_LICENSE.txt') (Join-Path $Bundle 'licenses/opencv-5.1.0/OPENCV-LICENSE.txt')
    Copy-Item (Join-Path $Evidence 'OPENCV_BUILDINFO.txt') $Bundle
    # App-local Microsoft CRT deployment, with the redistributable terms recorded.
    if (-not $env:VCToolsRedistDir) { throw 'VCToolsRedistDir is required for portable CRT staging.' }
    $crt = @(Get-ChildItem (Join-Path $env:VCToolsRedistDir 'x64') -Directory -Filter 'Microsoft.VC*.CRT')
    if ($crt.Count -ne 1) { throw 'Expected one x64 Microsoft CRT redistribution directory.' }
    Get-ChildItem $crt[0].FullName -Filter '*.dll' -File | ForEach-Object { Copy-Item $_.FullName $Bundle -Force }
    $vcTerms = Fetch 'https://visualstudio.microsoft.com/license-terms/vs2022-cruntime/' (Join-Path $Cache 'MICROSOFT-VC-REDIST-TERMS.html') ''
    Copy-Item $vcTerms (Join-Path $Bundle 'licenses/MICROSOFT-VC-REDIST-TERMS.html')
    # Upstream-only F2 environment: never install/import this application's Python package.
    $f2env = Join-Path $WorkRoot 'f2-provider-env'
    if (-not (Test-Path (Join-Path $f2env 'Scripts/python.exe'))) { Invoke-Native python @('-m','venv',$f2env) }
    $f2python = Join-Path $f2env 'Scripts/python.exe'
    Invoke-Native $f2python @('-m','pip','install','--disable-pip-version-check','f2==0.0.1.7','pyinstaller==6.22.3')
    $providerBuild = Join-Path $WorkRoot 'provider-build'
    $providerDist = Join-Path $WorkRoot 'provider-dist'
    Invoke-Native $f2python @('-m','PyInstaller','--noconfirm','--clean','--onefile','--console','--python-option','X utf8=1','--noupx','--name','F2Engine','--distpath',$providerDist,'--workpath',$providerBuild,'--specpath',$WorkRoot,'--collect-all','f2','--hidden-import','f2.apps.douyin.cli',(Join-Path $PSScriptRoot 'f2_provider_entry.py'))
    if ((Get-Content -Raw (Join-Path $providerBuild 'F2Engine/Analysis-00.toc')) -match '[/\\]src[/\\]douyinhehe[/\\]') { throw 'Original application modules leaked into the upstream engine.' }
    $provider = Join-Path $Bundle 'bin/F2Engine.exe'
    Copy-Item (Join-Path $providerDist 'F2Engine.exe') $provider
    $providerVersion = (& $f2python -c "import importlib.metadata; print(importlib.metadata.version('f2'))").Trim()
    if ($LASTEXITCODE -ne 0 -or $providerVersion -ne '0.0.1.7') { throw 'Wrong F2 provider package.' }
    @{version=$providerVersion;sha256=(Get-FileHash -Algorithm SHA256 $provider).Hash.ToLowerInvariant()} | ConvertTo-Json | Set-Content -Encoding utf8NoBOM (Join-Path $Bundle 'bin/F2Engine.version.json')
    & $f2python -m pip freeze --all | Set-Content -Encoding utf8 (Join-Path $Evidence 'F2_PIP_FREEZE.txt')
    if ($LASTEXITCODE -ne 0) { throw 'F2 dependency inventory failed.' }
    $inspectError = Join-Path $Evidence 'F2_PIP_INSPECT.stderr.txt'
    & $f2python -X utf8 -m pip --disable-pip-version-check inspect --local > (Join-Path $Evidence 'F2_PIP_INSPECT.json') 2> $inspectError
    if ($LASTEXITCODE -ne 0) {
        $details = (Get-Content -LiteralPath $inspectError -Tail 12) -join "`n"
        throw "F2 installed metadata inventory failed (exit $LASTEXITCODE): $details"
    }
    Copy-Licenses (Join-Path $f2env 'Lib/site-packages') (Join-Path $Bundle 'licenses/f2-provider')
    $pythonBase = (& $f2python -c 'import sys; print(sys.base_prefix)').Trim()
    Copy-Item (Join-Path $pythonBase 'LICENSE.txt') (Join-Path $Bundle 'licenses/PYTHON-LICENSE.txt')
    # Wheels are used only as verified asset containers, not application runtime modules.
    $rapidWheel = Fetch 'https://files.pythonhosted.org/packages/59/07/203065283bba0c5e9c10af3602dc25ab3e59ee54dc2d1d22c8faeabf5ed8/rapidocr-3.10.0-py3-none-any.whl' (Join-Path $Cache 'rapidocr-3.10.0.whl') '2fc34e26cd0f48514804a94f8832283039c7334076bff60768b1fed9ad068050'
    $ortWheel = Fetch 'https://files.pythonhosted.org/packages/a9/3e/27039badc39a1b01628b6b40b1ff1bf4a886e6dfb2f311c483606b7c86f7/onnxruntime-1.32.0-cp312-cp312-win_amd64.whl' (Join-Path $Cache 'onnxruntime-1.32.0.whl') 'efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40'
    $whisperWheel = Fetch 'https://files.pythonhosted.org/packages/05/99/49ee85903dee060d9f08297b4a342e5e0bcfca2f027a07b4ee0a38ab13f9/faster_whisper-1.2.1-py3-none-any.whl' (Join-Path $Cache 'faster-whisper-1.2.1.whl') '79a66ad50688c0b794dd501dc340a736992a6342f7f95e5811be60b5224a26a7'
    $rapid = Join-Path $WorkRoot 'rapidocr-assets'; $ort = Join-Path $WorkRoot 'ort-assets'; $whisper = Join-Path $WorkRoot 'whisper-assets'
    Extract-Zip $rapidWheel $rapid; Extract-Zip $ortWheel $ort; Extract-Zip $whisperWheel $whisper
    $assets = @(
        @('PP-OCRv6_det_small.onnx',9929594,'090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f'),
        @('ch_ppocr_mobile_v2.0_cls_mobile.onnx',585532,'e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c'),
        @('PP-OCRv6_rec_small.onnx',21234383,'6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884')
    )
    foreach ($asset in $assets) {
        $file = Join-Path $rapid "rapidocr/models/$($asset[0])"
        if ((Get-Item $file).Length -ne $asset[1] -or (Get-FileHash -Algorithm SHA256 $file).Hash.ToLowerInvariant() -ne $asset[2]) { throw "Bad OCR model: $file" }
        Copy-Item $file (Join-Path $Bundle "models/ocr/$($asset[0])")
    }
    $vad = Join-Path $whisper 'faster_whisper/assets/silero_vad_v6.onnx'
    if ((Get-Item $vad).Length -ne 1245151 -or (Get-FileHash -Algorithm SHA256 $vad).Hash.ToLowerInvariant() -ne '4cbf549b8326f60f80f2536d9eefeb450a9abe83365a098031c89719f1be17d2') { throw 'Bad Silero VAD model.' }
    Copy-Item $vad (Join-Path $Bundle 'models/asr/silero_vad_v6.onnx')
    $ortDlls = @(Get-ChildItem (Join-Path $ort 'onnxruntime/capi') -File -Filter '*.dll')
    if (-not ($ortDlls.Name -contains 'onnxruntime.dll')) { throw 'ORT DLL missing from pinned wheel.' }
    $ortDlls | ForEach-Object { Copy-Item $_.FullName (Join-Path $Bundle 'bin') }
    Copy-Licenses $rapid (Join-Path $Bundle 'licenses/rapidocr-wheel'); Copy-Licenses $ort (Join-Path $Bundle 'licenses/onnxruntime-1.32.0'); Copy-Licenses $whisper (Join-Path $Bundle 'licenses/faster-whisper-asset')
    Copy-Tree (Join-Path $Repo 'rust/media/licenses/rapidocr-3.10.0') (Join-Path $Bundle 'licenses')
    $vadLicense = Fetch 'https://raw.githubusercontent.com/snakers4/silero-vad/v6.0/LICENSE' (Join-Path $Cache 'SILERO-VAD-LICENSE.txt') '2e63e9a38b6e8fc0c7bc37ce174caca1862870856c6daf5697cfb785e925520b'
    Copy-Item $vadLicense (Join-Path $Bundle 'licenses/SILERO-VAD-LICENSE.txt')
    $fontBase = 'https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans'
    $font = Fetch "$fontBase/OTF/SimplifiedChinese/NotoSansCJKsc-Bold.otf" (Join-Path $Cache 'NotoSansCJKsc-Bold.otf') 'b5f0d1a190a7f9b43c310a8850630af12553df32c4c050543f9059732d9b4c0a'
    $ofl = Fetch "$fontBase/LICENSE" (Join-Path $Cache 'NOTO-OFL.txt') '6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2'
    Copy-Item $font (Join-Path $Bundle 'fonts/NotoSansCJKsc-Bold.otf'); Copy-Item $ofl (Join-Path $Bundle 'licenses/NOTO-OFL.txt')
    # Pin both separately packaged download providers, with actual binary provenance.
    Invoke-Native choco @('install','ffmpeg','--version=9.0.2','--no-progress','-y','--allow-downgrade')
    $choco = if ($env:ChocolateyInstall) { $env:ChocolateyInstall } else { 'C:/ProgramData/chocolatey' }
    $ffmpegRoot = Join-Path $choco 'lib/ffmpeg/tools'
    $probe = @(Get-ChildItem $ffmpegRoot -Recurse -Filter ffprobe.exe -File | Where-Object { $_.Length -gt 1MB -and (Test-Path (Join-Path $_.DirectoryName 'ffmpeg.exe')) })
    if ($probe.Count -ne 1) { throw 'Expected one real FFmpeg distribution, never Chocolatey shims.' }
    Copy-Item $probe[0].FullName (Join-Path $Bundle 'bin/ffprobe.exe')
    Copy-Item (Join-Path $probe[0].DirectoryName 'ffmpeg.exe') (Join-Path $Bundle 'bin/ffmpeg.exe')
    $ffmpegVersion = & (Join-Path $Bundle 'bin/ffmpeg.exe') -version
    if ($LASTEXITCODE -ne 0 -or ($ffmpegVersion -join "`n") -notmatch '\b9\.0\.2\b') { throw 'Unexpected FFmpeg version.' }
    & (Join-Path $Bundle 'bin/ffmpeg.exe') -buildconf 2>&1 | Set-Content -Encoding utf8 (Join-Path $Bundle 'FFMPEG_BUILDINFO.txt')
    if ($LASTEXITCODE -ne 0) { throw 'FFmpeg build configuration unavailable.' }
    Copy-Licenses $ffmpegRoot (Join-Path $Bundle 'licenses/ffmpeg-9.0.2')
    $ytdlp = Fetch 'https://github.com/yt-dlp/yt-dlp/releases/download/2026.11.23/yt-dlp.exe' (Join-Path $Cache 'yt-dlp-2026.11.23.exe') '622ed48023cac1daa52a3bf3a6ac38f03514de214b5f0fa069389fd0f6d17e5c'
    Copy-Item $ytdlp (Join-Path $Bundle 'bin/yt-dlp.exe')
    $ytdlpVersion = & $ytdlp --version
    if ($LASTEXITCODE -ne 0 -or $ytdlpVersion.Trim() -ne '2026.11.23') { throw 'Unexpected standalone yt-dlp version.' }
    $ytLicense = Fetch 'https://raw.githubusercontent.com/yt-dlp/yt-dlp/2026.11.23/LICENSE' (Join-Path $Cache 'YT-DLP-LICENSE.txt') '7e12e5df4bae12cb21581ba157ced20e1986a0508dd10d0e8a4ab9a4cf94e85c'
    $ytThirdParty = Fetch 'https://raw.githubusercontent.com/yt-dlp/yt-dlp/2026.11.23/THIRD_PARTY_LICENSES.txt' (Join-Path $Cache 'YT-DLP-THIRD-PARTY-LICENSES.txt') '510233b06ab5222b087d3384ac82ee3f369fde9991fb71e08175d88b72383584'
    Copy-Item $ytLicense (Join-Path $Bundle 'licenses/YT-DLP-LICENSE.txt')
    Copy-Item $ytThirdParty (Join-Path $Bundle 'licenses/YT-DLP-THIRD-PARTY-LICENSES.txt')
    @('THIRD_PARTY.md','OCR_OFFLINE.md','PRODUCTION_GATE_V3_8.md') | ForEach-Object { Copy-Item (Join-Path $Repo "docs/$_") $Bundle }
    @"
Rust engineering candidate; CLI version 3.8.1rc1; reference 80ede5664f4b3b0d37368019853272dd572626df.
All application-owned desktop/worker code is native Rust. F2Engine.exe and yt-dlp.exe are explicitly approved Python-containing upstream providers.
FFmpeg: Chocolatey 9.0.2; https://ffmpeg.org/releases/ffmpeg-9.0.2.tar.xz ; actual configuration: FFMPEG_BUILDINFO.txt.
ASR engine: exact native CTranslate2 4.9.1 with ABI2 /MD marshalling shim; native/ctranslate2/ct2-runtime.json records wheel/SDK/component provenance and no Python runtime.
OpenCV: 5.1.0 with IPP 2026.1.0. ORT: 1.32.0 CPU. OCR: exact model hashes from RapidOCR 3.10.0. Silero: FasterWhisper 1.2.1 v6 asset. Whisper weights are optional native cache downloads and are not bundled.
Font: Noto CJK commit f8d157532fbfaeda587e826d4cd5b21a49186f7c, SIL OFL; no Microsoft fonts/voices are redistributed.
Tests use a visibly explicit null audio sink. Real voice/hardware audio, live providers, Windows behavioral parity and full original obligation/lift acceptance remain separate gates. This engineering artifact does not authorize main cutover or public/commercial release.
"@ | Set-Content -Encoding utf8 (Join-Path $Bundle 'RUST_BUILD_SCOPE.txt')
    # Preserve locked Cargo dependency license text, including bundled native sources.
    $vendor = Join-Path $WorkRoot 'cargo-vendor'
    & cargo vendor --locked --manifest-path rust/app/Cargo.toml $vendor | Set-Content -Encoding utf8 (Join-Path $Evidence 'cargo-vendor-config.txt')
    if ($LASTEXITCODE -ne 0) { throw 'Locked dependency source inventory failed.' }
    Copy-Licenses $vendor (Join-Path $Bundle 'licenses/cargo')
    $ftl = @(Get-ChildItem (Join-Path $Bundle 'licenses/cargo') -Recurse -Filter FTL.TXT -File)
    if ($ftl.Count -eq 0) { throw 'FreeType full FTL terms were not preserved from locked dependency sources.' }
    'This software uses FreeType under the FreeType Project License. Portions of this software are copyright The FreeType Project (www.freetype.org). All rights reserved. See the preserved freetype-sys/freetype2/docs/FTL.TXT, LICENSE.TXT and accompanying copyright notices.' | Set-Content -Encoding utf8 (Join-Path $Bundle 'licenses/FREETYPE-ATTRIBUTION.txt')
    Copy-Item rust/app/Cargo.lock (Join-Path $Bundle 'licenses/APP-CARGO.lock')
    Copy-Item rust/f2-worker/Cargo.lock (Join-Path $Bundle 'licenses/F2-WORKER-CARGO.lock')
    Copy-Item LICENSE (Join-Path $Bundle 'licenses/APPLICATION-LICENSE.txt')
    Copy-Item (Join-Path $Evidence 'F2_PIP_FREEZE.txt') $Bundle
    Copy-Item (Join-Path $Evidence 'F2_PIP_INSPECT.json') $Bundle
    # Static import closure: root/bin/tools DLLs plus Windows system contracts only.
    $imports = @()
    Get-ChildItem $Bundle -Recurse -File | Where-Object { $_.Extension -in '.exe','.dll' } | ForEach-Object {
        $binary = $_
        $dependencies = & dumpbin /NOLOGO /DEPENDENTS $binary.FullName
        if ($LASTEXITCODE -ne 0) { throw "dumpbin failed: $($binary.FullName)" }
        foreach ($line in $dependencies) {
            if ($line -match '^\s+([A-Za-z0-9_.-]+\.dll)\s*$') {
                $name = $Matches[1]
                if (($binary.FullName.StartsWith($ct2Destination,[StringComparison]::OrdinalIgnoreCase) -or $binary.FullName.StartsWith($mathDestination,[StringComparison]::OrdinalIgnoreCase)) -and $name -match '(?i)python') { throw "Native CT2 runtime imports Python: $name" }
                $resolved = @((Join-Path $binary.DirectoryName $name),(Join-Path $Bundle $name),(Join-Path $Bundle "bin/$name"),(Join-Path $env:WINDIR "System32/$name")) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
                if (-not $resolved -and $name -notmatch '^(api-ms-win-|ext-ms-win-)') { throw "Unresolved DLL $name required by $($binary.FullName)" }
                $imports += @{file=[IO.Path]::GetRelativePath($Bundle,$binary.FullName);dependency=$name;resolved=$resolved}
            }
        }
    }
    $imports | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 (Join-Path $Evidence 'DLL_IMPORTS.json')
    $files = @(Get-ChildItem $Bundle -Recurse -File | Sort-Object FullName | ForEach-Object { @{path=[IO.Path]::GetRelativePath($Bundle,$_.FullName).Replace('\','/');bytes=$_.Length;sha256=(Get-FileHash -Algorithm SHA256 $_.FullName).Hash.ToLowerInvariant()} })
    $components = @{
        application=@{version='3.8.1rc1';language='Rust';license='MIT';notices='licenses/APPLICATION-LICENSE.txt'}
        f2_provider=@{version=$providerVersion;source='https://pypi.org/project/f2/0.0.1.7/';contains_python=$true;metadata='bin/F2Engine.version.json';dependencies='F2_PIP_INSPECT.json';notices='licenses/f2-provider'}
        yt_dlp=@{version='2026.11.23';source='https://github.com/yt-dlp/yt-dlp/releases/tag/2026.11.23';contains_python=$true;notices=@('licenses/YT-DLP-LICENSE.txt','licenses/YT-DLP-THIRD-PARTY-LICENSES.txt')}
        ffmpeg=@{version='9.0.2';distribution='Chocolatey ffmpeg 9.0.2';source='https://ffmpeg.org/releases/ffmpeg-9.0.2.tar.xz';configuration='FFMPEG_BUILDINFO.txt';notices='licenses/ffmpeg-9.0.2'}
        opencv=@{version='5.1.0';ipp='2026.1.0';source='https://github.com/opencv/opencv/tree/e4f78fbcf1a773fbed69e14500e8b734963eb585';notices='licenses/opencv-5.1.0';build='OPENCV_BUILDINFO.txt'}
        ctranslate2=@{version=$ct2Manifest.ctranslate2_version;bridge_abi_version=$ct2Manifest.bridge_abi_version;wheel=$ct2Manifest.wheel_filename;wheel_sha256=$ct2Manifest.wheel_sha256;metadata='native/ctranslate2/ct2-runtime.json';notices='native/ctranslate2/notices';python_runtime_required=$false;crt_domain=$ct2Manifest.crt_domain}
        asr_math=@{numpy_version=$mathManifest.numpy_version;openblas_version=$mathManifest.openblas_version;wheel_sha256=$mathManifest.wheel_sha256;native_sha256=$mathManifest.native_sha256;metadata='native/asr-math/asr-math-runtime.json';notices='native/asr-math/notices';python_runtime_required=$false}
        onnxruntime=@{version='1.32.0';source='onnxruntime-1.32.0-cp312-cp312-win_amd64.whl';notices='licenses/onnxruntime-1.32.0'}
        ocr_models=@{distribution='rapidocr 3.10.0';notices='licenses/rapidocr-3.10.0/MODEL_LICENSES.md';assets=$assets}
        silero_vad=@{version='v6';distribution='faster-whisper 1.2.1';notices='licenses/SILERO-VAD-LICENSE.txt'}
        noto_cjk=@{revision='f8d157532fbfaeda587e826d4cd5b21a49186f7c';source=$fontBase;license='SIL-OFL-1.1';notices='licenses/NOTO-OFL.txt'}
        rust_dependencies=@{lock='licenses/APP-CARGO.lock';notices='licenses/cargo'}
    }
    @{application='DouyinhehePro';version='3.8.1rc1';git_commit=(& git rev-parse HEAD);platform='Windows x64 MSVC native Rust CPU';scope='Engineering candidate; parity/cutover acceptance remains open';components=$components;files=$files} | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8 (Join-Path $Bundle 'BUILD_MANIFEST.json')
    $zip = Join-Path $OutputRoot 'DouyinhehePro-Rust-Windows-x64-rc.zip'
    if (Test-Path $zip) { Remove-Item $zip -Force }
    [IO.Compression.ZipFile]::CreateFromDirectory($Bundle,$zip,[IO.Compression.CompressionLevel]::Optimal,$true)
    # Smoke the actual extracted ZIP, outside the checkout, with no Python/FFmpeg on PATH.
    $extracted = Join-Path $WorkRoot 'clean-extraction'
    if (Test-Path $extracted) { Remove-Item $extracted -Recurse -Force }
    Extract-Zip $zip $extracted
    $clean = Join-Path $extracted 'DouyinhehePro-Rust'
    foreach ($record in (Get-Content -Raw (Join-Path $clean 'BUILD_MANIFEST.json') | ConvertFrom-Json).files) {
        $file = Join-Path $clean $record.path
        if ((Get-Item $file).Length -ne $record.bytes -or (Get-FileHash -Algorithm SHA256 $file).Hash.ToLowerInvariant() -ne $record.sha256) { throw "Extracted component mismatch: $($record.path)" }
    }
    $buildPath = $env:PATH
    $env:PATH = "$env:WINDIR/System32;$env:WINDIR"
    @('PYTHONPATH','PYTHONHOME','DOUYINHEHE_F2_ENGINE','RUST_ANYTHING_MODE','RUST_ANYTHING_UNIT_DOMAIN','ORT_DYLIB_PATH','DOUYINHEHE_CT2_BRIDGE','DOUYINHEHE_ASR_MATH_RUNTIME') | ForEach-Object { Remove-Item "Env:$_" -ErrorAction SilentlyContinue }
    $env:DOUYINHEHE_HOME = Join-Path $WorkRoot 'smoke-userdata'
    $env:FFMPEG = Join-Path $clean 'bin/ffmpeg.exe'; $env:FFPROBE = Join-Path $clean 'bin/ffprobe.exe'
    Set-Location $clean
    if (Get-Command python,python3,ffmpeg,ffprobe -ErrorAction SilentlyContinue) { throw 'Clean PATH unexpectedly exposes external Python/FFmpeg.' }
    $app = Join-Path $clean 'DouyinhehePro.exe'
    # Same executable-parent discovery path as the app, no model weights or
    # bridge override: this checks the actual extracted native DLL closure/ABI.
    $probeLines = @(Invoke-Native (Join-Path $clean 'native-asr-check.exe') @('--mode','runtime'))
    $probeJson = @($probeLines | Where-Object { $_ -is [string] -and $_.TrimStart().StartsWith('{') })
    if ($probeJson.Count -ne 1) { throw 'Native ASR runtime probe did not return one JSON result.' }
    $ct2Probe = $probeJson[0] | ConvertFrom-Json
    $expectedBridge = [IO.Path]::GetFullPath((Join-Path $clean 'native/ctranslate2/douyin_ct2_bridge.dll'))
    if ($ct2Probe.status -ne 'ok' -or $ct2Probe.native_ctranslate2 -ne '4.9.1' -or $ct2Probe.bridge_abi_version -ne 2 -or $ct2Probe.weights_loaded -ne $false -or $ct2Probe.native_seed_call_succeeded -ne $true -or -not [String]::Equals([IO.Path]::GetFullPath((Convert-DouyinComparableWindowsPath $ct2Probe.runtime_path)),$expectedBridge,[StringComparison]::OrdinalIgnoreCase)) { throw 'Native ASR default-discovery/ABI/no-weights probe failed.' }
    $ct2Probe | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 (Join-Path $Evidence 'CT2_EXTRACTED_RUNTIME_PROBE.json')
    $mathProbe = $ct2Probe.native_math
    $expectedMath = [IO.Path]::GetFullPath((Join-Path $clean "native/asr-math/$($mathManifest.native_file)"))
    if ($mathProbe.status -cne 'ok' -or $mathProbe.numpy_version -cne '2.5.5' -or $mathProbe.platform -cne 'windows-x86_64' -or $mathProbe.native_file -cne $mathManifest.native_file -or $mathProbe.native_sha256 -cne $mathManifest.native_sha256 -or $mathProbe.selftest.finite -ne $true -or -not [String]::Equals([IO.Path]::GetFullPath((Convert-DouyinComparableWindowsPath $mathProbe.native_path)),$expectedMath,[StringComparison]::OrdinalIgnoreCase)) { throw 'Native ASR math default-discovery/digest/matrix probe failed.' }
    $mathProbe | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 (Join-Path $Evidence 'ASR_MATH_EXTRACTED_RUNTIME_PROBE.json')

    Invoke-Native $app @('--version'); Invoke-Native $app @('--self-test'); Invoke-Native $app @('--ocr-self-test'); Invoke-Native $app @('--render-self-test'); Invoke-Native $app @('--doctor'); Invoke-Native $app @('--ui-smoke-test')
    Invoke-Native (Join-Path $clean 'bin/DouyinF2Worker.exe') @('--doctor')
    $sample = Join-Path $WorkRoot 'kiểm-thử-视频.mp4'
    Invoke-Native $env:FFMPEG @('-hide_banner','-loglevel','error','-nostdin','-y','-f','lavfi','-i','testsrc2=s=360x640:r=12:d=6','-f','lavfi','-i','sine=frequency=440:duration=6','-c:v','libx264','-pix_fmt','yuv420p','-c:a','aac','-shortest',$sample)
    Invoke-Native (Join-Path $clean 'tools/native-player-smoke.exe') @('--audio-null','--ui-smoke',$sample)
    $env:UI_AUDIT_SCREENSHOTS = Join-Path $Evidence 'native-ui'
    Invoke-Native $app @('--ui-smoke-test')
    Remove-Item Env:UI_AUDIT_SCREENSHOTS
    Set-Location $Repo
    $env:PATH = $buildPath
    @{extracted_zip=$zip;python_on_path=$false;external_ffmpeg_on_path=$false;native_models=$true;ct2_default_discovery_verified=$true;ct2_bridge_abi=2;asr_math_default_discovery_verified=$true;asr_math_numpy_version='2.5.5';whisper_weights_bundled=$false;embedded_player_null_sink=$true;native_ui_captures=54;hardware_audio_accepted=$false;live_provider_accepted=$false;full_parity_accepted=$false} | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $Evidence 'SMOKE_SCOPE.json')
    $hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
    "$hash  $([IO.Path]::GetFileName($zip))" | Set-Content -Encoding ascii (Join-Path $OutputRoot 'SHA256SUMS.txt')
    Write-Host "Engineering artifact verified: $zip"
    Set-Location $Repo
} catch {
    $failure = [ordered]@{
        message = $_.Exception.Message
        exception_type = $_.Exception.GetType().FullName
        category = $_.CategoryInfo.ToString()
        script_stack = $_.ScriptStackTrace
        line = $_.InvocationInfo.ScriptLineNumber
        position = $_.InvocationInfo.PositionMessage
    }
    # GitHub logs/artifacts can be unavailable through their Azure redirect.
    # Mirror bounded diagnostics directly into check annotations and evidence.
    $json = $failure | ConvertTo-Json -Depth 4 -Compress
    if ($json.Length -gt 12000) { $json = $json.Substring(0,12000) }
    $annotation = $json.Replace('%','%25').Replace("`r",'%0D').Replace("`n",'%0A')
    Write-Host "::error title=Native Windows packaging exception::$annotation"
    try {
        $failure | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 (Join-Path $Evidence 'FAILURE.json')
        $log = Join-Path $Evidence 'build-transcript.txt'
        $tail = @(if (Test-Path $log) { Get-Content -LiteralPath $log -Tail 70 | ForEach-Object { if ($_.Length -gt 450) { $_.Substring(0,450) } else { $_ } } })
        $tail | Set-Content -Encoding utf8 (Join-Path $Evidence 'FAILURE_TRANSCRIPT_TAIL.txt')
        $text = ($tail -join "`n").Replace('%','%25').Replace("`r",'%0D').Replace("`n",'%0A')
        Write-Host "::error title=Packaging transcript last 70 lines::$text"
    } catch {
        $diagnosticError = $_.Exception.Message.Replace('%','%25').Replace("`r",'%0D').Replace("`n",'%0A')
        Write-Host "::warning title=Packaging diagnostic capture failed::$diagnosticError"
    }
    throw
} finally {
    foreach ($entry in $environmentBefore.GetEnumerator()) { [Environment]::SetEnvironmentVariable($entry.Key,$entry.Value,'Process') }
    Set-Location $startLocation
    if ($transcriptStarted) { Stop-Transcript | Out-Null }
}
