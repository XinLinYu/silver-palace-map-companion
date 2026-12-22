$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$releaseExe = Join-Path $root "src-tauri\target\release\silver-palace-map-companion.exe"
$distDir = Join-Path $root "release-dist"
$cacheDir = Join-Path $env:APPDATA "com.silverpalace.mapcompanion\pack-cache"

if (-not (Test-Path $releaseExe)) {
    throw "未找到编译后的 Release 可执行文件: $releaseExe"
}

New-Item -ItemType Directory -Force -Path $distDir | Out-Null

$readmeText = @"
============================================================
《白银之城 · 寻迹图鉴》全收集地图悬浮助手 v1.0.1
============================================================

【v1.0.1 修复与优化】
- 修复游戏内通过快捷键或点击浮球展开地图、再按快捷键收起后，浮球抢占前台焦点导致仍显示鼠标指针、键盘无法立刻控制游戏人物的问题：
  - 浮球窗口全程以无焦点（WS_EX_NOACTIVATE + SW_SHOWNOACTIVATE）方式展示与维护，彻底杜绝抢占游戏输入焦点；
  - 展开前自动记录当前游戏/外部前台窗口，收起或隐藏地图时优先将前台焦点无缝交还给游戏画面，收起即可直接操作人物。

【核心亮点】
1. 简约扁平化深色无边框 UI 与全分辨率零重叠布局：
   - 全面采用清爽克制的简约扁平化设计，去除冗余金色边框，视觉层次清晰不遮眼；
   - 顶部工具栏、侧栏清单、地下楼层栏、详情弹窗、框选栏与提示条采用弹性轨道排布，从最大化到 680×460 窄窗均零重叠、零错位。
2. 地面 ↔ 地下 7 层丝滑无缝定位与抗干扰轨迹跟踪：
   - 独立低优先级后台线程 4 线程并行匹配左上角小地图，兼容「固定朝北」与「随镜头旋转」双模式，12 处下水道地面出口与 7 层地下底图毫秒级丝滑切层、零黑闪零断点；
   - 增量轨迹推送与 16 桶合批 Catmull-Rom 曲线绘制，2,500 点轨迹流畅满帧；切换暂停菜单、背包、剧情、抽卡或大地图页面自动暂停不乱跳，返回游戏即刻恢复。
3. 双层混合语义纵轴高度标记系统（覆盖全图 1,629 处收集点）：
   - 精细区分「空中」「高处」「室内」「平地」「低处」「存疑（?）」6 档相对高度，支持一键筛选、角标开关与 1 键手动校准并随进度备份。
4. 44px 透明小浮球 + 全套 39 枚内置收集物圆徽 + 极致流畅性能：
   - 跑图战斗隐藏指针时 100% 鼠标点击穿透防误触，按住 Alt 或打开菜单出现指针即可点击展开并自动居中；
   - 预建多词搜索索引（支持空格多关键词组合搜宝箱/密码/城区）、单 Canvas 双档 LOD 精灵缓存与 rAF 合并定点缩放，切窗、浮球往返与缩放全程丝滑跟手。
5. 免代理国内直连镜像与自动历史备份：
   - 开箱即用完整版内置离线核心底图与全量点位数据，攻略实机截图按需择优国内镜像缓存；进度与 Gucia Library 互通，重要操作自动留存最近 5 份备份。

【安全防封说明】
本工具纯外部画面识别运行：零 DLL 注入、零内存读取、零游戏进程句柄、零低级键盘钩子，默认普通权限运行，无需管理员权限。

【快速上手（首次使用必看）】
1. 请将压缩包【完整解压】到任意文件夹后再双击运行《白银之城全收集地图助手.exe》；切勿在压缩软件内直接双击或单独拖出 .exe，否则无法读取同目录 pack-data 离线底图。
2. 请将《白银之城》游戏画面设为【无边框窗口化】或【窗口化】。
3. 首次启动时后台会自动生成一次本地地图特征索引（约 5~10 秒，顶部弹出“地图定位已就绪”即可开始实时追踪；之后每次启动均秒就绪）。
4. 默认快捷键：Alt+M 展开/收起地图并自动居中人物，Alt+S 对齐游戏内已打开的 M 大地图（可在“设置”中自定义）。
5. 标记操作：左键点击标点查看 4 位保险箱密码与实机截图，右键单击秒标已收集（5 秒可撤销），Shift + 左键拖拽框选批量标完。

【开源署名与致谢】
收集物坐标、底图、图标与攻略数据来源于开源社区项目 Gucia Library · 白银之城全收集地图 (Hyperlayer)：
https://github.com/Mercynuonuo/gucia-library-map
遵循原作者署名与 MulanPSL-1.0 许可声明；永久免费，严禁用于任何付费售卖。
"@

$exeName = "白银之城全收集地图助手.exe"

# 1. Build Full Offline-Ready Portable ZIP (includes pack-data)
$stageFull = Join-Path $distDir "_stage_full"
if (Test-Path $stageFull) { Remove-Item $stageFull -Recurse -Force }
$fullRoot = Join-Path $stageFull "白银之城全收集地图助手_v1.0.1_开箱即用完整版"
New-Item -ItemType Directory -Force -Path "$fullRoot\pack-data\assets\floors" | Out-Null

Copy-Item $releaseExe (Join-Path $fullRoot $exeName) -Force
Set-Content -Path (Join-Path $fullRoot "使用说明.txt") -Value $readmeText -Encoding UTF8

if (-not (Test-Path (Join-Path $cacheDir "data.js"))) {
    throw "未找到已缓存的玩家包核心数据: $cacheDir"
}
foreach ($f in @("data.js", "indoor-data.js", "LICENSE", "README.md")) {
    $src = Join-Path $cacheDir $f
    if (Test-Path $src) { Copy-Item $src (Join-Path $fullRoot "pack-data\$f") -Force }
}
Copy-Item (Join-Path $cacheDir "assets\map.webp") (Join-Path $fullRoot "pack-data\assets\map.webp") -Force
Copy-Item (Join-Path $cacheDir "assets\floors\*") (Join-Path $fullRoot "pack-data\assets\floors\") -Force

$zipFull = Join-Path $distDir "白银之城全收集地图助手_v1.0.1_开箱即用完整版.zip"
if (Test-Path $zipFull) { Remove-Item $zipFull -Force }
Compress-Archive -Path $fullRoot -DestinationPath $zipFull -CompressionLevel Optimal

# Keep unpacked full portable folder synced for direct launching
$unpackedFull = Join-Path $distDir "白银之城全收集地图助手_v1.0.1_开箱即用完整版"
if (Test-Path $unpackedFull) { Remove-Item $unpackedFull -Recurse -Force }
New-Item -ItemType Directory -Force -Path "$unpackedFull\pack-data\assets\floors" | Out-Null
Copy-Item $releaseExe (Join-Path $unpackedFull $exeName) -Force
Set-Content -Path (Join-Path $unpackedFull "使用说明.txt") -Value $readmeText -Encoding UTF8
foreach ($f in @("data.js", "indoor-data.js", "LICENSE", "README.md")) {
    $src = Join-Path $cacheDir $f
    if (Test-Path $src) { Copy-Item $src (Join-Path $unpackedFull "pack-data\$f") -Force }
}
Copy-Item (Join-Path $cacheDir "assets\map.webp") (Join-Path $unpackedFull "pack-data\assets\map.webp") -Force
Copy-Item (Join-Path $cacheDir "assets\floors\*") (Join-Path $unpackedFull "pack-data\assets\floors\") -Force

# 2. Build Lightweight Online-Download Single-EXE Portable ZIP
$stageLite = Join-Path $distDir "_stage_lite"
if (Test-Path $stageLite) { Remove-Item $stageLite -Recurse -Force }
$liteRoot = Join-Path $stageLite "白银之城全收集地图助手_v1.0.1_轻量单文件版"
New-Item -ItemType Directory -Force -Path $liteRoot | Out-Null

Copy-Item $releaseExe (Join-Path $liteRoot $exeName) -Force
Set-Content -Path (Join-Path $liteRoot "使用说明.txt") -Value $readmeText -Encoding UTF8

$zipLite = Join-Path $distDir "白银之城全收集地图助手_v1.0.1_轻量单文件版.zip"
if (Test-Path $zipLite) { Remove-Item $zipLite -Force }
Compress-Archive -Path $liteRoot -DestinationPath $zipLite -CompressionLevel Optimal

# Cleanup staging folders and any stale v0.1.0 - v1.0.0 artifacts so release-dist stays clean
Remove-Item $stageFull -Recurse -Force
Remove-Item $stageLite -Recurse -Force
Get-ChildItem $distDir -Filter "*v0.1.0*" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
Get-ChildItem $distDir -Filter "*v0.2.0*" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
Get-ChildItem $distDir -Filter "*v0.3.0*" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
Get-ChildItem $distDir -Filter "*v0.4.0*" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
Get-ChildItem $distDir -Filter "*v1.0.0*" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force

Write-Output "=== Packaged v1.0.1 Release Archives ==="
Get-ChildItem $distDir -Filter "*v1.0.1*.zip" | ForEach-Object {
    $hash = (Get-FileHash $_.FullName -Algorithm SHA256).Hash
    Write-Output ("{0} : {1:N2} MB | SHA256={2}" -f $_.Name, ($_.Length / 1MB), $hash)
}
