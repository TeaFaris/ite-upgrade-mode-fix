# itefix installer for Windows (PowerShell): itefix-cli.exe, as the command "itefix"
#   irm https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/install.ps1 | iex
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$repo = 'TeaFaris/ite-upgrade-mode-fix'
$url = "https://github.com/$repo/releases/latest/download/itefix-cli.exe"
$dir = Join-Path $env:LOCALAPPDATA 'itefix'
New-Item -ItemType Directory -Force -Path $dir | Out-Null

$exe = Join-Path $dir 'itefix-cli.exe'
$tmp = "$exe.download"
Invoke-WebRequest $url -OutFile $tmp -UseBasicParsing
Invoke-WebRequest "$url.sha256" -OutFile "$tmp.sha256" -UseBasicParsing
$want = ((Get-Content -Raw "$tmp.sha256") -split '\s+')[0].Trim().ToLower()
Remove-Item -Force "$tmp.sha256"
$have = (Get-FileHash $tmp -Algorithm SHA256).Hash.ToLower()
if ($want -ne $have) {
    Remove-Item $tmp -Force
    throw "the download is damaged (sha256 $have, expected $want). nothing was installed, try again"
}
Move-Item -Force $tmp $exe
Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $dir 'itefix.py')
Set-Content -Path (Join-Path $dir 'itefix.cmd') -Value '@"%~dp0itefix-cli.exe" %*' -Encoding ASCII

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if (-not $userPath) { $userPath = '' }
if (($userPath -split ';') -notcontains $dir) {
    [Environment]::SetEnvironmentVariable('Path', ($userPath.TrimEnd(';') + ';' + $dir).TrimStart(';'), 'User')
}
$env:Path += ";$dir"

Write-Host ''
Write-Host "installed to $dir"
& $exe status
Write-Host ''
Write-Host 'open a new terminal later and just type: itefix status'
