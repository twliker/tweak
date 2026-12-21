# Microsoft Store 패키지 만들기: 빌드한 실행 파일 → dist\TWeak-<버전>.msix
#
# tools\installer\build.ps1 -Store(또는 -Release)가 부른다. 설치 파일과 같은 실행 파일을 쓴다.
#
# - 서명하지 않는다. Store가 심사 뒤 서명하므로 이 파일을 이 PC에 바로 설치할 수는 없다.
# - 실행 파일은 복사본에만 관리자 권한 요구(requireAdministrator)를 넣는다. 설치 파일의 TWeak은 켜진 뒤 스스로 요청한다
#   (elevate.rs). 패키지에서는 그 방법을 쓸 수 없다.
# - 앱 이름·게시자는 identity.json(Partner Center의 제품 ID 화면 값)에 있다. displayName은 예약한 이름과 같아야 한다.

param(
    [Parameter(Mandatory)][string]$BuildDir,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$OutDir
)

$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Id = Get-Content (Join-Path $PSScriptRoot 'identity.json') -Raw -Encoding UTF8 | ConvertFrom-Json

function Find-Sdk([string]$Tool) {
    $bin = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $found = Get-ChildItem $bin -Directory -Filter '10.*' -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName "x64\$Tool" } |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $found) { throw "$Tool 을 찾지 못했습니다. Windows SDK를 설치하세요." }
    return $found
}
$Mt = Find-Sdk 'mt.exe'; $MakePri = Find-Sdk 'makepri.exe'; $MakeAppx = Find-Sdk 'makeappx.exe'

function Invoke-Tool([string]$Exe, [string[]]$Arguments) {
    $log = & $Exe @Arguments 2>&1
    if ($LASTEXITCODE -ne 0) { throw "$(Split-Path $Exe -Leaf) 실패 ($LASTEXITCODE)`n$($log -join "`n")" }
}

$Work = Join-Path $BuildDir 'store-package'
$Stage = Join-Path $Work 'files'
if (Test-Path $Work) { Remove-Item -Recurse -Force $Work }
New-Item -ItemType Directory -Force $Stage | Out-Null

Copy-Item (Join-Path $BuildDir 'TWeak.exe'), (Join-Path $BuildDir 'TWeakStartup.exe') $Stage
Copy-Item -Recurse (Join-Path $Root 'assets') (Join-Path $Stage 'assets')
Copy-Item -Recurse (Join-Path $PSScriptRoot 'tiles') (Join-Path $Stage 'Tiles')

# TWeak.exe: 지금 선언(DPI·공용 컨트롤)은 그대로 두고 권한만 바꾼다.
$exe = Join-Path $Stage 'TWeak.exe'
$xml = Join-Path $Work 'TWeak.manifest'
Invoke-Tool $Mt @('-nologo', "-inputresource:$exe;#1", "-out:$xml")
$text = [IO.File]::ReadAllText($xml)
$admin = $text.Replace('level="asInvoker"', 'level="requireAdministrator"')
if ($admin -eq $text) { throw 'TWeak.exe에서 바꿀 실행 권한 선언을 찾지 못했습니다.' }
[IO.File]::WriteAllText($xml, $admin)
Invoke-Tool $Mt @('-nologo', '-manifest', $xml, "-outputresource:$exe;#1")

# 시작 도우미: 권한 확인 없이 켜져야 한다.
$helper = Join-Path $Work 'TWeakStartup.manifest'
[IO.File]::WriteAllText($helper, @'
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
</assembly>
'@)
Invoke-Tool $Mt @('-nologo', '-manifest', $helper, "-outputresource:$(Join-Path $Stage 'TWeakStartup.exe');#1")

$manifest = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'AppxManifest.xml'))
$values = @{
    NAME = $Id.name; PUBLISHER = $Id.publisher; PUBLISHER_DISPLAY_NAME = $Id.publisherDisplayName
    DISPLAY_NAME = $Id.displayName; VERSION = "$Version.0"
}
foreach ($k in $values.Keys) { $manifest = $manifest.Replace("{{$k}}", [Security.SecurityElement]::Escape($values[$k])) }
[IO.File]::WriteAllText((Join-Path $Stage 'AppxManifest.xml'), $manifest)

# 타일 그림의 크기별 색인
$config = Join-Path $Work 'priconfig.xml'
Invoke-Tool $MakePri @('createconfig', '/cf', $config, '/dq', 'ko-KR', '/o')
# 크기별로 나누지 않고 resources.pri 하나로 만든다.
$c = [xml][IO.File]::ReadAllText($config)
$c.SelectNodes('//packaging') | ForEach-Object { [void]$_.ParentNode.RemoveChild($_) }
$c.Save($config)
$tiles = Join-Path $Work 'pri'
New-Item -ItemType Directory $tiles | Out-Null
Copy-Item -Recurse (Join-Path $Stage 'Tiles') $tiles
Invoke-Tool $MakePri @('new', '/pr', $tiles, '/cf', $config, '/mn', (Join-Path $Stage 'AppxManifest.xml'), '/of', (Join-Path $Stage 'resources.pri'), '/o')

$Out = Join-Path $OutDir "TWeak-$Version.msix"
Invoke-Tool $MakeAppx @('pack', '/o', '/h', 'SHA256', '/d', $Stage, '/p', $Out)

& python -X utf8 (Join-Path $PSScriptRoot 'verify.py') $Out $Version
if ($LASTEXITCODE -ne 0) { Remove-Item $Out; throw 'Store 패키지 검사에 실패했습니다.' }
Remove-Item -Recurse -Force $Work
