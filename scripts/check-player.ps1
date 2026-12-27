#requires -Version 7.0
# Only creates isolated test profiles. All PCM samples are zero.
[CmdletBinding()]
param(
    [string]$Binary = (Join-Path $PSScriptRoot '..\dist\AuralisMusic.exe'),
    [string]$DebugBinary,
    [string]$Ffmpeg,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$case = Join-Path $project ('qa\run-' + (Get-Date -Format 'yyyyMMddHHmmssfff'))
$Minimize = $true
$flags = @('--locked')
if ($Offline) { $flags += '--offline' }

function New-SilentFixture([string]$Path, [int]$Milliseconds) {
    $bytes = [int](44100 * 2 * ($Milliseconds / 1000))
    $stream = [IO.File]::Open($Path, [IO.FileMode]::CreateNew)
    $writer = [IO.BinaryWriter]::new($stream)
    try {
        $writer.Write([Text.Encoding]::ASCII.GetBytes("RIFF"))
        $writer.Write([int]($bytes + 36))
        $writer.Write([Text.Encoding]::ASCII.GetBytes("WAVEfmt "))
        $writer.Write([int]16)
        $writer.Write([int16]1)
        $writer.Write([int16]1)
        $writer.Write([int]44100)
        $writer.Write([int]88200)
        $writer.Write([int16]2)
        $writer.Write([int16]16)
        $writer.Write([Text.Encoding]::ASCII.GetBytes("data"))
        $writer.Write([int]$bytes)
        $writer.Flush()
        $stream.SetLength($bytes + 44)
    } finally {
        $writer.Dispose()
    }
}

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class AuralisMusicTestWindow {
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after,int x,int y,int cx,int cy,uint flags);
 [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h,int n);
 [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
}
"@
$bin=Join-Path $case "bin"
$profileDir=Join-Path $case "data"
$songs=Join-Path $case "audio"
New-Item -ItemType Directory -Path $bin,$profileDir,$songs | Out-Null
$player=Join-Path $bin "AuralisMusic.exe"
Copy-Item -LiteralPath $Binary -Destination $player
$version = (Get-Item -LiteralPath $player).VersionInfo
$manifest = & cargo metadata --manifest-path "$project\Cargo.toml" --no-deps --format-version 1 --locked --offline
if ($LASTEXITCODE) { throw 'Could not read Cargo package version' }
$expectedVersion = ($manifest | ConvertFrom-Json).packages[0].version
if ($version.ProductVersion -cne $expectedVersion -or $version.FileVersion -cne $expectedVersion) {
    throw "Windows version does not match Cargo $expectedVersion"
}
Write-Output "PASS Windows product and file versions $expectedVersion"
if ($version.ProductName -cne 'AuralisMusic' -or $version.OriginalFilename -cne 'AuralisMusic.exe' -or
    $version.CompanyName -cne 'sweetljk' -or $version.Comments -cne 'https://github.com/sweetljk/AuralisMusic') {
    throw 'Unexpected Windows application metadata'
}
@{volume=0.0;src='netease';normalize=$true;order="Loop"} | ConvertTo-Json | Set-Content -Encoding utf8NoBOM -LiteralPath "$profileDir\settings.json"
foreach($i in 1..3) {
    New-SilentFixture (Join-Path $songs "测试 - 样例$i.wav") 1800
}
$relativeMusic=[IO.Path]::GetRelativePath($bin,$songs)
$oldPath=$env:Path
$oldJava=$env:JAVA_HOME
$oldCargo=$env:CARGO_HOME
$oldRustup=$env:RUSTUP_HOME
try{
    $env:Path="$env:SystemRoot\System32;$env:SystemRoot"
    $env:JAVA_HOME=$env:CARGO_HOME=$env:RUSTUP_HOME=$null
    $p=Start-Process -FilePath $player -WindowStyle Hidden -WorkingDirectory $bin -ArgumentList @('--profile',('"'+$profileDir+'"'),('"'+$relativeMusic+'"')) -PassThru
}finally{
    $env:Path=$oldPath
    $env:JAVA_HOME=$oldJava
    $env:CARGO_HOME=$oldCargo
    $env:RUSTUP_HOME=$oldRustup
}
try{
    $w=[IntPtr]::Zero
    for($i=0;$i -lt 120;$i++){
        Start-Sleep -Milliseconds 60
        $p.Refresh()
        if($p.HasExited){throw "early exit $($p.ExitCode)"}
        if($p.MainWindowHandle -ne [IntPtr]::Zero){$w=$p.MainWindowHandle;break}
    }
    if($w -eq [IntPtr]::Zero){throw "no app window"}
    [void][AuralisMusicTestWindow]::SetWindowPos($w,[IntPtr]::Zero,-3200,-2700,0,0,0x15)
    Start-Sleep -Milliseconds 1000
    $p.Refresh()
    Write-Output "Profile $case / PID $($p.Id) / Win32 $($p.MainWindowTitle) / Responsive $($p.Responding)"
    if ($p.MainWindowTitle -cne 'AuralisMusic') { throw 'Unexpected window title' }
    if($Minimize){[void][AuralisMusicTestWindow]::ShowWindowAsync($w,7)}
    Start-Sleep -Milliseconds 5300
    $p.Refresh()
    if(!$p.Responding){throw "not responding"}
    $state=Get-Content -Raw "$profileDir\library.json" | ConvertFrom-Json
    Write-Output "Window minimized $([AuralisMusicTestWindow]::IsIconic($w)) / queue $($state.queue.Count) / history $($state.history.Count) / private bytes $($p.PrivateMemorySize64)"
    $runtime=$p.Modules | Where-Object {$_.ModuleName -match '(?i)java|mingw|ffmpeg|msvcp140|vcruntime|libgcc|libwinpthread|libstdc\+\+'}
    $runtime | Select-Object ModuleName,FileName
    if($Minimize -and ![AuralisMusicTestWindow]::IsIconic($w)){throw "Could not minimize player"}
    if($Minimize){[void][AuralisMusicTestWindow]::ShowWindowAsync($w,4);Start-Sleep -Milliseconds 220}
    if(!$p.CloseMainWindow()){throw "close main window failed"}
    if(!$p.WaitForExit(7000)){throw "exit timeout"}
    $cfg=Get-Content "$profileDir\settings.json" -Raw |ConvertFrom-Json
    if($p.ExitCode -ne 0 -or $state.local.Count -ne 3 -or $state.history.Count -ne 3 -or $cfg.volume -ne 0 -or !(Test-Path "$profileDir\window.json")){throw "bad standalone state"}
    foreach ($song in $state.local) {
        if (![IO.Path]::IsPathFullyQualified($song.id) -or ![IO.File]::Exists($song.id)) {
            throw 'Relative command-line imports must stay usable after the working directory changes.'
        }
    }
    Write-Output "PASS standalone $((Get-FileHash -LiteralPath $player -Algorithm SHA256).Hash)"
}finally{
    if(!$p.HasExited){[void]$p.CloseMainWindow();if(!$p.WaitForExit(2000)){$p.Kill()}}
    $p.Dispose()
}

if ($Ffmpeg) {
    $codec = (Get-Command $Ffmpeg -CommandType Application).Source
    $media = Join-Path $case 'formats'
    New-Item -ItemType Directory -Path $media | Out-Null
    $sample = Join-Path $case 'empty.wav'
    New-SilentFixture $sample 21600
    foreach ($row in @(
        @('lossless.flac','flac',96000,2), @('mpeg.mp3','libmp3lame',44100,2),
        @('mpeg4.m4a','aac',44100,2), @('raw.aac','aac',48000,2),
        @('vorbis.ogg','libvorbis',48000,2), @('apple.m4a','alac',44100,2),
        @('aiff.aiff','pcm_s16be',44100,1), @('stereo.wav','pcm_s24le',48000,2),
        @('mono.wav','pcm_s16le',44100,1))) {
        & $codec -nostdin -hide_banner -loglevel error -n -i $sample -ac $row[3] -ar $row[2] -c:a $row[1] -metadata "title=音频格式测试" -metadata "artist=AuralisMusic" "$media\$($row[0])"
        if ($LASTEXITCODE -ne 0) { throw "Could not encode $($row[0])" }
    }
    $oldMedia = $env:AURALISMUSIC_TEST_MEDIA
    try {
        $env:AURALISMUSIC_TEST_MEDIA = $media
        & cargo test --manifest-path (Join-Path $project 'Cargo.toml') @flags format_matrix -- --ignored --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'Format tests failed' }
    } finally {
        $env:AURALISMUSIC_TEST_MEDIA = $oldMedia
    }
}

if ($DebugBinary) {
    # This optional test queries the public catalogue, never a personal account.
    $uiCase = Join-Path $case 'ui'
    $audio = Join-Path $uiCase 'audio'
    New-Item -ItemType Directory -Path $audio | Out-Null
    $title = Join-Path $audio 'AuralisMusic - 晚风与星光'
    New-SilentFixture "$title.wav" 115000
    New-SilentFixture "$uiCase\AuralisMusic - 夜航.wav" 9000
    Copy-Item -LiteralPath "$project\assets\logo.png" -Destination "$audio\cover.png"
    @(
        '[00:00.00]界面测试第一行', '[00:02.10]正在检查歌词高亮',
        '[00:05.00]点击歌词定位到第五秒', '[00:07.50]检查滚动和行间距',
        '[00:10.00]当前使用无声样本', '[00:12.50]测试暂停和恢复',
        '[00:15.00]播放进度与频谱', '[00:19.00]检查桌面歌词',
        '[00:22.00]检查封面和标题', '[00:26.00]检查音量和设备'
    ) | Set-Content -LiteralPath "$title.lrc" -Encoding utf8NoBOM
    $probe = Start-Process -FilePath $DebugBinary -WindowStyle Hidden -WorkingDirectory $project -ArgumentList @('--smoke',('"' + $uiCase + '"')) -PassThru
    try {
        if (!$probe.WaitForExit(165000)) {
            if (!$probe.HasExited) { [void]$probe.CloseMainWindow() }
            if (!$probe.WaitForExit(3000)) { $probe.Kill() }
            throw 'UI test timed out'
        }
        $checks = Get-Content -LiteralPath "$uiCase\checks.txt"
        $checks | Where-Object { $_ -match '^FAIL' } | Write-Output
        if ($probe.ExitCode -ne 0 -or ($checks -match '^FAIL') -or !($checks -match '^PASS  finish ')) {
            throw "UI test incomplete. See $uiCase\checks.txt"
        }
        Write-Output "PASS $(($checks -match '^PASS').Count) checks. Screenshots in $uiCase"
    } finally {
        $probe.Dispose()
    }
}
