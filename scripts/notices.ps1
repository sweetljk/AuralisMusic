# Rebuild the dependency notices from the locked crates in Cargo's local cache.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $meta = & cargo metadata --format-version 1 --locked --offline --filter-platform x86_64-pc-windows-gnu --filter-platform x86_64-unknown-linux-gnu
    if ($LASTEXITCODE -ne 0) { throw "Run cargo fetch --locked before regenerating notices." }
    $crates = ($meta | ConvertFrom-Json).packages | Where-Object { $_.source } | Sort-Object name,version
    $out = [Text.StringBuilder]::new()
    [void]$out.AppendLine("AuralisMusic | Windows x64 and Linux x86_64")
    [void]$out.AppendLine("AuralisMusic is distributed under GPL-3.0. Inter is provided under OFL 1.1.")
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
