# 가짜 게임 창을 띄운다 (게임 없이 TWeak 확인용). tweak 폴더에서: .\tools\fake-game\run.ps1
# 처음 한 번만 rustc로 만든다. 닫기(X)를 누르면 끝난다.
param([int]$Width = 1300, [int]$Height = 900)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$out = Join-Path $root 'target\fake-game'
$exe = Join-Path $out 'InphaseNXD-zorder-fixture.exe'
$src = Join-Path $PSScriptRoot 'InphaseNXD-zorder-fixture.rs'

if (-not (Test-Path $exe) -or (Get-Item $src).LastWriteTime -gt (Get-Item $exe).LastWriteTime) {
    New-Item -ItemType Directory -Force $out | Out-Null
    rustc --edition 2024 -O -o $exe $src
    if ($LASTEXITCODE -ne 0) { throw '가짜 게임 창을 만들지 못했습니다.' }
}

Start-Process -FilePath $exe -ArgumentList $Width, $Height
Write-Host '가짜 게임 창을 띄웠습니다. 닫기(X)를 누르면 끝납니다.'
