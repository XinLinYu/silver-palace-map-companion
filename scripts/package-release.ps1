$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$tauriConfPath = Join-Path $root "src-tauri\tauri.conf.json"
$tauriConf = Get-Content $tauriConfPath -Raw -Encoding UTF8 | ConvertFrom-Json
$version = [string]$tauriConf.version
if ([string]::IsNullOrWhiteSpace($version)) {
    throw "无法从 tauri.conf.json 读取版本号"
}
$verTag = "v$version"

$releaseExe = Join-Path $root "src-tauri\target\release\silver-palace-map-companion.exe"
$distDir = Join-Path $root "release-dist"
$cacheDir = Join-Path $env:APPDATA "com.silverpalace.mapcompanion\pack-cache"

if (-not (Test-Path $releaseExe)) {
    throw "未找到编译后的 Release 可执行文件: $releaseExe"
}

New-Item -ItemType Directory -Force -Path $distDir | Out-Null

$readmeText = @"
============================================================
《白银之城 · 寻迹图鉴》全收集地图悬浮助手 $verTag
============================================================

【$verTag 更新亮点】
- 靠近自动感应 HUD：跑图时自动感应附近未收集物，实时显示相对朝向箭头、距离档位、保险箱密码与前置提醒，支持 Alt+1~5 秒标收集、Alt+X 5 秒撤销与自动避让小地图。
- 上游地图数据自动热更新：启动静默检测 Gucia Library 新点位与攻略更新，自动增量同步并无感原地刷新，无需重启或手动重下。
- Win11 HDR 检测与 WGC 截屏后端：自动识别显示器 HDR 状态与 SDR 白电平，一键或自动切换 Windows.Graphics.Capture 保色色调映射，彻底告别 HDR 下偏灰过曝与定位失效。
- 异形屏小地图校准与定位诊断工作台：支持 21:9 带鱼屏、16:10 笔记本等比例自动探测与分组存档，工作台提供实时宽域预览、一键自动侦测及圆环拖拽微调。
- 快捷键按键录制器与冲突阻断：点击直接录制新组合键，录制期间自动暂挂全局热键，实时校验主键重复、HUD 热键冲突与系统占用。

【安全防封说明】
本工具纯外部画面识别运行：零 DLL 注入、零内存读取、零游戏进程句柄、零低级键盘钩子，默认普通权限运行，无需管理员权限。

【快速上手】
1. 完整版请【完整解压】到任意文件夹后运行《白银之城全收集地图助手.exe》（勿在压缩包内直接双击或单独拖出 exe）。
2. 将《白银之城》画面设为【无边框窗口化】或【窗口化】。
3. 默认快捷键：Alt+M 展开/收起地图并居中人物，Alt+S 对齐游戏内 M 大地图（可在设置中修改）。
4. 操作速览：滚轮缩放 · 左键看密码/截图 · 右键标已收集（5 秒可撤销）· Shift+左键框选批量标完。

【致谢与许可说明】
本桌面助手的原创程序代码基于 MIT License 开源，永久免费，严禁任何付费售卖。
地图点位、底图与攻略截图来源于社区项目 Gucia Library · 白银之城全收集地图 (Hyperlayer)：
https://github.com/Mercynuonuo/gucia-library-map
注：上游 MulanPSL-1.0 仅适用于其列明的原创程序代码；地图数据不列入该代码许可，游戏底图与实机截图等素材权利归各自权利人所有，不授予转载或商业使用权。
"@

$exeName = "白银之城全收集地图助手.exe"
$updaterAssetName = "SilverPalaceMapCompanion.exe"

# 1. Copy standalone ASCII-named EXE for reliable China-direct auto-updater downloads
$updaterAssetPath = Join-Path $distDir $updaterAssetName
Copy-Item $releaseExe $updaterAssetPath -Force
$exeHash = (Get-FileHash $updaterAssetPath -Algorithm SHA256).Hash.ToLowerInvariant()
$exeSize = (Get-Item $updaterAssetPath).Length

# 2. Build Full Offline-Ready Portable ZIP (includes pack-data)
$stageFull = Join-Path $distDir "_stage_full"
if (Test-Path $stageFull) { Remove-Item $stageFull -Recurse -Force }
$fullFolderName = "白银之城全收集地图助手_${verTag}_开箱即用完整版"
$fullRoot = Join-Path $stageFull $fullFolderName
New-Item -ItemType Directory -Force -Path "$fullRoot\pack-data\assets\floors" | Out-Null

Copy-Item $releaseExe (Join-Path $fullRoot $exeName) -Force
Set-Content -Path (Join-Path $fullRoot "使用说明.txt") -Value $readmeText -Encoding UTF8

if (-not (Test-Path (Join-Path $cacheDir "data.js"))) {
    throw "未找到已缓存的玩家包核心数据: $cacheDir"
}
foreach ($f in @("data.js", "indoor-data.js", ".pack_ref", "LICENSE", "README.md")) {
    $src = Join-Path $cacheDir $f
    if (Test-Path $src) { Copy-Item $src (Join-Path $fullRoot "pack-data\$f") -Force }
}
Copy-Item (Join-Path $cacheDir "assets\map.webp") (Join-Path $fullRoot "pack-data\assets\map.webp") -Force
Copy-Item (Join-Path $cacheDir "assets\floors\*") (Join-Path $fullRoot "pack-data\assets\floors\") -Force

$zipFull = Join-Path $distDir "${fullFolderName}.zip"
if (Test-Path $zipFull) { Remove-Item $zipFull -Force }
Compress-Archive -Path $fullRoot -DestinationPath $zipFull -CompressionLevel Optimal

# Sync unpacked full portable folder for direct launching
$unpackedFull = Join-Path $distDir $fullFolderName
if (Test-Path $unpackedFull) { Remove-Item $unpackedFull -Recurse -Force }
New-Item -ItemType Directory -Force -Path "$unpackedFull\pack-data\assets\floors" | Out-Null
Copy-Item $releaseExe (Join-Path $unpackedFull $exeName) -Force
Set-Content -Path (Join-Path $unpackedFull "使用说明.txt") -Value $readmeText -Encoding UTF8
foreach ($f in @("data.js", "indoor-data.js", ".pack_ref", "LICENSE", "README.md")) {
    $src = Join-Path $cacheDir $f
    if (Test-Path $src) { Copy-Item $src (Join-Path $unpackedFull "pack-data\$f") -Force }
}
Copy-Item (Join-Path $cacheDir "assets\map.webp") (Join-Path $unpackedFull "pack-data\assets\map.webp") -Force
Copy-Item (Join-Path $cacheDir "assets\floors\*") (Join-Path $unpackedFull "pack-data\assets\floors\") -Force

# 3. Build Lightweight Online-Download Single-EXE Portable ZIP
$stageLite = Join-Path $distDir "_stage_lite"
if (Test-Path $stageLite) { Remove-Item $stageLite -Recurse -Force }
$liteFolderName = "白银之城全收集地图助手_${verTag}_轻量单文件版"
$liteRoot = Join-Path $stageLite $liteFolderName
New-Item -ItemType Directory -Force -Path $liteRoot | Out-Null

Copy-Item $releaseExe (Join-Path $liteRoot $exeName) -Force
Set-Content -Path (Join-Path $liteRoot "使用说明.txt") -Value $readmeText -Encoding UTF8

$zipLite = Join-Path $distDir "${liteFolderName}.zip"
if (Test-Path $zipLite) { Remove-Item $zipLite -Force }
Compress-Archive -Path $liteRoot -DestinationPath $zipLite -CompressionLevel Optimal

Remove-Item $stageFull -Recurse -Force
Remove-Item $stageLite -Recurse -Force

# 4. Sync repo root update.json with exact version, size, and SHA-256 for China-direct auto-updater
$updateJsonPath = Join-Path $root "update.json"
$existingNotes = "1. 新增靠近自动感应 HUD（实时方位箭头、密码与前置提示、Alt+1~5 秒标与 5 秒撤销）`n2. 上游地图数据自动检测与无感热更新`n3. Win11 HDR 自动检测与 WGC 保色色调映射截屏后端`n4. 异形屏（21:9/16:10）小地图自动适配与定位诊断校准工作台`n5. 快捷键按键录制器与系统/HUD 热键冲突阻断，同步大幅优化追踪与大地图对齐性能"
$existingMirrors = @()
if (Test-Path $updateJsonPath) {
    try {
        $oldManifest = Get-Content $updateJsonPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($oldManifest.version -eq $version -and $oldManifest.notes) {
            $existingNotes = [string]$oldManifest.notes
        }
        if ($oldManifest.mirrorUrls) { $existingMirrors = @($oldManifest.mirrorUrls) }
    } catch {}
}

$manifestObj = [ordered]@{
    version       = $version
    pubDate       = (Get-Date -Format "yyyy-MM-dd")
    notes         = $existingNotes
    assetName     = $updaterAssetName
    sha256        = $exeHash
    size          = [int64]$exeSize
    githubUrl     = "https://github.com/XinLinYu/silver-palace-map-companion/releases/download/$verTag/$updaterAssetName"
    mirrorUrls    = $existingMirrors
    proxyPrefixes = @(
        "https://gh-proxy.com/",
        "https://hk.gh-proxy.com/",
        "https://v6.gh-proxy.com/",
        "https://ghfast.top/"
    )
}
$manifestJson = (($manifestObj | ConvertTo-Json -Depth 4) -replace "`r`n", "`n") + "`n"
[System.IO.File]::WriteAllText($updateJsonPath, $manifestJson, (New-Object System.Text.UTF8Encoding($false)))

Write-Output "=== Packaged $verTag Release Artifacts ==="
Write-Output ("{0} : {1:N2} MB | SHA256={2}" -f $updaterAssetName, ($exeSize / 1MB), $exeHash)
Get-ChildItem $distDir -Filter "*${verTag}*.zip" | ForEach-Object {
    $hash = (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Output ("{0} : {1:N2} MB | SHA256={2}" -f $_.Name, ($_.Length / 1MB), $hash)
}
Write-Output "Updated manifest: $updateJsonPath"
