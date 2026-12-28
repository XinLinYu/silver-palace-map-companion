<p align="center">
  <img src="src-tauri/icons/icon.png" alt="Silver Palace · Trail Atlas icon" width="108" />
</p>

<h1 align="center">Silver Palace · Trail Atlas</h1>

<p align="center">
  An external interactive map &amp; all-collectibles companion for <strong>Silver Palace (白银之城 / 白銀之城)</strong> on Windows<br />
  <strong>0 injection · 0 memory access · 0 decompilation</strong> — live tracking, smart route planning, interactive phone companion sync, and all 1,568 collectibles at a glance
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Version-v1.4.0-3b82f6?style=flat-square" alt="Version v1.4.0" />
  <a href="https://github.com/XinLinYu/silver-palace-map-companion/releases">
    <img src="https://img.shields.io/github/downloads/XinLinYu/silver-palace-map-companion/total?style=flat-square&label=Downloads&color=f59e0b" alt="Total Downloads" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-00a6ee?style=flat-square" alt="Windows 10/11" />
  <img src="https://img.shields.io/badge/Safety-0%20injection%20%C2%B7%200%20memory%20access%20%C2%B7%200%20decompilation-10b981?style=flat-square" alt="0 injection · 0 memory access · 0 decompilation" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-5865f2?style=flat-square" alt="MIT License" />
  </a>
</p>

<p align="center">
  <a href="README.md">简体中文</a> · <strong>English</strong>
</p>

<p align="center">
  <a href="#whats-new-in-v140">What's New in v1.4.0</a> ·
  <a href="#highlights">Highlights</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#features">Features</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#hotkeys">Hotkeys</a> ·
  <a href="#faq">FAQ</a> ·
  <a href="#credits--license">Credits & License</a>
</p>

> [!TIP]
> Enjoying the companion? Consider giving it a **⭐ Star** at the top right so more Silver Palace players can find it!

---

## What's New in v1.4.0

> [!IMPORTANT]
> **Two Headline New Features arrive in v1.4.0!** Introducing **Smart Route Planning (Synced Across Every Surface)** and **Interactive Phone Map (Full PC-Parity Marker Controls + Mobile Route Planning + Real-Time Two-Way Sync)** — alongside Reactor Crystal Statistics, Upgrade Release Notes Modal, Deep Interactive Onboarding for v1.4.0, UI Scale (50%–150%), and end-to-end performance optimization.

### [Headline Feature] Smart Route Planning · Synced Everywhere

Stop backtracking across districts. Open **Plan Route** in the sidebar to generate an efficient sweep route with full real-time guidance across every screen:

- **Three planning strategies & flexible scope**: choose **Short sweep** (clear every eligible marker in scope), **Highest value** (target the top N Reactor Crystal payouts), or **Crystals per metre** (maximize crystal return per estimated distance — the two reward modes default to 20 stops, or enter `0` to include every crystal-yielding marker). Combine **current district / multi-district / whole city** with **surface / underground / both**, preview stop count, crystal value, and distance before starting.
- **Live sync across Main Map, Floating Minimap, Proximity HUD & Phone**: your active route polyline, numbered stop badges, remaining stop count, and distance stay completely synchronized across all four views. Both the Proximity HUD and Floating Minimap automatically track **Stop #1** of the active route, even after collapsing to the Floating Minimap with `Alt + M`.
- **Collect any stop without breaking your route**: whether you grab the **first stop, last stop, or any stop in the middle** along the way, the route stays intact — the collected stop is cleanly removed and tracking seamlessly advances to the new first remaining stop.
- **Smart underground grouping & pause/resume**: underground stops are grouped by scene and floor to minimize elevator/ladder backtracking. Skip stops on the fly, **Reorder from here** after teleporting, pause or resume across restarts (saved separately in `route.json`, kept clean from progress exports).

### [Headline Feature] Phone Map · Full PC-Parity Controls & Two-Way Sync

Turn your phone or tablet into a dedicated interactive second screen for Silver Palace — no app install, no cloud server required:

- **One-scan LAN pairing**: connect both devices to the same trusted private Wi-Fi/LAN, pick your network adapter in **Phone Map**, click **Start Sharing**, and scan the QR code in your phone browser. Sync stays live even when the PC main window is minimized to the Floating Minimap.
- **Full PC-parity marker controls on mobile**: tapping any marker on your phone opens the exact same rich detail card experience as on PC — **Track target, tag "Collect Later" (with reason pills), inspect guide notes & full-size location screenshots, one-tap copy 4-digit passcodes, mark collected, edit height calibration, and write personal notes** — with every action syncing **bidirectionally in real time** between phone and PC.
- **Plan routes right from your phone**: the mobile web app includes a full **Plan Route** sheet so you can pick modes, scope, preview, start, skip, or cancel routes without alt-tabbing out of the game — instantly syncing to your PC map, Floating Minimap, and Proximity HUD.
- **Private LAN-only security**: sharing is off by default and runs over local HTTP on your private network only. Each QR code pairs one browser session once; stopping sharing or quitting the app immediately invalidates previous sessions. If your phone cannot connect, check the selected adapter, Windows Private Network firewall rules, and router Wi-Fi client/AP isolation.

### More Highlights in v1.4.0

- **Reactor Crystal Statistics & Breakdown**: click the new **Reactor Crystal Stats** card in the sidebar to compare remaining quantities, unit values, and subtotals by **Type** or **District** across the whole city or current filter (city total includes "Collect Later"; safes count as 20, danger zones & wall puzzles 10, anecdotes included, Citizen Errands / Mind Pins / rewardless markers excluded, locked chests counted once at the chest; see the [crystal breakdown](docs/crystal-checklist.md)).
- **Upgrade Release Notes Modal & Deep v1.4.0 Interactive Guides**: on first launch after upgrading, a concise **What's New** modal summarizes the release; after clicking **OK**, upgrading users are guided directly through interactive hands-on walkthroughs for **Route Planning** and **Phone Map** (including exact QR spotlighting), while fresh installs get the complete full-feature tour.
- **UI Scale (50%–150%) & Smoother Transitions**: freely scale the interface from 50% to 150% under **Settings → Hotkeys & Theme** for HiDPI displays or larger text, paired with smoother sidebar view transitions.
- **End-to-End Performance Optimization**: optimized route computation, map & floating minimap redraw loops, HUD refresh throttling, and LAN mobile state syncing for consistently smooth, low-overhead performance even on 1,000+ stop routes.

<details>
<summary><strong>Previous Release Notes (v1.3.3)</strong></summary>

- **Map data & new collectibles**: Added support for the new columnar-table format in Gucia Library v1.0.3 while keeping backward compatibility, and bundled medallion icons, sidebar categories, tri-locale names, and height tags for Special Collectibles, Archival Codex, and Street Tales.
- **Fallback & cache protection**: Online map updates now stage and verify all data files and image headers before backing up the working cache and committing. If an update fails or cache files are damaged, the app automatically falls back to valid local/bundled/backup data without disrupting normal use.
- **Silent updates & ready popovers**: Map updates download silently in the background with no blocking popup. Once either a map update or app update is ready, its toolbar icon lights up and the update popover opens automatically; map updates apply live in place without restarting.

</details>

---

## Highlights

- **Screen-only tracking, safe for your account**: strictly **0 injection, 0 memory access, 0 decompilation**. It never touches game files or processes and needs **no admin rights**. Free, open source, and works with Windows 11 HDR and ultrawide screens.
- **[Headline] Smart Route Planning & Multi-Surface Sync**: plan **Short sweep / Highest value / Crystals per metre** routes across any districts and floors; paths and Stop #1 tracking stay live across the Main Map, Floating Minimap, Proximity HUD, and Phone, and collecting any stop mid-route preserves the route cleanly.
- **[Headline] Interactive Phone Map with Full PC Parity**: scan a LAN QR code to get a full interactive second-screen map on mobile — track, mark collected, tag "Collect Later", edit height/notes, copy passcodes, and plan routes with real-time two-way PC sync.
- **Live position, movement trail & sewer previews**: follows your character and facing direction automatically, switches underground sewer floors as you enter them (4 areas, 7 floors), draws your movement trail, and lets you hover surface sewer badges to preview real entrance photos.
- **Floating Minimap & Quick Peek (`Alt + M` / `Alt + Q`)**: press `Alt + M` to collapse into a click-through Floating Minimap (or mini orb) showing nearby spots, active routes, height tags, your trail, and a live compass; hold `Alt + Q` anytime in-game to Quick Peek the target's location photo and passcode without leaving the game.
- **Track Collectible, Crystal Stats & Proximity Alerts**: press `Alt + N` to lock onto the nearest uncollected item; track remaining **Reactor Crystals** by type or district; walking near uncollected spots pops up a HUD alert with direction, height, and 4-digit passcodes (`Alt + 1~5` quick-mark, `Alt + X` undo, plus "Collect Later").
- **Quick filters, presets, UI scale & languages**: filter **1,568 collectibles** by height or passcode, save up to 8 custom presets, scale the UI from 50% to 150%, switch live between Simplified Chinese, Traditional Chinese, and English, with automatic updates and **Gucia Library** save compatibility.

---

## Screenshots

<p align="center">
  <img src="docs/assets/screenshots/route-planning.jpg" alt="Headline Feature: Smart Route Planning with multi-surface sync" width="960" />
  <br />
  <strong>[Headline Feature] Smart Route Planning & Multi-Surface Sync</strong>
  <br />
  <sub>Choose Short sweep, Highest value, or Crystals per metre to draw numbered paths across districts and floors — collecting any stop along the way preserves the route and seamlessly tracks Stop #1</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/phone-map.jpg" alt="Headline Feature: Interactive Phone Map with PC-parity controls, mobile route planning, and two-way sync" width="960" />
  <br />
  <strong>[Headline Feature] Interactive Phone Map: PC-Parity Controls, Mobile Routing & Two-Way Sync</strong>
  <br />
  <sub>Scan the LAN QR code for a full interactive mobile companion: PC-identical marker detail card with passcode copy, tracking, Collect Later, height edit & notes (left), mobile route planner (center), and live synced active route bar (right)</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/player-trail.jpg" alt="Live positioning and movement trail" width="960" />
  <br />
  <strong>Live position & movement trail</strong>
  <br />
  <sub>Locks onto your position and facing direction while drawing where you've walked — see at a glance what you've cleared and what's ahead</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/overview.jpg" alt="Full collectibles map overview" width="960" />
  <br />
  <strong>Full-city collectibles overview</strong>
  <br />
  <sub>All 12 districts and 1,568 collectibles, featuring sidebar Reactor Crystal stats, Route Planning, Phone Map, custom filter presets, and the top-left Quick Filter Bar</sub>
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/crystal-stats.jpg" alt="Reactor Crystal Statistics breakdown by district and type" />
      <br />
      <strong>Reactor Crystal Statistics & Breakdown</strong>
      <br />
      <sub>Click the sidebar crystal card to inspect estimated remaining Reactor Crystals by district or marker type for both the full map and active filters</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/track-collectible.jpg" alt="Track Collectible and Find Nearest (Alt + N)" />
      <br />
      <strong>Track Collectible & Find Nearest (Alt + N)</strong>
      <br />
      <sub>Press Alt + N anytime to lock onto the nearest uncollected item in your current district with a live guide line and top status bar — skip or cancel anytime, or let it advance automatically when collected</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/floating-minimap.jpg" alt="Floating Minimap in rotate-with-view and fixed-north modes with synced route path" />
      <br />
      <strong>Floating Minimap, compass & synced routes</strong>
      <br />
      <sub>Press Alt + M to collapse into a Floating Minimap supporting rotate-with-view (left) or fixed north (right), complete with synced numbered route paths and bottom route status pill</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/proximity-hud.jpg" alt="Proximity HUD in gameplay passthrough and Alt interactive modes with synced route header" />
      <br />
      <strong>Proximity HUD & Route Stop #1 Tracking</strong>
      <br />
      <sub>Pops up near uncollected items (left) with synced route summary, Stop #1 tracking, arrows, heights, 4-digit passcodes, Alt + 1~5 quick-mark, and Alt + X undo; hold Alt for interactive buttons (right)</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/quick-peek.jpg" alt="Quick Peek Guide Photo Overlay (Alt + Q) for tracked item and sewer entrance" />
      <br />
      <strong>Quick Peek Guide Photo Overlay (Alt + Q)</strong>
      <br />
      <sub>Hold Alt + Q in-game for an instant overlay with location photo, height tag, and 4-digit passcode (left), or nearest sewer entrance photo when tracking underground items (right) — hides on release without stealing focus</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/quick-filter-presets.jpg" alt="Map Quick Filter Bar and Sidebar Custom Filter Presets" />
      <br />
      <strong>Quick Filter Bar & Custom Presets</strong>
      <br />
      <sub>Filter by height or "Password Only" right on the map (synced to Floating Minimap, Proximity HUD, and Alt + N), and save up to 8 custom filter presets in the sidebar</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/sewer-entry-preview.jpg" alt="Sewer entrance badge hover photo preview on the surface map" />
      <br />
      <strong>Sewer Entrance Photo Preview</strong>
      <br />
      <sub>Hover any sewer entrance badge on the surface map to preview its real location photo — left-click to enter the sewer layer, right-click to view full size</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/multilang-switch.jpg" alt="Live Multi-Language UI switch, UI Scale (50%-150%), and Hotkeys settings" />
      <br />
      <strong>Multi-Language UI, UI Scale & Hotkeys</strong>
      <br />
      <sub>Switch live between Simplified Chinese, Traditional Chinese, and English under Hotkeys & Theme, adjust 50%–150% UI Scale and accent colors, and rebind all global hotkeys</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/collect-later.jpg" alt="Collect Later filter list, clock map badges, and reason tags" />
      <br />
      <strong>"Collect Later" tags & sidebar filter</strong>
      <br />
      <sub>Tag blocked or timed items as "Collect Later" with a reason (missing prerequisite, wait time, can't find, too tough) — marked with clock icons on the map and filterable in one click from the sidebar</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/settings-overlay.jpg" alt="Grouped settings panel for Floating Minimap and HUD distance slider" />
      <br />
      <strong>Grouped Settings: minimap & alert distance</strong>
      <br />
      <sub>Organized into 5 auto-saving tabs: switch between Floating Minimap and mini orb, adjust opacity and orientation, and tune Proximity HUD distance with a 20%–80% slider</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/underground-sewer.jpg" alt="Underground sewer layers and district progress" />
      <br />
      <strong>7 sewer floors & district progress</strong>
      <br />
      <sub>Auto-switches floors when you enter the sewers (manual B1–B4 also available), with per-district progress and one-click jump or mark-all</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/elevation-filter.jpg" alt="Height filter and movement trail settings" />
      <br />
      <strong>Height filters & trail controls</strong>
      <br />
      <sub>Filter to "High / Sky" or "Indoor" items in Display & Trail settings, and adjust trail length or window opacity anytime</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/detail-safe.jpg" alt="Marker details, passcodes, crystal rewards, location photo, and quick actions" />
      <br />
      <strong>Marker details, 4-digit passcodes & crystal rewards</strong>
      <br />
      <sub>Left-click any marker for tips, an in-game location photo (click to zoom), 4-digit safe passcode (one-click copy), Reactor Crystal rewards, Track / Collect Later actions, custom notes, and height edits</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/search-passcode.jpg" alt="City-wide search and passcode lookup" />
      <br />
      <strong>Instant search & passcode lookup</strong>
      <br />
      <sub>Search by chest name, district, ID, mixed Chinese/English keywords, or type a 4-digit passcode directly, then hit Enter to jump straight there</sub>
    </td>
  </tr>
</table>

---

## Features

### 1. [Headline] Smart Route Planning & Multi-Surface Sync

- **Three planning strategies**:
  - **Short sweep**: builds a low-backtracking sweep through every eligible uncollected marker in scope.
  - **Highest value**: picks the top N highest Reactor Crystal rewards (defaults to 20; enter `0` to select all crystal-yielding markers).
  - **Crystals per metre**: optimizes for maximum crystal yield per estimated travel distance (also defaults to 20, `0` for all).
- **Custom scope & preview before launch**: target your **current district**, **selected districts**, or the **whole city**, across **surface**, **underground**, or **both**. Preview the stop count, total crystal value, estimated distance, and ordered stops before starting. Underground stops group by scene and floor (straight-line distance is used, so walls or stairs may require local detours).
- **Route stays intact when collecting any stop**: whether you collect the first stop, the final stop, or a convenient stop in the middle of your path, the route is preserved rather than cleared — the collected stop drops out and active tracking immediately updates to the new **Stop #1**.
- **Consistent across all 4 surfaces**: route polylines, numbered badges, remaining stops, and distance stay in sync across the **Main Map, Floating Minimap, Proximity HUD, and Phone Map**. Reorder from your current location after teleporting, skip individual stops, or pause and resume across app restarts (stored locally in `route.json`).

### 2. [Headline] Interactive Phone Map (PC-Parity Controls & Two-Way Sync)

- **Zero-install QR pairing**: select your LAN adapter in **Phone Map**, click **Start Sharing**, and scan the QR code from your phone or tablet browser. Supports dark/light themes and portrait/landscape layouts.
- **Full PC-parity marker interactions**: tap any marker on mobile to view its location screenshot (zoomable), notes, Reactor Crystal rewards, and 4-digit passcode (one-tap copy), and perform every PC action — **Track target, tag/untag "Collect Later" with reason tags, adjust height calibration, edit & save personal notes, and mark collected**.
- **Mobile route planning**: open **Plan Route** directly from the mobile bottom bar to configure strategies, preview stops, start, skip, or end routes without leaving your game. Every marker edit, tracked target, and route change syncs **two-way in real time** with the PC app even when minimized.
- **Private LAN-only design**: sharing is disabled by default, each QR code pairs once, and stopping sharing or closing the app invalidates old sessions immediately. All traffic stays strictly on your local network.

### 3. Live positioning, movement trail & underground floors

- **Follows as you play**: reads your in-game top-left minimap to show where you are and which way you're facing. Works whether your game minimap is locked north or rotates with the camera.
- **Remembers where you walked**: keeps the last **10 minutes** of your path by default (switchable to 5 / 8 / 10 / 15 minutes or clear with one click) so you don't double back in big districts.
- **Pauses cleanly**: opening menus, cutscenes, or unlocatable scenes pauses tracking automatically so the marker never jumps around (entering ordinary rooms won't trigger a false pause). Resumes as soon as you're back to exploring.
- **Sync with the in-game map**: press `M` to open the in-game map, then `Alt + S` to align the companion to the exact area you're viewing and recalibrate your position.
- **Win11 HDR & ultrawide ready**: handles Windows 11 HDR automatically without washed-out capture. On 21:9, 16:10, or 32:9 screens, open **Settings → Tracking & Calibration** to run auto-detect or drag the green ring onto your minimap and save (stored separately per aspect ratio).

### 4. Floating Minimap & mini orb (stay in the game)

- **Collapses into a Floating Minimap**: press `Alt + M` to shrink the main window into a movable, resizable floating minimap (you can switch back to the compact mini orb in Settings anytime).
- **Nearby spots & routes at a glance**: shows surrounding terrain, uncollected markers, height tags, "Collect Later" clock icons, your trail, **active route paths with stop badges**, and the bottom route progress pill. Supports fixed north or rotate-with-view with a live compass needle.
- **Never blocks gameplay**: clicks pass straight through to the game while you run or fight. Hold `Alt` to bring up your cursor so you can move or resize it, scroll to zoom, left-click a marker to track it, or right-click to mark it collected (`Shift + Right-click` for "Collect Later").

### 5. Collectible tracking, sewer previews & Quick Peek (`Alt + N` / `Alt + Q`)

- **Find nearest**: press `Alt + N` to prioritize uncollected markers in your district using your category, height, and passcode filters (skipping deferred items by default). Selecting **Collect Later** in the sidebar focuses Find Nearest, Skip, auto-advance, the minimap, proximity alerts, and Quick Peek solely on that list until you exit the view.
- **Synced everywhere**: your target line and direction show up together on the main map, Floating Minimap, Proximity HUD, and Phone Map. Once collected, it automatically advances to the next closest item (toggleable in Settings).
- **Sewer routing & entrance photo previews**: hover any sewer entrance badge on the surface map to see its real location photo (left-click to enter, right-click for full size). If you track an underground chest while on the surface, it guides you to the nearest sewer entrance first — and holding `Alt` over the HUD target card or pressing `Alt + Q` shows that entrance photo immediately.
- **Quick Peek guide photo (`Alt + Q`)**: hold `Alt + Q` while playing to pop up the location screenshot, height, 4-digit passcode, and notes for your tracked or nearby item without leaving the game — hides on release and never steals focus (switchable to press-to-toggle in **Settings → Minimap & HUD**).

### 6. Proximity alerts & "Collect Later"

- **Shows up only when you're close**: by default, the Proximity HUD sits neatly below the Floating Minimap without overlapping. When a route is active, its header shows your route strategy, remaining stops/distance, and locks onto Stop #1. Walk near uncollected items to see direction, distance, height, 4-digit passcodes, and prerequisite hints (alert distance tunable from 20% to 80%).
- **One-hand marking**: while alerts are on screen, press `Alt + 1~5` to mark that item collected, or `Alt + X` within 5 seconds to undo. Hotkeys release automatically when nothing is nearby, and you can change the modifier key or turn them off.
- **Tag tricky spots "Collect Later"**: missing a quest, waiting on a time window, or can't reach a chest yet? Click the clock icon on the detail card (PC or phone) or HUD (or `Alt + Right-click` on the main map / `Shift + Right-click` on the Floating Minimap) and pick a reason. It won't count toward completion or spam your proximity alerts, clears automatically once collected, and has a one-click sidebar filter for cleanup runs.

### 7. Reactor Crystal stats, height tags & clean settings

- **Reactor Crystal Statistics**: the sidebar card tracks estimated remaining Reactor Crystals for both the entire city and your current filter, with a full breakdown by marker type or district (see [crystal breakdown](docs/crystal-checklist.md)).
- **Height tags**: height tags use the ground on your current floor as a reference. Markers with insufficient evidence show **Unknown** and can be updated on either PC or mobile detail cards.

| Height tag | Typical spot | Quick tip |
| :--- | :--- | :--- |
| **Sky** | Floating balloon chests, suspended items | Look up or glide in from above |
| **High** | Rooftops, scaffolding, high ledges | Filter to "High / Sky" and sweep rooftops with the zipline |
| **Indoor** | Inside buildings, hidden rooms | Look for a doorway instead of searching the roof |
| **Ground** | Current street or floor level | No extra badge, keeps the map clean |
| **Low** | Under bridges, lower banks, water channels | Check underpasses, lower stairs, and watersides |
| **Unknown (?)** | Unverified or newly added spots | Update the height right on the detail card — saved with your progress |

- Stacked markers at the same spot sort from top to bottom so you can step through them easily.
- **Quick Filter Bar & Custom Presets**: use the collapsible **Quick Filter Bar** at the top-left of the map to switch heights or toggle **Password Only** in one click (synced with the Floating Minimap, Proximity HUD, and `Alt + N`), and save up to **8 custom presets** of category + height + password filters in the sidebar.
- **Fast progress tracking**: left-click for notes and passcodes, right-click to mark collected (5-second undo), `Shift + Drag` to box-select and mark a whole area. The 4 respawning resource types stay hidden by default.
- **Multi-language, UI scale & interactive guides**: grouped into 5 auto-saving tabs with live **Simplified Chinese / Traditional Chinese / English** switching (including overlays, tray, and bilingual search), **50%–150% UI Scale**, dark/light themes, 6 accent colors, click-to-record hotkeys, and re-runnable interactive feature guides.
- **Automatic map & app updates**: new community markers refresh silently in the background without restarting. App updates download in the background and greet you with a crisp What's New modal after upgrading while keeping your map files and progress untouched.
- **Local saves & recovery**: import/export progress, notes, custom heights, and Collect Later entries with **Gucia Library**. The app keeps the last **5 history snapshots** before imports, resets, or batch changes and maintains a separate `progress.backup.json` for automatic startup recovery.

---

## Quick Start

1. **Download & extract**: grab the latest version from the [Releases page](https://github.com/XinLinYu/silver-palace-map-companion/releases/latest):
   - **Full edition (`SilverPalaceMapCompanion-v1.4.0-win-x64-full.zip`, recommended)**: includes the offline map and all 1,568 markers. **Extract the whole ZIP to a folder** first, then run `白银之城全收集地图助手.exe` (don't launch from inside the ZIP or pull out only the `.exe`).
   - **Lite edition (`SilverPalaceMapCompanion-v1.4.0-win-x64-lite.zip`)**: app executable only. On first launch, click **Download Data** (~7 MB) and you're ready in seconds.
2. **Set game display mode**: set Silver Palace to **Borderless Windowed** or **Windowed** so the map and floating minimap can stay on top of the game.
3. **Wait a few seconds on first launch**: the first run takes about **5–10 seconds** to build the local positioning index. Once it shows ready, switch back to the game — future launches are instant.
4. **Start clearing**: press `Alt + M` anytime to toggle between the main map and Floating Minimap, open **Plan Route** to generate an optimized sweep path, open **Phone Map** to pair your phone for two-way second-screen control, press `Alt + N` for the nearest collectible, or hold `Alt + Q` to Quick Peek location photos.

---

## Hotkeys

> Rebind any global hotkey under **Settings → Hotkeys & Theme** by clicking and pressing your preferred keys.

| Control | Action |
| :--- | :--- |
| `Alt + M` | Show the main map centered on you / collapse to Floating Minimap (or mini orb) and return focus to the game |
| `Alt + S` | After opening the in-game map with `M`, align the view and recalibrate your position |
| `Alt + N` | Find the nearest uncollected item (current district first) and start tracking |
| `Alt + Q` | Hold to Quick Peek the location photo and passcode for your tracked or nearby item; hides on release (switchable to toggle in Settings) |
| `Alt + G` / `Alt + F10` | Manually start/stop Minigame Assist (Phase 1: Coffee Workshop; read-only Visual Hint by default, opt-in Auto Execute) / Emergency Stop |
| `Alt + 1~5` / `Alt + X` | Mark the matching Proximity HUD item collected / undo within 5 seconds |
| **Hover / click sewer badge** | Hover to preview the entrance photo · Left-click to enter the sewer layer · Right-click to open full size |
| **Left-click marker** | View notes, 4-digit passcode (one-click copy), crystal rewards, track target, and location photo |
| **Right-click marker** | Mark / unmark as collected (5-second undo) |
| **`Alt` + Right-click marker** | Mark / unmark as "Collect Later" on the main map (use `Shift` + Right-click on the Floating Minimap) |
| **`Shift` + Left-drag** | Box-select an area and mark all items collected at once |
| **Mouse wheel** | Zoom the map (also zooms the Floating Minimap while holding `Alt`) |
| **Drag / double-click top bar** | Move window / toggle maximize (drag edges to resize) |
| `Esc` | Close image preview, dialogs, detail card, or box-select bar in order |

---

## FAQ

<details>
<summary><strong>Is this safe for my game account?</strong></summary>

This tool strictly follows **0 injection, 0 memory access, 0 decompilation, and 0 target-process handles**, with all source code open for inspection:
- **Map tracking, Floating Minimap, Proximity HUD, and Minigame "Visual Hint" mode (default)**: 100% read-only screen recognition and overlay hints — zero simulated input, no admin rights required.
- **Minigame "Auto Execute" mode (off by default, requires explicit risk confirmation)**: uses standard Win32 `SendInput` only, which may still violate online game Terms of Service or trigger anti-cheat heuristics — use strictly at your own discretion. If the game runs elevated, Windows UIPI blocks input automatically (this companion never attempts to bypass OS privilege boundaries).
</details>

<details>
<summary><strong>Why isn't the map showing on top of the game?</strong></summary>

Check two things:
1. Silver Palace is set to **Borderless Windowed** or **Windowed** (exclusive fullscreen hides all overlays).
2. **Always on top of the game** is turned on in **Settings → Hotkeys & Theme**.
</details>

<details>
<summary><strong>Why can't my phone open the Phone Map after scanning the QR code?</strong></summary>

Check these 4 items:
1. Both devices are connected to the **same Wi-Fi / LAN** (and no VPN/cellular proxy is intercepting local traffic on the phone).
2. In the **Phone Map** adapter dropdown, select your active LAN/Wi-Fi adapter rather than a virtual VM/VPN/Docker adapter.
3. Windows Firewall allows the companion on your **Private** network profile.
4. Your router does not have **AP Isolation / Client Isolation** enabled (common on guest or public Wi-Fi).
</details>

<details>
<summary><strong>Why doesn't tracking start right away, or pause sometimes?</strong></summary>

- **First-run indexing**: the very first launch takes 5–10 seconds to prepare local tracking data; once ready, tracking starts automatically.
- **Auto-pause on non-gameplay screens**: menus, the big map, cutscenes, or the map window covering the top-left minimap pause tracking to avoid jumps. It resumes immediately once you're back in gameplay.
- **Quick manual sync**: press `M` in game to open the big map, then press `Alt + S` to recalibrate on the spot.
- **Ultrawide or Windows 11 HDR**: open **Settings → Tracking & Calibration**, make sure capture is set to **Auto** or **Force WGC**, then open the calibration window to run auto-detect or align the green circle with your minimap and save.
</details>

<details>
<summary><strong>How do updates work? Will I lose my progress?</strong></summary>

Updates are automatic. Map markers refresh silently in the background without restarting. When a new app version is downloaded, you can click the top update icon to restart right away, or simply let it apply automatically the next time you open the app. Only the executable is replaced — your offline map and progress stay intact.
</details>

<details>
<summary><strong>How do I move my progress to another PC?</strong></summary>

All progress is stored locally on your PC. When Phone Map sharing is active, your paired phone browser syncs collection status, Collect Later tags, height edits, personal notes, and routes bidirectionally over your local LAN (no external cloud server is used). To move to another PC, go to **Settings → Data & Updates → Export** to save a file, then **Import** it on your new PC (keeps notes, custom height tags, and "Collect Later" items). It also works with the web **Gucia Library**.
</details>

---

## Building from Source (players can skip this)

<details>
<summary><strong>Expand for local dev and packaging steps</strong></summary>

Built with **Tauri 2 + TypeScript + Leaflet + Rust** for Windows 10 / 11 (64-bit).

### Requirements
- [Node.js](https://nodejs.org/) 18+
- [Rust](https://www.rust-lang.org/) (stable) and Visual Studio C++ Build Tools
- WebView2 runtime (built into Windows 10 / 11)

### Install & run
```powershell
# Install frontend dependencies
npm install

# Type-check and build the frontend (PC + mobile companion)
npm run build

# Start the dev preview
npx @tauri-apps/cli dev
```

### Release build
```powershell
# Build frontend and the Rust release executable
npm run build
cargo build --release --manifest-path src-tauri/Cargo.toml

# Package the portable archive and update manifest into release-dist/ (requires local map cache)
.\scripts\package-release.ps1
```

### Tests
```powershell
# Rust unit and integration tests
cargo test --manifest-path src-tauri/Cargo.toml

# Frontend data, localization, and icon integrity checks (requires local map cache)
node scripts/test-frontend-integrity.mjs
node scripts/test-all-markers-and-features.mjs
```

</details>

---

## Credits & License

- **Map data & rights**: collectible coordinates, indoor maps, base map, and guide screenshots loaded by this companion come from the community project **[Gucia Library · Silver Palace Collectibles Map (Hyperlayer)](https://github.com/Mercynuonuo/gucia-library-map)**. Huge thanks to the original author and every player who maintains the markers! Please note: the upstream **MulanPSL-1.0** license applies strictly to its listed original source code; map data files (`data.js`, `indoor-data.js`, etc.) are excluded from that code license, and game maps, screenshots, and artwork remain the property of their respective rights holders. This companion is permanently free — **never for paid resale or commercial redistribution**.
- **Program license**: the [MIT License](LICENSE) in this repository applies **solely to the original source code of this desktop companion** (excluding upstream map data, third-party dependencies, and game-related assets or screenshots).
- **Disclaimer**: this is an unofficial, fan-made third-party tool with no affiliation to the Silver Palace developers. Bug reports and feature suggestions are welcome via [GitHub Issues](https://github.com/XinLinYu/silver-palace-map-companion/issues) or [Discussions](https://github.com/XinLinYu/silver-palace-map-companion/discussions).
