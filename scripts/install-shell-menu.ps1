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

$guid = "{9C6D1B6E-3F3B-4B8F-9C34-7A5E2E9A71D4}"
$handlers = @(
  "HKCU:\Software\Classes\Directory\shellex\ContextMenuHandlers\ColaSvn",
  "HKCU:\Software\Classes\Directory\Background\shellex\ContextMenuHandlers\ColaSvn",
  "HKCU:\Software\Classes\Drive\shellex\ContextMenuHandlers\ColaSvn"
)
function Remove-ColaSvnMenu {
  foreach ($b in ($bases + $legacy)) {
    if (Test-Path -LiteralPath $b) { Remove-Item -LiteralPath $b -Recurse -Force }
  }
  foreach ($h in $handlers) { if (Test-Path -LiteralPath $h) { Remove-Item -LiteralPath $h -Recurse -Force } }
  $clsid = "HKCU:\Software\Classes\CLSID\$guid"
  if (Test-Path -LiteralPath $clsid) { Remove-Item -LiteralPath $clsid -Recurse -Force }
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
  # 根图标直接使用 exe 内嵌图标：独立 .ico 路径每次右键都有约 1 秒延迟
  $rootIcon = $Exe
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

$shellExtDll = Join-Path (Split-Path -Parent $ExePath) "ColaSvnShellExt.dll"
if (Test-Path -LiteralPath $shellExtDll) {
  # 动态右键菜单 Shell 扩展：按目录是否为 SVN 工作副本决定显示哪些项
  foreach ($b in @($bases[0], $bases[2])) {
    if (Test-Path -LiteralPath $b) { Remove-Item -LiteralPath $b -Recurse -Force }
  }
  $clsid = "HKCU:\Software\Classes\CLSID\$guid"
  New-Item -Path "$clsid\InprocServer32" -Force | Out-Null
  Set-Item -LiteralPath $clsid -Value "ColaSvn Shell Extension"
  Set-ItemProperty -LiteralPath "$clsid\InprocServer32" -Name "(Default)" -Value "mscoree.dll"
  Set-ItemProperty -LiteralPath "$clsid\InprocServer32" -Name "ThreadingModel" -Value "Both"
  Set-ItemProperty -LiteralPath "$clsid\InprocServer32" -Name "Class" -Value "ColaSvnShellExt.ColaSvnContextMenu"
  Set-ItemProperty -LiteralPath "$clsid\InprocServer32" -Name "Assembly" -Value "ColaSvnShellExt, Version=1.0.0.0, Culture=neutral, PublicKeyToken=null"
  Set-ItemProperty -LiteralPath "$clsid\InprocServer32" -Name "CodeBase" -Value ("file:///" + ($shellExtDll -replace '\\', '/'))
  Set-ItemProperty -LiteralPath "$clsid\InprocServer32" -Name "RuntimeVersion" -Value "v4.0.30319"
  foreach ($h in $handlers) {
    $parent = Split-Path $h -Parent
    if (-not (Test-Path -LiteralPath $parent)) { New-Item -Path $parent -Force | Out-Null }
    if (Test-Path -LiteralPath $h) { Remove-Item -LiteralPath $h -Recurse -Force }
    New-Item -Path $h -Force | Out-Null
    Set-Item -LiteralPath $h -Value $guid
    Set-ItemProperty -LiteralPath $h -Name "ColaSvnExe" -Value $ExePath
  }
  Write-Host "Installed ColaSvn dynamic context menu extension (shell-ext) -> $shellExtDll"
} else {
  Set-SubMenu -Base $bases[0] -Exe $ExePath -Verbs @(
  @("checkout", "检出 / 迁出…", "%1", "checkout"),
  @("update", "更新", "%1", "update"),
  @("commit", "提交…", "%1", "commit"),
  @("revert", "还原…", "%1", "revert"),
  @("showlog", "日志", "%1", "showlog"),
  @("switch", "切换分支 / 标签…", "%1", "switch"),
  @("cleanup", "清理工作副本…", "%1", "cleanup"),
  @("repobrowser", "仓库浏览", "%1", "repobrowser"),
  @("main", "主菜单", "%1", "main")
  )
}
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
if (-not (Test-Path -LiteralPath $shellExtDll)) {
Set-SubMenu -Base $bases[2] -Exe $ExePath -Verbs @(
  @("checkout", "检出 / 迁出…", "%V", "checkout"),
  @("update", "更新", "%V", "update"),
  @("commit", "提交…", "%V", "commit"),
  @("revert", "还原…", "%V", "revert"),
  @("showlog", "日志", "%V", "showlog"),
  @("switch", "切换分支 / 标签…", "%V", "switch"),
  @("cleanup", "清理工作副本…", "%V", "cleanup"),
  @("repobrowser", "仓库浏览", "%V", "repobrowser"),
  @("main", "主菜单", "%V", "main")
)
}

Write-Host "Installed ColaSvn Explorer context menu -> $ExePath"
Write-Host "On Windows 11 you may find it under 'Show more options'."