param(
  [string]$ExePath = "",
  [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
$bases = @(
  "HKCU:\Software\Classes\Directory\shell\ColaSvn",
  "HKCU:\Software\Classes\*\shell\ColaSvn",
  "HKCU:\Software\Classes\Directory\Background\shell\ColaSvn"
)
$legacy = @(
  "HKCU:\Software\Classes\Directory\shell\RustSVN",
  "HKCU:\Software\Classes\*\shell\RustSVN",
  "HKCU:\Software\Classes\Directory\Background\shell\RustSVN"
)

function Remove-ColaSvnMenu {
  foreach ($b in ($bases + $legacy)) {
    if (Test-Path -LiteralPath $b) { Remove-Item -LiteralPath $b -Recurse -Force }
  }
  Write-Host "Removed ColaSvn Explorer context menu (HKCU only)."
}

if ($Uninstall) {
  Remove-ColaSvnMenu
  exit 0
}

if (-not $ExePath) {
  $defaultExe = Join-Path $PSScriptRoot "..\bin\ColaSvn.exe"
  if (Test-Path -LiteralPath $defaultExe) { $ExePath = (Resolve-Path -LiteralPath $defaultExe).Path }
}
if (-not $ExePath -or -not (Test-Path -LiteralPath $ExePath)) {
  throw "ExePath not found. Pass -ExePath 'C:\path\to\ColaSvn.exe'"
}
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
foreach ($b in $legacy) {
  if (Test-Path -LiteralPath $b) { Remove-Item -LiteralPath $b -Recurse -Force }
}

function Set-SubMenu {
  param(
    [string]$Base,
    [string]$Exe,
    [array]$Verbs
  )
  if (Test-Path -LiteralPath $Base) { Remove-Item -LiteralPath $Base -Recurse -Force }
  $iconsDir = Join-Path (Split-Path -Parent $Exe) "icons"
  # 优先使用新目录，避免 Windows 资源管理器缓存旧图标
  $actionIconsDir = $iconsDir
  foreach ($name in @("colored2", "colored")) {
    $candidate = Join-Path $iconsDir $name
    if (Test-Path -LiteralPath $candidate) { $actionIconsDir = $candidate; break }
  }
  $brandLogo = Join-Path $iconsDir "brand\logo.ico"
  $logoIco = if (Test-Path -LiteralPath $brandLogo) { $brandLogo } else { Join-Path $iconsDir "logo.ico" }
  $rootIcon = if (Test-Path -LiteralPath $logoIco) { $logoIco } else { $Exe }
  New-Item -Path $Base -Force | Out-Null
  Set-ItemProperty -LiteralPath $Base -Name "MUIVerb" -Value "ColaSvn"
  Set-ItemProperty -LiteralPath $Base -Name "Icon" -Value $rootIcon
  Set-ItemProperty -LiteralPath $Base -Name "ColaSvnExe" -Value $Exe
  $hkcrBase = $Base -replace '^HKCU:\\Software\\Classes\\', ''
  Set-ItemProperty -LiteralPath $Base -Name "ExtendedSubCommandsKey" -Value "$hkcrBase\submenu"
  $subShell = Join-Path $Base "submenu\shell"
  for ($i = 0; $i -lt $Verbs.Count; $i++) {
    $v = $Verbs[$i]
    $name = $v[0]; $label = $v[1]; $arg = $v[2]; $action = $v[3]
    $keyName = '{0:00}_{1}' -f ($i + 1), $name
    $verbKey = Join-Path $subShell $keyName
    New-Item -Path $verbKey -Force | Out-Null
    Set-Item -LiteralPath $verbKey -Value $label
    Set-ItemProperty -LiteralPath $verbKey -Name "MUIVerb" -Value $label
    $iconKey = if ($action -eq "showlog") { "log" } else { $action }
    $actionIco = Join-Path $actionIconsDir "$iconKey.ico"
    if (-not (Test-Path -LiteralPath $actionIco)) { $actionIco = Join-Path $iconsDir "$iconKey.ico" }
    Set-ItemProperty -LiteralPath $verbKey -Name "Icon" -Value $(if (Test-Path -LiteralPath $actionIco) { $actionIco } else { $rootIcon })
    $cmdKey = Join-Path $verbKey "command"
    New-Item -Path $cmdKey -Force | Out-Null
    $cmd = '"' + $Exe + '" --action ' + $action + ' --path "' + $arg + '"'
    Set-Item -LiteralPath $cmdKey -Value $cmd
  }
}

Set-SubMenu -Base $bases[0] -Exe $ExePath -Verbs @(
  @("update", "更新", "%1", "update"),
  @("commit", "提交…", "%1", "commit"),
  @("revert", "还原…", "%1", "revert"),
  @("showlog", "日志", "%1", "showlog"),
  @("cleanup", "清理工作副本…", "%1", "cleanup"),
  @("repobrowser", "仓库浏览", "%1", "repobrowser"),
  @("main", "主菜单", "%1", "main")
)
Set-SubMenu -Base $bases[1] -Exe $ExePath -Verbs @(
  @("update", "更新", "%1", "update"),
  @("commit", "提交…", "%1", "commit"),
  @("revert", "还原…", "%1", "revert"),
  @("showlog", "日志", "%1", "showlog"),
  @("repobrowser", "仓库浏览", "%1", "repobrowser"),
  @("diff", "与基准比较", "%1", "diff"),
  @("resolve", "标记为解决", "%1", "resolve"),
  @("main", "主菜单", "%1", "main")
)
Set-SubMenu -Base $bases[2] -Exe $ExePath -Verbs @(
  @("update", "更新", "%V", "update"),
  @("commit", "提交…", "%V", "commit"),
  @("revert", "还原…", "%V", "revert"),
  @("showlog", "日志", "%V", "showlog"),
  @("cleanup", "清理工作副本…", "%V", "cleanup"),
  @("repobrowser", "仓库浏览", "%V", "repobrowser"),
  @("main", "主菜单", "%V", "main")
)

Write-Host "Installed ColaSvn Explorer context menu -> $ExePath"
Write-Host "On Windows 11 you may find it under 'Show more options'."