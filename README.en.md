<p align="center">
  <img src="src-tauri/icons/icon.png" alt="Silver Palace · Trail Atlas icon" width="108" />
</p>

<h1 align="center">Silver Palace · Trail Atlas</h1>

<p align="center">
  A purely external, all-collectibles map companion built for <strong>Silver Palace</strong> players on Windows<br />
  <strong>0 injection · 0 memory access · 0 decompilation</strong> — live player positioning and automatic trail tracking while you explore
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Version-v1.2.0-3b82f6?style=flat-square" alt="Version v1.2.0" />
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
  <a href="#highlights">Highlights</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#features">Features</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#hotkeys">Hotkeys</a> ·
  <a href="#faq">FAQ</a> ·
  <a href="#credits--license">Credits & License</a>
</p>

---

## Highlights

- **Purely external vision-based positioning, zero intrusion**: strictly **0 injection, 0 memory access, 0 decompilation** — no DLL injection, no reading game memory, no modifying game files, no process handles, no low-level keyboard hooks, and **no admin rights required**. Supports both Win32 GDI and automatic **Windows 11 HDR / WGC** tone-mapped screen capture. Free and open source.
- **Live position & facing tracking**: automatically locks onto your position and facing direction as you run around the city; works with both "fixed north" and "rotate with camera" minimap modes. Walking into the sewers auto-switches to the matching underground layer (4 underground areas, 7 layers total). Built-in automatic detection and visual calibration for **21:9 ultrawide, 16:10, and 32:9** displays.
- **Proximity Auto-Sense HUD, clear collectibles without Alt-Tabbing**: as you approach uncollected chests, safes, or puzzles, a sleek click-through overlay smoothly appears showing **relative directional arrows, height badges, 4-digit safe passcodes, and prerequisite hints**, with on-demand `Alt + 1~5` quick-mark and `Alt + X` 5-second undo.
- **Automatic movement trail**: a gradient ribbon records where you've been (adjustable 5 / 8 / 10 / 15 minutes), so sweeping alleys and districts never leaves you wondering which streets you've already covered. Teleporting or changing layers breaks the trail cleanly — no fake straight lines.
- **Chest heights at a glance + dual silent auto-updates**: all **1,629 collectibles** are tagged by relative height (sky / high / indoor / ground / low). Press `Alt + M` to float the map over the game or collapse it into a click-through mini orb. Includes **dark / light themes, 6 accent colors**, and built-in **silent auto-updates for both the app and upstream map data**.

---

## Screenshots

<p align="center">
  <img src="docs/assets/screenshots/player-trail.jpg" alt="Live positioning and movement trail" width="960" />
  <br />
  <strong>Live positioning & movement trail</strong>
  <br />
  <sub>Your position, facing direction, and a smooth gradient trail of where you've walked — see at a glance what's swept and what's left</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/overview.jpg" alt="Full collectibles map overview" width="960" />
  <br />
  <strong>Full-city collectibles overview</strong>
  <br />
  <sub>All 12 districts and 1,629 collectibles (respawning gathering nodes hidden by default), with a category checklist on the left to track total completion</sub>
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/underground-sewer.jpg" alt="Underground sewer layers and district progress" />
      <br />
      <strong>7 sewer layers & district progress</strong>
      <br />
      <sub>Auto layer-switching underground (manual B1–B4 supported), per-district completion percentages, one-click jump or mark-all</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/elevation-filter.jpg" alt="Height filter and trail settings" />
      <br />
      <strong>Height filter & trail settings</strong>
      <br />
      <sub>Filter to "high / sky" or "indoor" only, adjust trail duration and window opacity</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/detail-safe.jpg" alt="Marker detail card with safe passcode" />
      <br />
      <strong>Marker details, passcodes & location photos</strong>
      <br />
      <sub>Click any marker for guide notes, an in-game location screenshot (fullscreen supported), 4-digit safe passcode with one-click copy, custom notes, and height re-tagging</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/search-passcode.jpg" alt="City-wide instant search" />
      <br />
      <strong>City-wide instant search</strong>
      <br />
      <sub>Search by chest name, district, ID, or type a 4-digit passcode directly; press Enter to fly to the marker</sub>
    </td>
  </tr>
</table>

---

## Features

### 1. Live positioning + automatic trail

- **Fully automatic following**: recognizes the in-game top-left minimap in real time and marks your position and view direction; supports both "fixed north" and "rotate with camera" minimap orientation modes.
- **Trail memory**: keeps the last **10 minutes** of movement by default (switchable to 5 / 8 / 10 / 15 minutes or clear instantly), so complex districts never leave missed corners or backtracking.
- **Smart pausing**: opening menus, cutscenes, or unlocatable scenes pauses recording with a gentle hint — no jumping or false lines (never triggers falsely inside ordinary rooms). Back to normal gameplay and it resumes instantly.
- **Sync with the in-game map**: open the big map with `M`, press `Alt + S`, and the companion syncs its view to the area you're looking at and recalibrates your position in under 100 ms.
- **Win11 HDR support + ultrawide diagnostic & calibration workbench**: defaults to ultra-low-latency GDI in SDR and automatically switches to **Windows.Graphics.Capture (WGC)** with tone mapping when Windows 11 HDR is detected or frame capture anomalies occur (or switch manually between `Auto / GDI Only / Force WGC`; WGC keeps tracking even when the companion overlaps the game). Open **Settings → Tracking Diagnostics & Calibration** to live-preview the capture region, run one-click auto-detect, or drag/resize the calibration circle for **21:9, 16:10, or 32:9** displays (saved per aspect ratio).

### 2. Proximity Auto-Sense HUD, clear nearby targets without switching windows

- **Shows only when near collectibles, zero clutter otherwise**: walking close to uncollected points brings up a compact side HUD displaying **smooth directional arrows, distance tiers, vertical height badges, 4-digit safe passcodes, and time/prerequisite hints**. Completely mouse-passthrough during gameplay; hold `Alt` to show your cursor to hover for location photos, click to focus the main map, or drag/resize the container freely (auto-avoids the top-left minimap).
- **One-hand marking + 5-second undo**: dynamically activates `Alt + 1~5` (mark collected) and `Alt + X` (undo within 5 s) **only while HUD items are displayed**, and releases them immediately once cleared so your game keys stay free. Prefix can be changed to `Ctrl+Alt` or `Shift+Alt` (or disabled) in Settings.

### 3. Six height tiers for all 1,629 collectibles

Every collectible is pre-tagged by height, **relative to your current floor** (ground-level markers in the sewers won't be mislabeled as "underground"):

| Tag | Where it is | Route tip |
| :--- | :--- | :--- |
| **Sky** | Floating balloon chests, suspended points | Look up, or glide in from above |
| **High** | Rooftops, scaffolding, platforms | Use the "high / sky" filter and sweep rooftops with the zipline |
| **Indoor** | Inside buildings, hidden rooms | Find the entrance; don't waste time on the roof |
| **Ground** | Current street level | Clean icon, no extra badge |
| **Low** | Under bridges, lower banks, channels | Check stairs, bridge arches, and watersides |
| **Unknown (?)** | Unverified or newly added points | Re-tag from the detail card; saved with your progress |

- Overlapping markers at the same spot auto-sort from high to low; step through them in the detail card.

### 4. Click-through mini orb, zero flicker

- `Alt + M` (or the orb button) collapses the window into a small compass orb at the screen edge, smoothly and without flicker, returning focus to the game instantly.
- **Zero misclicks in combat**: while the game hides the mouse cursor, clicks on the orb pass straight through to the game. Hold `Alt` or open a menu and the orb lights up — click to expand centered on your character, drag to park it in any corner.

### 5. Quick marking, dual themes, hotkey recorder & dual silent updates

- **Progress marking**: left-click for guide notes and passcodes, right-click to mark collected (5-second undo), `Shift` + drag to batch-mark an area. The 4 respawning resource types are hidden by default for a clean view.
- **Dark / light themes + 6 accent colors**: one click in the top bar, tuned for different lighting and tastes.
- **Interactive hotkey recorder & conflict guard**: click directly in **Settings → Hotkeys & Always-on-Top** to record any `Ctrl / Alt / Shift + Key` or single `F1–F12` shortcut. Global hotkeys suspend automatically during recording, while OS-reserved combos (`Alt+F4`, `Alt+Tab`, `Alt+Space`), duplicate primary keys, HUD slot overlaps, and externally occupied shortcuts are detected and blocked in real time.
- **Dual silent auto-updates**: automatically checks upstream **Gucia Library** map data on startup and hot-reloads new markers and screenshots in place without restarting; also silently downloads new app builds with SHA-256 verification so one click restarts into the latest version with all local data and progress preserved.
- **Progress portability & backups**: everything stays on your machine; export/import works and interoperates with the web version **Gucia Library**. The last **5 backups** are kept automatically before any import, reset, or batch operation.

---

## Quick Start

1. **Download**: grab the latest build from the [Releases page](https://github.com/XinLinYu/silver-palace-map-companion/releases/latest):
   - **Full offline edition (`SilverPalaceMapCompanion-v1.2.0-win-x64-full.zip`, recommended)**: bundles the offline map tiles and all 1,629 markers. **Extract the entire archive** to any folder first, then double-click `白银之城全收集地图助手.exe` (do not launch directly inside the ZIP or pull out only the `.exe`).
   - **Lightweight single-file edition (`SilverPalaceMapCompanion-v1.2.0-win-x64-lite.zip`)**: executable only; on first launch click **One-Click Download Map Data** (~7 MB) to pull the core pack in seconds.
2. **Set game window mode**: in Silver Palace display settings, choose **Borderless Windowed** or **Windowed** so the map overlay can float reliably above the game.
3. **Wait for first-time indexing**: the first launch spends about **5–10 seconds** preparing the local positioning index; once ready, every subsequent launch starts up instantaneously.
4. **Start exploring**: press `Alt + M` anytime to show or hide the map, right-click markers as you collect them, and cruise to 100% completion.

---

## Hotkeys

> Global hotkeys work out of the box and can be re-recorded under **Settings → Hotkeys & Always-on-Top**.

| Control | Action |
| :--- | :--- |
| `Alt + M` | Expand the map centered on your character / collapse to the click-through orb and return focus to the game |
| `Alt + S` | After opening the in-game map with `M`, sync the view and recalibrate position |
| `Alt + 1~5` / `Alt + X` | Mark the corresponding Proximity HUD item collected / undo within 5 seconds (active only when HUD is visible) |
| **Left-click marker** | View notes, 4-digit safe passcode (one-click copy), and location screenshot |
| **Right-click marker** | Mark / unmark as collected (5-second undo) |
| **`Shift` + left-drag** | Box-select an area and batch-mark as collected |
| **Mouse wheel** | Smooth zoom centered on the cursor |
| **Drag top bar / double-click top bar** | Move window / toggle maximized (drag window edges to resize) |
| `Esc` | Close fullscreen preview, dialogs, menus, detail card, or selection bar, in order |

---

## FAQ

<details>
<summary><strong>Will this put my game account at risk?</strong></summary>

No. The tool strictly follows **0 injection, 0 memory access, 0 decompilation**: it only reads the screen via documented Windows capture APIs (GDI / WGC) to recognize the minimap position. No DLL injection, no memory reading, no game file modification, no process handles, no low-level keyboard hooks, and no admin rights — all source code is public in this repository for anyone to audit.
</details>

<details>
<summary><strong>Why isn't the map window showing above the game?</strong></summary>

Check two settings:
1. Silver Palace's display mode is **Borderless Windowed** or **Windowed** (exclusive fullscreen covers all desktop overlays).
2. **"Always on top of the game"** is enabled in the companion's **Settings** (top right).
</details>

<details>
<summary><strong>Why doesn't positioning start immediately, or pause sometimes?</strong></summary>

- **First-launch indexing**: the first run needs 5–10 seconds to build local positioning data; wait for the "ready" hint, then switch back to the game.
- **Non-gameplay screens auto-pause**: menus, the big map, cutscenes, or the companion window covering the game's minimap in GDI mode all pause positioning to avoid false jumps; it resumes the moment you're back to exploring.
- **Manual recalibration**: press `M` in game to open the big map, then `Alt + S` to sync and recalibrate instantly.
- **Using 21:9 ultrawide, 16:10, or Windows 11 HDR**: open **Settings → Tracking Diagnostics & Calibration**, make sure capture mode is set to **Auto** or **Force WGC** (automatic HDR tone mapping), and click **Auto-Detect** or drag the green ring onto your minimap and save.
</details>

<details>
<summary><strong>How do updates work? Will I lose my progress?</strong></summary>

Both map data and application updates run silently in the background. Upstream map marker updates hot-reload in place without restarting; when a new app version is downloaded and SHA-256 verified, an update icon appears next to the follow toggle (or check manually under Settings → Software Update). One click restarts into the new version while preserving your offline map and all collection progress.
</details>

<details>
<summary><strong>How do I move my progress to a new PC?</strong></summary>

All settings and progress live locally and are never uploaded. Before switching, use **Settings → Export Progress**, then **Import Progress** on the new machine — personal notes and manual height re-tags included. It also interoperates with the web version **Gucia Library**.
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

# Type-check and build the frontend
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
# Full Rust unit & real-map integration tests
cargo test --manifest-path src-tauri/Cargo.toml --all-targets

# Frontend data and icon integrity checks (requires local map cache)
node scripts/test-frontend-integrity.mjs
node scripts/test-all-markers-and-features.mjs
```

</details>

---

## Credits & License

- **Map data & rights**: collectible coordinates, indoor maps, base map, and guide screenshots loaded by this companion come from the community project **[Gucia Library · Silver Palace Collectibles Map (Hyperlayer)](https://github.com/Mercynuonuo/gucia-library-map)**. Huge thanks to the original author and every player who maintains the markers! Please note: the upstream **MulanPSL-1.0** license applies strictly to its listed original source code; map data files (`data.js`, `indoor-data.js`, etc.) are excluded from that code license, and game maps, screenshots, and artwork remain the property of their respective rights holders. This companion is permanently free — **never for paid resale or commercial redistribution**.
- **Program license**: the [MIT License](LICENSE) in this repository applies **solely to the original source code of this desktop companion** (excluding upstream map data, third-party dependencies, and game-related assets or screenshots).
- **Disclaimer**: this is an unofficial, fan-made third-party tool with no affiliation to the Silver Palace developers. Issues and suggestions are welcome via GitHub Issues.
