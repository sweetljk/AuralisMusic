# Build AuralisMusic from its source tree. No persistent PATH edits.
[CmdletBinding()]
param(
    [switch]$Offline,
    [switch]$Check,
    [switch]$Pack,
    [switch]$Smoke,
    [switch]$ScreenTest,
    [switch]$ProviderTest,
    [string]$Ffmpeg,
    [string]$TargetDir = $env:CARGO_TARGET_DIR,
    [string]$MingwBin = $env:MINGW_BIN
)
$ErrorActionPreference = 'Stop'
$oldEnvironment = @{}
foreach ($name in 'Path','CARGO_HOME','RUSTUP_HOME','TMP','TEMP','CARGO_BUILD_JOBS','CARGO_TARGET_DIR') {
    $oldEnvironment[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
Push-Location -LiteralPath $PSScriptRoot
try {
    $local = Join-Path $PSScriptRoot '.tools'
    $cfg = Join-Path $local 'build.json'
    if (!$MingwBin -and (Test-Path -LiteralPath $cfg)) {
        $MingwBin = (Get-Content -Raw -LiteralPath $cfg | ConvertFrom-Json).mingwBin
    }
    if (Test-Path -LiteralPath "$local\cargo\bin\cargo.exe") {
        $env:CARGO_HOME = "$local\cargo"
        $env:RUSTUP_HOME = "$local\rustup"
        $env:Path = "$env:CARGO_HOME\bin;$local\bin;$env:Path"
        if (Test-Path -LiteralPath "$local\temp") {
            $env:TMP = $env:TEMP = "$local\temp"
        }
    }
    if ($MingwBin) {
        if (!(Test-Path -LiteralPath (Join-Path $MingwBin 'windres.exe'))) {
            throw "windres.exe was not found in the specified MinGW bin directory."
        }
        $env:Path = "$MingwBin;$env:Path"
    }
    if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'Install Rust for Windows x64. See README.md.'
    }
    if (!$env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '6' }
    # Some MinGW linkers use the current ANSI code page for output paths.
    # Keep the source and final dist/ where they are, and put only the build
    # intermediates in an ASCII directory when the checkout has Unicode names.
    if (!$TargetDir) {
        $TargetDir = Join-Path $PSScriptRoot 'target'
        if ($TargetDir -match '[^\x00-\x7F]') {
            $tmpRoot = [IO.Path]::GetTempPath()
            if ($tmpRoot -match '[^\x00-\x7F]') {
                throw 'This MinGW setup needs an ASCII target path. Pass -TargetDir D:\AuralisMusicBuild.'
            }
            $hasher = [Security.Cryptography.SHA256]::Create()
            try {
                $id = [BitConverter]::ToString($hasher.ComputeHash([Text.Encoding]::UTF8.GetBytes($PSScriptRoot))).Replace('-','').Substring(0,16)
            } finally {
                $hasher.Dispose()
            }
            $TargetDir = Join-Path $tmpRoot ("AuralisMusic-build-" + $id)
            Write-Output "Using ASCII build directory $TargetDir"
        }
    }
    $env:CARGO_TARGET_DIR = [IO.Path]::GetFullPath($TargetDir, $PSScriptRoot)
    $flags = @('--locked')
    if ($Offline) { $flags += '--offline' }
    if ($Check) {
        & cargo fmt --all -- --check
        if ($LASTEXITCODE -ne 0) { throw 'Run cargo fmt first.' }
        & cargo clippy --all-targets @flags -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'Clippy checks failed.' }
        & cargo test @flags
        if ($LASTEXITCODE -ne 0) { throw 'Unit tests failed.' }
    }
    & cargo build --release @flags
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }

    $out = Join-Path $PSScriptRoot 'dist'
    New-Item -ItemType Directory -Force -Path $out | Out-Null
    $program = Join-Path $out 'AuralisMusic.exe'
    Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\AuralisMusic.exe" -Destination $program -Force
    if ($Smoke -or $ScreenTest -or $Ffmpeg) {
        & cargo test @flags windows_playback -- --ignored --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'Silent playback test failed.' }
        $debugPath = ''
        if ($ScreenTest) {
            & cargo build @flags
            if ($LASTEXITCODE -ne 0) { throw 'Debug UI build failed.' }
            $debugPath = Join-Path $env:CARGO_TARGET_DIR 'debug\AuralisMusic.exe'
        }
        & "$PSScriptRoot\scripts\check-player.ps1" -Binary $program -DebugBinary $debugPath -Ffmpeg $Ffmpeg -Offline:$Offline
    }
    if ($ProviderTest) {
        & cargo test @flags provider::live -- --ignored --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'Online catalogue or QR check failed.' }
    }
    $products = @($program)
    # Every Windows build has an immutable source snapshot. -Pack also
    # produces the stable distribution name used by the release workflow.
    $buildVersion = (Get-Item -LiteralPath $program).VersionInfo.ProductVersion
    if ($buildVersion -notmatch '^\d+\.\d+\.\d+$') { throw 'Missing executable version.' }
    $history = Join-Path $out 'archives'
    New-Item -ItemType Directory -Path $history -Force | Out-Null
    try {
        # Include only source, bundled resources, licenses and build documentation.
        # Never archive data directories, user profiles, login tokens or local tools.
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $sourceZip = Join-Path $out 'AuralisMusic-source.zip'
        $tempZip = Join-Path $out ([IO.Path]::GetRandomFileName() + '.zip')
        $archive = [IO.Compression.ZipFile]::Open($tempZip, [IO.Compression.ZipArchiveMode]::Create)
        try {
            $files = @(Get-Item -LiteralPath 'Cargo.toml','Cargo.lock','build.rs','build.ps1','build-linux.sh','build-macos.sh','.gitignore','.gitattributes','LICENSE','README.md','THIRD-PARTY.txt' -Force)
            $files += @(Get-ChildItem -LiteralPath 'src','assets','scripts','packaging' -Recurse -File |
                Where-Object { $_.Name -eq 'AppRun' -or $_.Extension -in '.rs','.rc','.ttf','.otf','.png','.txt','.ps1','.py','.sh','.xml','.desktop','.js','.plist' })
            foreach ($file in ($files | Sort-Object FullName)) {
                $name = $file.FullName.Substring($PSScriptRoot.Length + 1).Replace('\','/')
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.FullName, $name, [IO.Compression.CompressionLevel]::Optimal)
            }
        } finally {
            $archive.Dispose()
        }
        $baseName = "AuralisMusic-$buildVersion-windows-source"
        $snapshot = Join-Path $history "$baseName.zip"
        $sha = (Get-FileHash -LiteralPath $tempZip -Algorithm SHA256).Hash.ToLowerInvariant()
        if ((Test-Path -LiteralPath $snapshot) -and (Get-FileHash -LiteralPath $snapshot).Hash -ne $sha) {
            $snapshot = Join-Path $history "$baseName-$($sha.Substring(0,12)).zip"
        }
        if (!(Test-Path -LiteralPath $snapshot)) {
            [IO.File]::Copy($tempZip, $snapshot, $false)
        }
        if ((Get-FileHash -LiteralPath $snapshot).Hash -ne $sha) { throw 'Source archive verification failed.' }
        Write-Output "Archived $snapshot"
        if ($Pack) {
            Move-Item -LiteralPath $tempZip -Destination $sourceZip -Force
            $products += $sourceZip
        }
    } finally {
        if ($tempZip -and (Test-Path -LiteralPath $tempZip)) { Remove-Item -LiteralPath $tempZip -Force }
    }
    $checksums = foreach ($path in $products) {
        $digest = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $([IO.Path]::GetFileName($path))"
    }
    $checksums | Set-Content -LiteralPath "$out\SHA256SUMS.txt" -Encoding ascii
    Write-Output "Built $program"
    $checksums
} finally {
    foreach ($name in $oldEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name,$oldEnvironment[$name],'Process')
    }
    Pop-Location
}
