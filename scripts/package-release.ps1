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
- 新增「小游戏助手 · 咖啡工坊」：支持纯视觉提示与自动执行双模式，覆盖顾客订单识别、温控与打奶泡进度求解，内置切窗、移鼠接管与 Alt+F10 三重急停保护。
- 新增「小游戏助手 · 红藤秘弈」：支持本机离线 OCR 识牌算分、用印与桌边服务商店决策、全自动闭环执行与本地学习库，配备顶部状态条与右侧实况 HUD。
- 红藤自动化深度加固：修复低置信度分数重读卡死、用印选牌、强化牌悬停识别、六槽知情者定位及 Alt+G 启停修饰键冲突。
- 全端体验与性能优化：路线规划提速与双屏传送修复、手机副屏收起保活同步，新增远程串流/虚拟屏自动 WGC 适配。

【安全防封说明】
本工具纯看画面识别运行：0 注入、0 读内存、0 反编译，不改游戏文件，不需要管理员权限。

【快速上手】
1. 完整版请【完整解压】到任意文件夹后运行《白银之城全收集地图助手.exe》（勿在压缩包内直接双击或单独拖出 exe）。
2. 将《白银之城》画面设为【无边框窗口化】或【窗口化】。
3. 默认快捷键：Alt+M 展开大地图 / 收起为悬浮小地图，Alt+N 找最近未收集品并指路，Alt+Q 攻略大图瞬时快览，Alt+S 对齐游戏内 M 大地图，Alt+G 启停小游戏助手，Alt+F10 急停（均可在设置中修改）。
4. 操作速览：滚轮缩放 · 左键看密码/截图 · 右键标已收集（5 秒可撤销）· Alt+右键标「稍后再拿」· Shift+左键拖框批量标完。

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
$existingNotes = "1. 新增小游戏助手（咖啡工坊 & 红藤秘弈）：支持纯视觉提示与自动执行双模式、实时双 HUD 及多重急停保护。`n2. 红藤自动化实测加固：修复分数重读卡死、选牌类火漆用印、强化牌识别、知情者定位与 Alt+G 启停冲突。`n3. 路线规划、手机地图同步与捕获优化：路线规划提速、收起主窗保持手机同步，新增远程串流自动 WGC 适配。"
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
foreach ($zip in $zipFull, $zipLite) {
    $file = Get-Item -LiteralPath $zip
    Write-Output ("{0} : {1:N2} MB" -f $file.Name, ($file.Length / 1MB))
}
Write-Output "Updated manifest: $updateJsonPath"
