# Rebuild the dependency notices from the locked crates in Cargo's local cache.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    # Resolve each target separately. A combined graph also pulls in the
    # macOS backend of CPAL, used here only on Windows and Linux.
    $packages = foreach ($platform in 'x86_64-pc-windows-gnu','x86_64-unknown-linux-gnu','aarch64-apple-darwin','x86_64-apple-darwin') {
        $meta = & cargo metadata --format-version 1 --locked --offline --filter-platform $platform
        if ($LASTEXITCODE -ne 0) { throw "Run cargo fetch --locked --target $platform before regenerating notices." }
        ($meta | ConvertFrom-Json).packages | Where-Object { $_.source }
    }
    $crates = $packages | Sort-Object name,version -Unique
    $out = [Text.StringBuilder]::new()
    [void]$out.AppendLine("AuralisMusic | Windows x64, Linux x86_64, macOS arm64 and x86_64")
    [void]$out.AppendLine("AuralisMusic is distributed under GPL-3.0. Inter and Auralis Han are provided under OFL 1.1.")
    [void]$out.AppendLine("The following index includes direct, indirect and build-time Rust dependencies.")
    [void]$out.AppendLine("Each line lists the crate, version, declared license, source and any bundled license documents.")
    [void]$out.AppendLine()
    $sections = [ordered]@{}
    foreach ($pkg in $crates) {
        $dir = Split-Path -Parent $pkg.manifest_path
        $docs = @(Get-ChildItem -LiteralPath $dir -File | Where-Object { $_.Name -match '^(LICEN[SC]E|NOTICE|COPYRIGHT|UNLICENSE)([._-].+)?$' } | Sort-Object Name)
        if ($pkg.name -eq 'epaint_default_fonts') {
            $docs += @(Get-ChildItem -LiteralPath $dir -Recurse -File -Filter '*.txt' | Sort-Object FullName)
        }
        $refs = @()
        foreach ($doc in $docs) {
            $h = (Get-FileHash -LiteralPath $doc.FullName -Algorithm SHA256).Hash
            if (!$sections.Contains($h)) {
                $id = 'L{0:D3}' -f ($sections.Count+1)
                $sections[$h] = @($id, [IO.File]::ReadAllText($doc.FullName))
            }
            $refs += $sections[$h][0]
        }
        $link = "https://crates.io/crates/$($pkg.name)/$($pkg.version)"
        [void]$out.AppendLine("$($pkg.name) $($pkg.version) | $($pkg.license) | $link | $($refs -join ' ')")
    }
    foreach ($v in $sections.Values) {
        [void]$out.AppendLine()
        [void]$out.AppendLine("========== $($v[0]) ==========")
        [void]$out.AppendLine($v[1])
    }
    [IO.File]::WriteAllText((Join-Path (Get-Location) 'THIRD-PARTY.txt'),($out.ToString().Replace("`r`n","`n") -replace '(?m)[\t ]+$',''),[Text.UTF8Encoding]::new($false))
    Write-Output "Indexed $($crates.Count) crates. Stored $($sections.Count) distinct notice files."
} finally {
    Pop-Location
}
