# TWeak 설치 파일 만들기: 릴리스 빌드 → NSIS → dist\TWeak-Setup-<버전>.exe
#
# 쓰는 법 (tweak 폴더에서):
#   powershell -ExecutionPolicy Bypass -File tools\installer\build.ps1 [-UpdateRepo owner/repo] [-Store] [-StoreOnly] [-SkipBuild]
#
# - 버전은 작업 공간 Cargo.toml의 version이다. 설치 파일 이름은 자동 업데이트가 찾는 `TWeak-Setup-<버전>.exe`.
# - -UpdateRepo를 주면 그 GitHub 저장소의 릴리스로 자동 업데이트한다(TWEAK_UPDATE_REPO). 없으면 업데이트 확인을 하지 않는다.
# - 구글 드라이브 동기화(TWEAK_GOOGLE_CLIENT_ID·SECRET)와 통계(TWEAK_GA_*)는 이 창의 환경 변수에 있으면 그대로 넣는다.
#   값은 출력하지 않고 들어갔는지만 보인다.
# - -Release는 배포용이다. 업데이트 저장소는 twliker/tweak으로 정하고, 버전·공지·릴리즈 글·구글 동기화·통계 값이나
#   커밋하지 않은 변경 때문에 배포하면 안 되는 상태면 빌드하기 전에 멈춘다.
# - -Store를 주면 같은 실행 파일로 Microsoft Store 패키지(dist\TWeak-<버전>.msix)도 만든다. -Release는 늘 함께 만든다.
# - -StoreOnly는 설치 파일 없이 Store 패키지만 만든다(NSIS가 없어도 된다). TWeak은 Store로만 배포하므로 배포본은 -Release -StoreOnly다.
# - makensis는 MAKENSIS 환경 변수, PATH, Program Files의 NSIS, electron-builder 캐시 순서로 찾는다.

param(
    [string]$UpdateRepo = '',
    [switch]$Release,
    [switch]$Store,
    [switch]$StoreOnly,
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location $Root

# 버전 (작업 공간 [workspace.package] version)
$cargo = Get-Content (Join-Path $Root 'Cargo.toml') -Raw -Encoding UTF8
if ($cargo -notmatch '(?m)^\s*version\s*=\s*"([^"]+)"') { throw 'Cargo.toml에서 version을 찾지 못했습니다.' }
$Version = $Matches[1]
if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)') { throw "버전 형식이 아닙니다: $Version" }
$ViVersion = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"

function Find-MakeNsis {
    if ($env:MAKENSIS -and (Test-Path $env:MAKENSIS)) { return $env:MAKENSIS }
    $cmd = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $candidates = @(
        "${env:ProgramFiles(x86)}\NSIS\makensis.exe",
        "$env:ProgramFiles\NSIS\makensis.exe"
    )
    $cache = Join-Path $env:LOCALAPPDATA 'electron-builder\Cache\nsis'
    if (Test-Path $cache) {
        $candidates += Get-ChildItem $cache -Directory |
            Sort-Object Name -Descending |
            ForEach-Object { Join-Path $_.FullName 'Bin\makensis.exe' }
    }
    foreach ($c in $candidates) { if ($c -and (Test-Path $c)) { return $c } }
    throw 'makensis.exe를 찾지 못했습니다. NSIS 3을 설치하거나 MAKENSIS 환경 변수로 위치를 알려 주세요.'
}
if ($StoreOnly) { $Store = $true } else { $MakeNsis = Find-MakeNsis }

if ($Release) {
    $Store = $true
    if (-not $UpdateRepo) { $UpdateRepo = 'twliker/tweak' }
    $problems = @()
    if ($SkipBuild) { $problems += '-Release는 -SkipBuild와 함께 쓸 수 없습니다.' }
    if ($Version -like '0.*') { $problems += "버전이 $Version 입니다. Cargo.toml의 version을 올리세요." }
    $notice = Get-Content (Join-Path $Root 'assets\docs\notice.md') -Raw -Encoding UTF8
    if ($notice -notmatch "(?m)^version:\s*$([regex]::Escape($Version))\s*$") { $problems += "공지(assets\docs\notice.md)의 version이 $Version 이 아닙니다." }
    if (-not (Test-Path (Join-Path $Root "release-note\v$Version.md"))) { $problems += "릴리즈 글 release-note\v$Version.md 가 없습니다." }
    foreach ($n in @('TWEAK_GOOGLE_CLIENT_ID', 'TWEAK_GOOGLE_CLIENT_SECRET', 'TWEAK_GA_MEASUREMENT_ID', 'TWEAK_GA_API_SECRET')) {
        if (-not [Environment]::GetEnvironmentVariable($n)) { $problems += "환경 변수 $n 이 없습니다." }
    }
    if (& git status --porcelain) { $problems += '커밋하지 않은 변경이 있습니다.' }
    if ($problems) { throw ("배포용으로 만들 수 없습니다.`n- " + ($problems -join "`n- ")) }
}

if ($UpdateRepo) {
    if ($UpdateRepo -notmatch '^[\w.-]+/[\w.-]+$') { throw "-UpdateRepo는 owner/repo 형식이어야 합니다: $UpdateRepo" }
    $env:TWEAK_UPDATE_REPO = $UpdateRepo
}

function Show-Setting([string]$Label, [string[]]$Names) {
    $set = @($Names | Where-Object { [Environment]::GetEnvironmentVariable($_) }).Count -eq $Names.Count
    $state = if ($set) { '넣음' } else { '없음' }
    Write-Host ("  {0,-22} {1}" -f $Label, $state)
}
Write-Host "TWeak $Version $(if ($StoreOnly) { 'Store 패키지를' } else { '설치 파일을' }) 만듭니다."
Show-Setting '자동 업데이트 저장소' @('TWEAK_UPDATE_REPO')
Show-Setting '구글 드라이브 동기화' @('TWEAK_GOOGLE_CLIENT_ID', 'TWEAK_GOOGLE_CLIENT_SECRET')
Show-Setting '사용 통계' @('TWEAK_GA_MEASUREMENT_ID', 'TWEAK_GA_API_SECRET')
if (-not $StoreOnly) { Write-Host "  makensis               $MakeNsis" }

# 라이브러리를 바꾸고 라이선스 고지를 다시 만들지 않았으면 여기서 멈춘다.
& python -X utf8 (Join-Path $Root 'tools\licenses.py') --check
if ($LASTEXITCODE -ne 0) { throw '오픈소스 라이선스 고지를 확인하지 못했습니다.' }

if (-not $SkipBuild) {
    # 실행 파일에 남는 소스 경로에서 이 PC의 사용자 폴더와 저장소 위치를 뺀다.
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    # Visual C++ 런타임을 실행 파일에 넣는다. 런타임이 없는 PC에서도 켜져야 한다.
    $flags = @('-Ctarget-feature=+crt-static', "--remap-path-prefix=$env:USERPROFILE=user", "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$Root=tweak")
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
    & cargo build --release --locked -p tw-app -p tw-startup
    if ($LASTEXITCODE -ne 0) { throw "릴리스 빌드 실패 ($LASTEXITCODE)" }
}

# CARGO_TARGET_DIR로 다른 폴더에서 빌드할 수 있다 (켜져 있는 target\release\TWeak.exe를 건드리지 않게).
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }
$Exe = Join-Path $Target 'release\TWeak.exe'
$Assets = Join-Path $Root 'assets'
$Icon = Join-Path $Root 'crates\tw-app\assets\icon.ico'
foreach ($p in @($Exe, $Assets, $Icon)) { if (-not (Test-Path $p)) { throw "없습니다: $p" } }

# 배포할 실행 파일에 Windows 사용자 폴더 경로가 남았으면 만들지 않는다.
$bytes = [IO.File]::ReadAllBytes($Exe)
$latin = [Text.Encoding]::GetEncoding(28591)
if ($latin.GetString($bytes).IndexOf($latin.GetString([Text.Encoding]::UTF8.GetBytes($env:USERPROFILE)), [StringComparison]::OrdinalIgnoreCase) -ge 0) {
    throw "실행 파일에 사용자 폴더 경로($env:USERPROFILE)가 들어 있습니다."
}
# 저장소 위치도 남기지 않는다 (빌드한 PC의 폴더 이름).
if ($latin.GetString($bytes).IndexOf($latin.GetString([Text.Encoding]::UTF8.GetBytes($Root)), [StringComparison]::OrdinalIgnoreCase) -ge 0) {
    throw "실행 파일에 저장소 경로($Root)가 들어 있습니다."
}
if ($latin.GetString($bytes).Contains('VCRUNTIME140')) { throw '실행 파일에 Visual C++ 런타임이 따로 필요합니다 (crt-static이 빠졌습니다).' }
# 콘솔 프로그램으로 빌드되면 켤 때 빈 콘솔 창이 뜬다 (PE 머리말의 Subsystem: 2 = 창, 3 = 콘솔).
$subsystem = [BitConverter]::ToUInt16($bytes, [BitConverter]::ToInt32($bytes, 60) + 24 + 68)
if ($subsystem -ne 2) { throw "실행 파일이 창 프로그램이 아닙니다 (Subsystem $subsystem)." }

$Dist = Join-Path $Root 'dist'
New-Item -ItemType Directory -Force $Dist | Out-Null

if (-not $StoreOnly) {
    $Out = Join-Path $Dist "TWeak-Setup-$Version.exe"
    & $MakeNsis /V2 /INPUTCHARSET UTF8 `
        "/DVERSION=$Version" "/DVI_VERSION=$ViVersion" `
        "/DSRC_EXE=$Exe" "/DSRC_ASSETS=$Assets" "/DICON=$Icon" "/DOUT_FILE=$Out" `
        (Join-Path $PSScriptRoot 'tweak.nsi')
    if ($LASTEXITCODE -ne 0) { throw "makensis 실패 ($LASTEXITCODE)" }

    $item = Get-Item $Out
    $hash = (Get-FileHash $Out -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host ''
    Write-Host "만들었습니다: $Out"
    Write-Host ("  크기    {0:N1} MB ({1} bytes)" -f ($item.Length / 1MB), $item.Length)
    Write-Host "  SHA-256 $hash"
}

if ($Store) {
    & (Join-Path $Root 'tools\store\pack.ps1') -BuildDir (Split-Path $Exe) -Version $Version -OutDir $Dist
}
