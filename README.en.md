<p align="center">
  <img src="src-tauri/icons/icon.png" alt="Silver Palace · Trail Atlas icon" width="108" />
</p>

<h1 align="center">Silver Palace · Trail Atlas</h1>

<p align="center">
  An external interactive map, all-collectibles &amp; minigame companion for <strong>Silver Palace (白银之城 / 白銀之城)</strong> on Windows<br />
  <strong>0 injection · 0 memory access · 0 decompilation</strong> — live tracking, smart route planning, two-way phone companion sync, and built-in Coffee Workshop &amp; RedVine Copilot minigame assists
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Version-v1.5.2-3b82f6?style=flat-square" alt="Version v1.5.2" />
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
  <a href="#whats-new-in-v152">What's New in v1.5.2</a> ·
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

## What's New in v1.5.2

> [!IMPORTANT]
> **The all-new Minigame Assist suite arrives in v1.5.2!** Introducing **Coffee Workshop** and **RedVine Copilot (Scarlet Gambit)** directly in the sidebar, with both **Visual Hint** and **Auto Execute** modes, live dual HUD overlays, and multi-layer safety stops — alongside deep real-play RedVine automation hardening, automatic WGC capture on remote displays, and routing/phone performance upgrades.

### [Headline Feature] Minigame Assist · Coffee Workshop (Visual Hint & Auto Execute)

- **Dual-mode control with safety guards**: switch between read-only **Visual Hint** (overlay highlights only, zero simulated input) and opt-in **Auto Execute** (requires explicit risk confirmation; uses standard Win32 `SendInput`, with UIPI privilege detection, one-click admin relaunch, and instant focus-loss / mouse-takeover / `Alt + F10` emergency stops).
- **End-to-end order queue & meter solvers**: anchors top and queued customer portrait rings for clean handoffs, solves ingredient selection, heating, and frothing gauges in real time, pipelines the next order immediately on cup completion, and prevents heat-flicker and final-cup double-counts.
- **Per-stage toggles & tuning**: enable or disable **Auto Select / Auto Heat / Auto Froth** independently, tune **QTE lead compensation (0–80 ms)**, match your in-game action key (`Space / Enter / F / E / J / K`), and run single-frame diagnostics anytime.

### [Headline Feature] Minigame Assist · RedVine Copilot (Scoring, Shop & Full AutoPilot)

- **Local offline OCR & SQLite learning library**: downloads and SHA-256 verifies ~91 MB of local recognition components on first use (PaddleOCR + ONNX Runtime) with automatic direct / mirror / system-proxy fallback. Stores learned visual templates and run history locally in `redvine/redvine.sqlite3`, requiring cross-round confirmation before activation and quarantining conflicting entries automatically.
- **Full table scoring, wax seals & table-service shop guidance**: choose from all 6 decks and press `Alt + G` at the table to highlight **Play (green), Discard (orange), Wax Seals (blue), Shop actions (gold)**, and numbered informant ordering — backed by a **Top Status Bar + Live Right HUD** showing exact score formulas, remaining target points, alternatives, and shop cost/post-balance calculations.
- **Closed-loop Auto Execute & multi-round live-play hardening**:
  - Automates card selection, play, discard, hand-level checks, hover inspection of newly drawn enhanced/sealed cards, direct & target-selection wax seals (use/sell), drag-and-drop informant & hand reordering, shop buy/sell/refresh & blocking-popup recovery, and round cutscenes, stopping cleanly on defeat, victory, or endless-mode prompts.
  - **Hardened against real gameplay edge cases**: recovers low-confidence score OCR stalls via dual numeric crop cross-checking and stale-cache invalidation; pauses safely with explicit `ScorePending` status instead of false `SceneExited` timeouts while table round/target remain visible; unifies 6-slot informant coordinates and reads popup title/effect text when no sell button is shown; prevents `Alt + G` startup modifier conflicts with distinct manual-stop, modifier-wait, and score-reread HUD notices across 720p–4K, 21:9, and 32:9 screens.

### Route Planning, Phone Companion, Capture & Performance Upgrades

- **8× faster route planning & cleaner tracking**: accelerated 2-opt/value routing and pre-baked Canvas stop pills; fixed dual-monitor teleport reorder prompts, hidden-category skip ghosting, and multi-sewer entrance alignment.
- **Always-alive Phone Map sync**: keeps SSE live-position streaming responsive even when the PC window is collapsed or minimized, pushes live theme/accent/locale deltas cleanly, preserves mobile viewport/sheets across reconnects, and upgrades multi-token search.
- **Remote display auto-WGC & 3-locale parity**: automatically switches to WGC capture on virtual/remote displays (e.g., GameViewer / Parsec) so overlays remain visible; full 966-key parity across Simplified Chinese, Traditional Chinese, and English with zero high-frequency DOM thrashing on minigame panels and HUDs.

<details>
<summary><strong>Previous Release Notes (v1.4.0 / v1.3.3)</strong></summary>

#### v1.4.0
- **Smart Route Planning across every view**: Short sweep, Highest value, and Crystals per metre modes synced live across Main Map, Floating Minimap, Proximity HUD, and Phone Map; collecting any stop preserves the route cleanly.
- **Interactive Phone Map**: LAN QR pairing with full PC-parity marker actions (track, Collect Later, screenshots, passcode copy, height calibration, personal notes) and mobile route planning synced bidirectionally in real time.
- **Reactor Crystal stats & UI upgrades**: added sidebar crystal breakdown by type/district, concise What's New upgrade modal, deep interactive guides, and 50%–150% UI scale.

#### v1.3.3
- **Map data & new collectibles**: supported Gucia Library v1.0.3 columnar-table format and added icons/categories/height tags for Special Collectibles, Archival Codex, and Street Tales.
- **Fallback & silent updates**: staged/verified map updates with automatic backup fallback, silent background downloads, and live hot-apply updates.

</details>

---

## Highlights

- **Screen-only recognition, open & transparent**: strictly **0 injection, 0 memory access, 0 decompilation**. Map tracking, Floating Minimap, Proximity HUD, and Minigame "Visual Hint" mode are 100% read-only with no admin rights required; supports Win11 HDR, 21:9 / 32:9 ultrawide, and remote-display streaming.
- **[Headline] Minigame Assist (Coffee Workshop & RedVine Copilot)**: switch between **Coffee Workshop** and **RedVine Copilot** right in the sidebar, with both **Visual Hint** and opt-in **Auto Execute** modes, live dual HUDs, offline OCR + local learning library, and instant safety stops.
- **[Headline] Smart Route Planning & Multi-Surface Sync**: plan **Short sweep / Highest value / Crystals per metre** routes across any districts and floors; paths and Stop #1 tracking stay live across the Main Map, Floating Minimap, Proximity HUD, and Phone, and collecting any stop mid-route preserves the route cleanly.
- **[Headline] Interactive Phone Map with Full PC Parity**: scan a LAN QR code to get a full interactive second-screen map on mobile — track, mark collected, tag "Collect Later", edit height/notes, copy passcodes, and plan routes with real-time two-way PC sync.
- **Live position, movement trail & sewer previews**: follows your character and facing direction automatically, switches underground sewer floors as you enter them (4 areas, 7 floors), draws your movement trail, and lets you hover surface sewer badges to preview real entrance photos.
- **Floating Minimap & Quick Peek (`Alt + M` / `Alt + Q`)**: press `Alt + M` to collapse into a click-through Floating Minimap (or mini orb) showing nearby spots, active routes, height tags, your trail, and a live compass; hold `Alt + Q` anytime in-game to Quick Peek the target's location photo and passcode without leaving the game.
- **Track Collectible, Crystal Stats & Proximity Alerts**: press `Alt + N` to lock onto the nearest uncollected item; track remaining **Reactor Crystals** by type or district; walking near uncollected spots pops up a HUD alert with direction, height, and 4-digit passcodes (`Alt + 1~5` quick-mark, `Alt + X` undo, plus "Collect Later").
- **Quick filters, presets, UI scale & languages**: filter **1,568 collectibles** by height or passcode, save up to 8 custom presets, scale the UI from 50% to 150%, switch live between Simplified Chinese, Traditional Chinese, and English, with automatic updates and **Gucia Library** save compatibility.

---

## Screenshots

<p align="center">
  <img src="docs/assets/screenshots/minigame-redvine.jpg" alt="New in v1.5.2: Minigame Assist — RedVine Copilot panel and local learning library" width="960" />
  <br />
  <strong>[New in v1.5.2] Minigame Assist: RedVine Copilot Control Panel</strong>
  <br />
  <sub>Switch between Visual Hint and Auto Execute, pick from 6 decks, manage offline OCR components, and inspect or unblock entries in the local SQLite learning library</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/minigame-coffee.jpg" alt="New in v1.5.2: Minigame Assist — Coffee Workshop panel" width="960" />
  <br />
  <strong>[New in v1.5.2] Minigame Assist: Coffee Workshop Control Panel</strong>
  <br />
  <sub>Toggle Auto Select / Auto Heat / Auto Froth stages independently, tune QTE lead time (0–80 ms), sync your in-game action key, and check input privileges or single-frame diagnostics</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/minigame-hud.jpg" alt="New in v1.5.2: RedVine Copilot live right HUD for table play and shop recommendations" width="960" />
  <br />
  <strong>[New in v1.5.2] RedVine Live HUD: Table Scoring &amp; Shop Decisions</strong>
  <br />
  <sub>Shows real-time Auto Execute status, recommended play, hand-type score formula, remaining target, and comparison at the table (left), plus recommended purchases, cost, and remaining clues in Table Service (right)</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/route-planning.jpg" alt="Smart Route Planning with multi-surface sync" width="960" />
  <br />
  <strong>Smart Route Planning &amp; Multi-Surface Sync</strong>
  <br />
  <sub>Choose Short sweep, Highest value, or Crystals per metre to draw numbered paths across districts and floors — collecting any stop along the way preserves the route and seamlessly tracks Stop #1</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/phone-map.jpg" alt="Interactive Phone Map with PC-parity controls, mobile route planning, and two-way sync" width="960" />
  <br />
  <strong>Interactive Phone Map: PC-Parity Controls, Mobile Routing &amp; Two-Way Sync</strong>
  <br />
  <sub>Scan the LAN QR code for a full interactive mobile companion: PC-identical marker detail card with passcode copy, tracking, Collect Later, height edit &amp; notes (left), mobile route planner (center), and live synced active route bar (right)</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/player-trail.jpg" alt="Live positioning and movement trail" width="960" />
  <br />
  <strong>Live position &amp; movement trail</strong>
  <br />
  <sub>Locks onto your position and facing direction while drawing where you've walked — see at a glance what you've cleared and what's ahead</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/overview.jpg" alt="Full collectibles map overview" width="960" />
  <br />
  <strong>Full-city collectibles overview</strong>
  <br />
  <sub>All 12 districts and 1,568 collectibles, featuring sidebar Reactor Crystal stats, Route Planning, Phone Map, Minigame Assist entry, custom filter presets, and the top-left Quick Filter Bar</sub>
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/crystal-stats.jpg" alt="Reactor Crystal Statistics breakdown by district and type" />
      <br />
      <strong>Reactor Crystal Statistics &amp; Breakdown</strong>
      <br />
      <sub>Click the sidebar crystal card to inspect estimated remaining Reactor Crystals by district or marker type for both the full map and active filters</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/track-collectible.jpg" alt="Track Collectible and Find Nearest (Alt + N)" />
      <br />
      <strong>Track Collectible &amp; Find Nearest (Alt + N)</strong>
      <br />
      <sub>Press Alt + N anytime to lock onto the nearest uncollected item in your current district with a live guide line and top status bar — skip or cancel anytime, or let it advance automatically when collected</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/floating-minimap.jpg" alt="Floating Minimap in rotate-with-view and fixed-north modes with synced route path" />
      <br />
      <strong>Floating Minimap, compass &amp; synced routes</strong>
      <br />
      <sub>Press Alt + M to collapse into a Floating Minimap supporting rotate-with-view (left) or fixed north (right), complete with synced numbered route paths and bottom route status pill</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/proximity-hud.jpg" alt="Proximity HUD in gameplay passthrough and Alt interactive modes with synced route header" />
      <br />
      <strong>Proximity HUD &amp; Route Stop #1 Tracking</strong>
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
      <strong>Quick Filter Bar &amp; Custom Presets</strong>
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
      <strong>Multi-Language UI, UI Scale &amp; Hotkeys</strong>
      <br />
      <sub>Switch live between Simplified Chinese, Traditional Chinese, and English under Hotkeys &amp; Look, adjust 50%–150% UI Scale and accent colors, and rebind all global hotkeys including Minigame Assist &amp; Emergency Stop</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/collect-later.jpg" alt="Collect Later filter list, clock map badges, and reason tags" />
      <br />
      <strong>"Collect Later" tags &amp; sidebar filter</strong>
      <br />
      <sub>Tag blocked or timed items as "Collect Later" with a reason (missing prerequisite, wait time, can't find, too tough) — marked with clock icons on the map and filterable in one click from the sidebar</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/settings-overlay.jpg" alt="Grouped settings panel for Floating Minimap and HUD distance slider" />
      <br />
      <strong>Grouped Settings: minimap &amp; alert distance</strong>
      <br />
      <sub>Organized into 5 auto-saving tabs: switch between Floating Minimap and mini orb, adjust opacity and orientation, and tune Proximity HUD distance with a 20%–80% slider</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/underground-sewer.jpg" alt="Underground sewer layers and district progress" />
      <br />
      <strong>7 sewer floors &amp; district progress</strong>
      <br />
      <sub>Auto-switches floors when you enter the sewers (manual B1–B4 also available), with per-district progress and one-click jump or mark-all</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/elevation-filter.jpg" alt="Height filter and movement trail settings" />
      <br />
      <strong>Height filters &amp; trail controls</strong>
      <br />
      <sub>Filter to "High / Sky" or "Indoor" items in Display &amp; Trail settings, and adjust trail length or window opacity anytime</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/detail-safe.jpg" alt="Marker details, passcodes, crystal rewards, location photo, and quick actions" />
      <br />
      <strong>Marker details, 4-digit passcodes &amp; crystal rewards</strong>
      <br />
      <sub>Left-click any marker for tips, an in-game location photo (click to zoom), 4-digit safe passcode (one-click copy), Reactor Crystal rewards, Track / Collect Later actions, custom notes, and height edits</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/search-passcode.jpg" alt="City-wide search and passcode lookup" />
      <br />
      <strong>Instant search &amp; passcode lookup</strong>
      <br />
      <sub>Search by chest name, district, ID, mixed Chinese/English keywords, or type a 4-digit passcode directly, then hit Enter to jump straight there</sub>
    </td>
  </tr>
</table>

---

## Features

### 1. [Headline] Minigame Assist (Coffee Workshop & RedVine Copilot)

Open **Minigames** in the sidebar to access both **Coffee Workshop** and **RedVine Copilot**. Both support **Visual Hint** (100% read-only screen overlay, zero input) and opt-in **Auto Execute** (requires explicit risk confirmation, uses standard Win32 `SendInput`, with UIPI privilege detection, one-click admin relaunch, and instant focus-loss / mouse-takeover / `Alt + F10` emergency stops):

- **Coffee Workshop**:
  - Tracks primary and queued customer order portraits, ingredient slots, and heating/frothing progress meters, pipelining the next order automatically on handoff.
  - Toggle **Auto Select / Auto Heat / Auto Froth** independently (disabled stages fall back to Visual Hint), adjust **0–80 ms QTE lead**, sync your action key (`Space / Enter / F / E / J / K`), and run single-frame diagnostics.
- **RedVine Copilot (Scarlet Gambit)**:
  - **One-time offline OCR setup**: pick your deck in **Minigames → RedVine**; the first run downloads and SHA-256 verifies ~91 MB of local OCR/runtime files with direct, mirror, and system-proxy fallback, running 100% offline afterward.
  - **Live overlays & Dual HUD**: press `Alt + G` at the table for green play boxes, orange discard boxes, blue wax-seal prompts, gold shop prompts, and numbered informant ordering, paired with a Top Status Bar and draggable Right HUD showing score formulas, remaining target points, alternatives, and shop cost/post-balance. Press `Alt + G` again to stop.
  - **Closed-loop AutoPilot & local learning library**: handles card selection, play/discard, hover inspection of enhanced cards, direct & target-selection wax seals, drag reordering, shop buy/sell/refresh, and round cutscenes, stopping cleanly when a run ends. Starting from Round 1 gives the most accurate deck/level tracking (mid-run starts, random effects, and unverified hand levels affect estimates; discard and shop advice use sampling). Expand **Local Learning Library** after stopping to inspect confirmed patterns stored locally in `%APPDATA%\com.silverpalace.mapcompanion\redvine\redvine.sqlite3` (conflicting samples are auto-quarantined and can be unblocked or reset).
  - **OCR & reference credits**: offline components come from [PaddleOCR](https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_rec_onnx) and [Microsoft ONNX Runtime](https://github.com/microsoft/onnxruntime/releases/tag/v1.24.4) (verified via SHA-256); hand types, decks, and affixes reference the [Scarlet Gambit Database](https://silverpalace.life/zh-hans/database/scarlet-gambit/) and [Silver Palace Wiki](https://sp.csxylic.com/city-affairs/scarlet-gambit/) (in-game scoring is authoritative).

### 2. Smart Route Planning & Multi-Surface Sync

- **Three planning strategies**:
  - **Short sweep**: builds a low-backtracking sweep through every eligible uncollected marker in scope.
  - **Highest value**: picks the top N highest Reactor Crystal rewards (defaults to 20; enter `0` to select all crystal-yielding markers).
  - **Crystals per metre**: optimizes for maximum crystal yield per estimated travel distance (also defaults to 20, `0` for all).
- **Custom scope & preview before launch**: target your **current district**, **selected districts**, or the **whole city**, across **surface**, **underground**, or **both**. Preview the stop count, total crystal value, estimated distance, and ordered stops before starting. Underground stops group by scene and floor (straight-line distance is used, so walls or stairs may require local detours).
- **Route stays intact when collecting any stop**: whether you collect the first stop, the final stop, or a convenient stop in the middle of your path, the route is preserved rather than cleared — the collected stop drops out and active tracking immediately updates to the new **Stop #1**.
- **Consistent across all 4 surfaces**: route polylines, numbered badges, remaining stops, and distance stay in sync across the **Main Map, Floating Minimap, Proximity HUD, and Phone Map**. Reorder from your current location after teleporting, skip individual stops, or pause and resume across app restarts (stored locally in `route.json`).

### 3. Interactive Phone Map (PC-Parity Controls & Two-Way Sync)

- **Zero-install QR pairing**: select your LAN adapter in **Phone Map**, click **Start Sharing**, and scan the QR code from your phone or tablet browser. Supports dark/light themes and portrait/landscape layouts.
- **Full PC-parity marker interactions**: tap any marker on mobile to view its location screenshot (zoomable), notes, Reactor Crystal rewards, and 4-digit passcode (one-tap copy), and perform every PC action — **Track target, tag/untag "Collect Later" with reason tags, adjust height calibration, edit & save personal notes, and mark collected**.
- **Mobile route planning**: open **Plan Route** directly from the mobile bottom bar to configure strategies, preview stops, start, skip, or end routes without leaving your game. Every marker edit, tracked target, and route change syncs **two-way in real time** with the PC app even when minimized.
- **Private LAN-only design**: sharing is disabled by default, each QR code pairs once, and stopping sharing or closing the app invalidates old sessions immediately. All traffic stays strictly on your local network.

### 4. Live positioning, movement trail & underground floors

- **Follows as you play**: reads your in-game top-left minimap to show where you are and which way you're facing. Works whether your game minimap is locked north or rotates with the camera.
- **Remembers where you walked**: keeps the last **10 minutes** of your path by default (switchable to 5 / 8 / 10 / 15 minutes or clear with one click) so you don't double back in big districts.
- **Pauses cleanly**: opening menus, cutscenes, or unlocatable scenes pauses tracking automatically so the marker never jumps around (entering ordinary rooms won't trigger a false pause). Resumes as soon as you're back to exploring.
- **Sync with the in-game map**: press `M` to open the in-game map, then `Alt + S` to align the companion to the exact area you're viewing and recalibrate your position.
- **Win11 HDR, ultrawide & remote-display ready**: automatically uses WGC capture for Windows 11 HDR and virtual/remote displays (e.g. GameViewer / Parsec) without washed-out capture or hidden overlays. On 21:9, 16:10, or 32:9 screens, open **Settings → Tracking & Calibration** to run auto-detect or drag the green ring onto your minimap and save (stored separately per aspect ratio).

### 5. Floating Minimap & mini orb (stay in the game)

- **Collapses into a Floating Minimap**: press `Alt + M` to shrink the main window into a movable, resizable floating minimap (you can switch back to the compact mini orb in Settings anytime).
- **Nearby spots & routes at a glance**: shows surrounding terrain, uncollected markers, height tags, "Collect Later" clock icons, your trail, **active route paths with stop badges**, and the bottom route progress pill. Supports fixed north or rotate-with-view with a live compass needle.
- **Never blocks gameplay**: clicks pass straight through to the game while you run or fight. Hold `Alt` to bring up your cursor so you can move or resize it, scroll to zoom, left-click a marker to track it, or right-click to mark it collected (`Shift + Right-click` for "Collect Later").

### 6. Collectible tracking, sewer previews & Quick Peek (`Alt + N` / `Alt + Q`)

- **Find nearest**: press `Alt + N` to prioritize uncollected markers in your district using your category, height, and passcode filters (skipping deferred items by default). Selecting **Collect Later** in the sidebar focuses Find Nearest, Skip, auto-advance, the minimap, proximity alerts, and Quick Peek solely on that list until you exit the view.
- **Synced everywhere**: your target line and direction show up together on the main map, Floating Minimap, Proximity HUD, and Phone Map. Once collected, it automatically advances to the next closest item (toggleable in Settings).
- **Sewer routing & entrance photo previews**: hover any sewer entrance badge on the surface map to see its real location photo (left-click to enter, right-click for full size). If you track an underground chest while on the surface, it guides you to the nearest sewer entrance first — and holding `Alt` over the HUD target card or pressing `Alt + Q` shows that entrance photo immediately.
- **Quick Peek guide photo (`Alt + Q`)**: hold `Alt + Q` while playing to pop up the location screenshot, height, 4-digit passcode, and notes for your tracked or nearby item without leaving the game — hides on release and never steals focus (switchable to press-to-toggle in **Settings → Minimap & HUD**).

### 7. Proximity alerts & "Collect Later"

- **Shows up only when you're close**: by default, the Proximity HUD sits neatly below the Floating Minimap without overlapping. When a route is active, its header shows your route strategy, remaining stops/distance, and locks onto Stop #1. Walk near uncollected items to see direction, distance, height, 4-digit passcodes, and prerequisite hints (alert distance tunable from 20% to 80%).
- **One-hand marking**: while alerts are on screen, press `Alt + 1~5` to mark that item collected, or `Alt + X` within 5 seconds to undo. Hotkeys release automatically when nothing is nearby, and you can change the modifier key or turn them off.
- **Tag tricky spots "Collect Later"**: missing a quest, waiting on a time window, or can't reach a chest yet? Click the clock icon on the detail card (PC or phone) or HUD (or `Alt + Right-click` on the main map / `Shift + Right-click` on the Floating Minimap) and pick a reason. It won't count toward completion or spam your proximity alerts, clears automatically once collected, and has a one-click sidebar filter for cleanup runs.

### 8. Reactor Crystal stats, height tags & clean settings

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
   - **Full edition (`SilverPalaceMapCompanion-v1.5.2-win-x64-full.zip`, recommended)**: includes the offline map and all 1,568 markers. **Extract the whole ZIP to a folder** first, then run `白银之城全收集地图助手.exe` (don't launch from inside the ZIP or pull out only the `.exe`).
   - **Lite edition (`SilverPalaceMapCompanion-v1.5.2-win-x64-lite.zip`)**: app executable only. On first launch, click **Download Data** (~7 MB) and you're ready in seconds.
2. **Set game display mode**: set Silver Palace to **Borderless Windowed** or **Windowed** so the map, floating minimap, and minigame overlays can stay on top of the game.
3. **Wait a few seconds on first launch**: the first run takes about **5–10 seconds** to build the local positioning index. Once it shows ready, switch back to the game — future launches are instant.
4. **Start clearing & playing**: press `Alt + M` anytime to toggle between the main map and Floating Minimap, open **Plan Route** or **Phone Map** for collection sweeps, or open **Minigames** for Coffee Workshop & RedVine Copilot (`Alt + G` start/stop, `Alt + F10` emergency stop).

---

## Hotkeys

> Rebind any global hotkey under **Settings → Hotkeys & Look** by clicking and pressing your preferred keys.

| Control | Action |
| :--- | :--- |
| `Alt + M` | Show the main map centered on you / collapse to Floating Minimap (or mini orb) and return focus to the game |
| `Alt + S` | After opening the in-game map with `M`, align the view and recalibrate your position |
| `Alt + G` / `Alt + F10` | Start/stop selected Minigame Assist (Coffee Workshop or RedVine Copilot) / Emergency Stop |
| `Alt + N` | Find the nearest uncollected item (current district first) and start tracking |
| `Alt + Q` | Hold to Quick Peek the location photo and passcode for your tracked or nearby item; hides on release (switchable to toggle in Settings) |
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
- **Minigame "Auto Execute" mode (requires explicit risk confirmation)**: uses standard Win32 `SendInput` only, with focus-loss, mouse-takeover, and `Alt + F10` emergency stops. Simulated input may still violate online game Terms of Service or trigger anti-cheat heuristics — use strictly at your own discretion. If the game runs elevated, Windows UIPI blocks input automatically (this companion never attempts to bypass OS privilege boundaries).
</details>

<details>
<summary><strong>Why isn't the map or minigame overlay showing on top of the game?</strong></summary>

Check two things:
1. Silver Palace is set to **Borderless Windowed** or **Windowed** (exclusive fullscreen hides all overlays).
2. **Always on top** is turned on in **Settings → Hotkeys & Look**.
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
- **Ultrawide, remote displays, or Windows 11 HDR**: open **Settings → Tracking & Calibration**, make sure capture is set to **Auto** or **Force WGC**, then open the calibration window to run auto-detect or align the green circle with your minimap and save.
</details>

<details>
<summary><strong>How do updates work? Will I lose my progress or learning library?</strong></summary>

Updates are automatic. Map markers refresh silently in the background without restarting. When a new app version is downloaded, you can click the top update icon to restart right away, or simply let it apply automatically the next time you open the app. Only the executable is replaced — your offline map, collection progress, routes, and RedVine OCR files / learning library stay intact.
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
