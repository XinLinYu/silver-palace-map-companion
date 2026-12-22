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
《白银之城 · 寻迹图鉴》全收集地图悬浮助手 v0.4.0
============================================================

【v0.4.0 核心升级亮点】
1. 双层混合语义纵轴高度标记系统（相对当前地图层，支持全图 1,629 处点位）：
   - 离线融合 1,035 张 3D 实机截图与 6144×4096 俯视底图切片多模态分类，内置完整 1,629 点位纵轴高度语义库，精细区分 6 档状态：「空中悬空（气球/悬吊）」「高处露天（屋顶/脚手架/高台）」「建筑室内（需进门房间）」「本层平地（留白无干扰）」「低处下沉（桥洞/河岸下层/下层水渠）」以及「高度存疑（? 标记）」；
   - 严格遵循“切到哪层仅看哪层、高度相对当前层基准面”原则：进入下水道 B1~B4 地图时，该层平地宝箱绝不误标地下，仅标出该层内部的高架栈道或下层水渠落差；
   - 方案 A 维多利亚金属圆徽角标：12 点钟双层/单层香槟金尖冠（空中/高处）、6 点钟冷青铜下指尖坠（遇保险箱 4 位密码胶囊自动避让至左下 7:30 位）、10:30 暗釉银框拱门微章（建筑室内）与琥珀金「?」微章（存疑或未来新增未覆盖标点自动兜底）；
   - 重叠点（×2/×3）自动按从高到低排座次；「轨迹与显示」内新增一键纵轴高度筛选（飞索扫房顶专用）与角标开关；详情弹窗支持 1 键手动校准高度并随进度 JSON 同步备份。
2. 高精度亚像素小地图定位 & 平滑绕圈轨迹（低占零卡顿）：
   - 独立低优先级后台线程精准识别左上角小地图，同时兼容「固定北朝上」与「随镜头视角旋转」双模式；
   - 采用向心 Catmull-Rom 样条曲线记录最近 10 分钟路线（支持 5/8/10/15 分钟切换与一键清空），原地绕圈、小巷折返顺滑还原；
   - 内置窗口遮挡检测与小地图圆环门控：打开游戏大地图、菜单或助手遮挡左上角时自动休眠暂停采样，绝不乱跳；传送或跨层恢复自动断开分段，不拉穿墙直线；
   - 在游戏内按 M 打开大地图并触发「对齐大地图」(Alt+S) 时，同步识别画面中的黄色人物箭头一键校准位置；
   - 浮球或隐藏后台跑图期间静默内存记点、零前端唤醒，确保游戏帧率零掉帧。
2. 44px 英伦罗盘边缘小浮球 + 智能鼠标穿透防误触：
   - 正常 3D 跑图/战斗隐藏指针期间，浮球 100% 鼠标点击穿透、不抢焦点，左键攻击直接穿透进游戏；
   - 按住 Alt 呼出指针，或打开菜单/切回桌面出现系统指针时，浮球自动亮起香槟金环供点击展开或拖拽停靠。
3. 维多利亚黑金无边框界面 + 全套 39 枚暗釉金属圆徽收集物图标：
   - 全套 39 枚维多利亚暗釉金属斜边圆徽内置于程序本体，单 Canvas 满帧渲染，覆盖 1,629 处收集点位与 7 层地下下水道自动识别；
   - 开局默认隐藏 4 种可刷新采集物，支持多结果搜索联想（搜保险箱 / 4 位密码 / 区域直达）。
4. 免科学上网国内高速镜像：
   - 开箱即用完整版已附带离线核心底图与全部标点数据，点击点位查看实机攻略截图时自动择优国内 CDN 镜像按需缓存。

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
$fullRoot = Join-Path $stageFull "白银之城全收集地图助手_v0.4.0_开箱即用完整版"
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

$zipFull = Join-Path $distDir "白银之城全收集地图助手_v0.4.0_开箱即用完整版.zip"
if (Test-Path $zipFull) { Remove-Item $zipFull -Force }
Compress-Archive -Path $fullRoot -DestinationPath $zipFull -CompressionLevel Optimal

# Keep unpacked full portable folder synced for direct launching
$unpackedFull = Join-Path $distDir "白银之城全收集地图助手_v0.4.0_开箱即用完整版"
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
$liteRoot = Join-Path $stageLite "白银之城全收集地图助手_v0.4.0_轻量单文件版"
New-Item -ItemType Directory -Force -Path $liteRoot | Out-Null

Copy-Item $releaseExe (Join-Path $liteRoot $exeName) -Force
Set-Content -Path (Join-Path $liteRoot "使用说明.txt") -Value $readmeText -Encoding UTF8

$zipLite = Join-Path $distDir "白银之城全收集地图助手_v0.4.0_轻量单文件版.zip"
if (Test-Path $zipLite) { Remove-Item $zipLite -Force }
Compress-Archive -Path $liteRoot -DestinationPath $zipLite -CompressionLevel Optimal

# Cleanup staging folders and any stale v0.1.0 / v0.2.0 / v0.3.0 artifacts so release-dist stays clean
Remove-Item $stageFull -Recurse -Force
Remove-Item $stageLite -Recurse -Force
Get-ChildItem $distDir -Filter "*v0.1.0*" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
Get-ChildItem $distDir -Filter "*v0.2.0*" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
Get-ChildItem $distDir -Filter "*v0.3.0*" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force

Write-Output "=== Packaged v0.4.0 Release Archives ==="
Get-ChildItem $distDir -Filter "*v0.4.0*.zip" | ForEach-Object {
    $hash = (Get-FileHash $_.FullName -Algorithm SHA256).Hash
    Write-Output ("{0} : {1:N2} MB | SHA256={2}" -f $_.Name, ($_.Length / 1MB), $hash)
}
