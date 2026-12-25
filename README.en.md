<p align="center">
  <img src="src-tauri/icons/icon.png" alt="Silver Palace · Trail Atlas icon" width="108" />
</p>

<h1 align="center">Silver Palace · Trail Atlas</h1>

<p align="center">
  An external all-collectibles map companion for <strong>Silver Palace</strong> on Windows<br />
  <strong>0 injection · 0 memory access · 0 decompilation</strong> — live player tracking, movement trails, and all 1,629 collectibles at a glance
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Version-v1.3.1-3b82f6?style=flat-square" alt="Version v1.3.1" />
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
  <a href="#whats-new-in-v131">v1.3.1 New</a> ·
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

## What's New in v1.3.1

- **Quick Peek Guide Photo Overlay (default `Alt + Q`)**: hold `Alt + Q` in-game without alt-tabbing to instantly preview the location photo, height tag, 4-digit safe passcode, and prerequisite hints for your tracked target or nearby uncollected item — hides on release and never steals game focus. When tracking an underground item from the surface, shows the nearest sewer entrance photo first. Switch between hold and press-to-toggle in **Settings → Minimap & HUD**, or rebind the hotkey in **Hotkeys & Theme**.
- **Map Quick Filter Bar & Custom Filter Presets**: a collapsible **Quick Filter Bar** at the top-left of the map lets you filter by height (High / Indoor / Ground / Low / Unknown — switching to Upper / Secret Room / Canal underground) or **Password Only** in one click, synced across the main map, Floating Minimap, Proximity HUD, and `Alt + N` Find Nearest. Save up to **8 custom presets** in the left sidebar to switch filter combos anytime.
- **Sewer Entrance Photo Preview**: hover any sewer entrance badge on the surface map to preview its real in-game entrance photo (left-click to enter the sewer layer, right-click to open the full-size image). While tracking an underground collectible from the surface, hold `Alt` and hover the Proximity HUD target card — or press `Alt + Q` — to see the nearest entrance photo.
- **Live Multi-Language UI & Bilingual Search**: switch instantly between **Follow System**, **简体中文**, **繁體中文**, and **English** under **Settings → Hotkeys & Theme → Language** with no restart — updating the main map, Floating Minimap, Proximity HUD, Quick Peek overlay, mini orb, and system tray together. The search bar also supports mixed Chinese and English keywords.

---

## Highlights

- **Screen-only tracking, safe for your account**: strictly **0 injection, 0 memory access, 0 decompilation**. It never touches game files or processes and needs **no admin rights**. Free, open source, and works with Windows 11 HDR and ultrawide screens.
- **Live position, movement trail & sewer previews**: follows your character and facing direction automatically, switches underground sewer floors as you enter them (4 areas, 7 floors), draws your movement trail, and lets you hover surface sewer badges to preview real entrance photos.
- **Floating Minimap & Quick Peek (`Alt + M` / `Alt + Q`)**: press `Alt + M` to collapse into a click-through Floating Minimap (or mini orb) showing nearby spots, height tags, your trail, and a live compass; hold `Alt + Q` anytime in-game to Quick Peek the target's location photo and passcode without leaving the game.
- **Track Collectible & Find Nearest (`Alt + N`)**: not sure what to grab next? Press `Alt + N` to lock onto the nearest uncollected item in your current district, with live guidance across the main map, floating minimap, and alert bar. Auto-advances when collected, and guides you to the nearest sewer entrance first for underground items.
- **Proximity alerts & "Collect Later"**: walking near uncollected chests or safes pops up a compact alert with direction, height, and 4-digit passcodes — mark done with `Alt + 1~5` or undo with `Alt + X`. Mark blocked or timed spots as **Collect Later** to come back and sweep them later.
- **Quick filters, custom presets & multi-language**: all **1,629 collectibles** come with height tags and location screenshots. Filter by height or Password Only right on the map, save custom filter presets in the sidebar, switch languages live (Simplified Chinese / Traditional Chinese / English), and enjoy background map & app updates with local saves compatible with **Gucia Library**.

---

## Screenshots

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
  <sub>All 12 districts and 1,629 collectibles, with the Quick Filter Bar at the top-left and a sidebar checklist to filter, save custom presets, and track progress</sub>
</p>

<p align="center">
  <img src="docs/assets/screenshots/track-collectible.jpg" alt="Track Collectible and Find Nearest (Alt + N)" width="960" />
  <br />
  <strong>Track Collectible & Find Nearest (Alt + N)</strong>
  <br />
  <sub>Press Alt + N anytime to lock onto the nearest uncollected item in your current district with a live guide line and top status bar — skip or cancel anytime, or let it advance automatically when collected</sub>
</p>

<table>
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
      <img src="docs/assets/screenshots/multilang-switch.jpg" alt="Live Multi-Language UI switch (Simplified Chinese / Traditional Chinese / English) and Hotkeys settings" />
      <br />
      <strong>Live Multi-Language UI & Hotkeys</strong>
      <br />
      <sub>Switch live between Simplified Chinese, Traditional Chinese, and English under Hotkeys & Theme (all overlays and tray update together), and customize Alt + Q and all global hotkeys</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/floating-minimap.jpg" alt="Floating Minimap in rotate-with-view and fixed-north modes" />
      <br />
      <strong>Floating Minimap & live compass</strong>
      <br />
      <sub>Press Alt + M to collapse into a Floating Minimap supporting rotate-with-view (left) or fixed north (right). Click-through while playing; hold Alt to drag, resize, zoom, track, or right-click to mark collected</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/proximity-hud.jpg" alt="Proximity HUD in gameplay passthrough and Alt interactive modes" />
      <br />
      <strong>Proximity HUD & tracked target bar</strong>
      <br />
      <sub>Pops up near uncollected items (left) with tracked target, arrows, heights, 4-digit passcodes, Alt + 1~5 quick-mark, and Alt + X undo; hold Alt for interactive controls (right) to mark items "Collect Later"</sub>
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
      <img src="docs/assets/screenshots/detail-safe.jpg" alt="Marker details, passcodes, location photo, and quick actions" />
      <br />
      <strong>Marker details, 4-digit passcodes & screenshots</strong>
      <br />
      <sub>Left-click any marker for tips, an in-game location photo (click to zoom), 4-digit safe passcode (one-click copy), Track Collectible / Collect Later buttons, custom notes, and height edits</sub>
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

### 1. Live positioning, movement trail & underground floors

- **Follows as you play**: reads your in-game top-left minimap to show where you are and which way you're facing. Works whether your game minimap is locked north or rotates with the camera.
- **Remembers where you walked**: keeps the last **10 minutes** of your path by default (switchable to 5 / 8 / 10 / 15 minutes or clear with one click) so you don't double back in big districts.
- **Pauses cleanly**: opening menus, cutscenes, or unlocatable scenes pauses tracking automatically so the marker never jumps around (entering ordinary rooms won't trigger a false pause). Resumes as soon as you're back to exploring.
- **Sync with the in-game map**: press `M` to open the in-game map, then `Alt + S` to align the companion to the exact area you're viewing and recalibrate your position.
- **Win11 HDR & ultrawide ready**: handles Windows 11 HDR automatically without washed-out capture. On 21:9, 16:10, or 32:9 screens, open **Settings → Tracking & Calibration** to run auto-detect or drag the green ring onto your minimap and save (stored separately per aspect ratio).

### 2. Floating Minimap & mini orb (stay in the game)

- **Collapses into a Floating Minimap**: press `Alt + M` to shrink the main window into a movable, resizable floating minimap (you can switch back to the compact mini orb in Settings anytime).
- **Nearby spots at a glance**: shows surrounding terrain, uncollected markers, height tags, "Collect Later" clock icons, your trail, and your active tracking line. Supports fixed north or rotate-with-view with a live compass needle.
- **Never blocks gameplay**: clicks pass straight through to the game while you run or fight. Hold `Alt` to bring up your cursor so you can move or resize it, scroll to zoom, left-click a marker to track it, or right-click to mark it collected (`Shift + Right-click` for "Collect Later").

### 3. Collectible tracking, sewer previews & Quick Peek (`Alt + N` / `Alt + Q`)

- **No guesswork when cleaning up**: press `Alt + N` (or click **Track Collectible** on any marker) to pin the closest uncollected spot in your current district first. It respects your active category, height, and Password Only filters and skips "Collect Later" items.
- **Synced everywhere**: your target line and direction show up together on the main map, Floating Minimap, and the top bar of the Proximity HUD. Once you mark it collected, it automatically moves on to the next closest item (toggleable in Settings).
- **Sewer routing & entrance photo previews**: hover any sewer entrance badge on the surface map to see its real location photo (left-click to enter, right-click for full size). If you track an underground chest while on the surface, it guides you to the nearest sewer entrance first — and holding `Alt` over the HUD target card or pressing `Alt + Q` shows that entrance photo immediately.
- **Quick Peek guide photo (`Alt + Q`)**: hold `Alt + Q` while playing to pop up the location screenshot, height, 4-digit passcode, and notes for your tracked or nearby item without leaving the game — hides on release and never steals focus (switchable to press-to-toggle in **Settings → Minimap & HUD**).

### 4. Proximity alerts & "Collect Later"

- **Shows up only when you're close**: by default, the Proximity HUD sits neatly below the Floating Minimap without overlapping. Walk near uncollected items and it shows direction, distance, height, 4-digit passcodes, and prerequisite hints. Adjust the alert distance freely (20%–80%) with a slider in Settings.
- **One-hand marking**: while alerts are on screen, press `Alt + 1~5` to mark that item collected, or `Alt + X` within 5 seconds to undo. Hotkeys release automatically when nothing is nearby, and you can change the modifier key or turn them off.
- **Tag tricky spots "Collect Later"**: missing a quest, waiting on a time window, or can't reach a chest yet? Click the clock icon on the detail card or HUD (or `Alt + Right-click` on the main map / `Shift + Right-click` on the Floating Minimap) and optionally pick a reason. It won't count toward completion or spam your proximity alerts, clears automatically once collected, and has a one-click filter in the sidebar so you can sweep them later.

### 5. Height tags, quick marking & clean settings

All **1,629 collectibles** are tagged by height relative to your current floor (ground-level sewer spots stay tagged as ground):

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
- **Live multi-language & organized settings**: grouped into 5 tabs (Minimap & HUD, Display & Trail, Tracking & Calibration, Hotkeys & Theme, Data & Updates) with instant auto-save, live **Simplified Chinese / Traditional Chinese / English** switching (including overlays, tray, and bilingual search), dark/light themes, 6 accent colors, and click-to-record hotkeys with conflict checks.
- **Automatic map & app updates**: new community markers refresh silently in the background without restarting. App updates also download in the background — click the top update icon to restart now, or let it apply automatically the next time you launch. Your map files and progress stay untouched.
- **Local saves & backups**: everything stays on your PC. Export/import works with the web **Gucia Library** (including notes, custom heights, and "Collect Later"), and the last **5 backups** are saved automatically before any import, reset, or batch change.

---

## Quick Start

1. **Download & extract**: grab the latest version from the [Releases page](https://github.com/XinLinYu/silver-palace-map-companion/releases/latest):
   - **Full edition (`SilverPalaceMapCompanion-v1.3.1-win-x64-full.zip`, recommended)**: includes the offline map and all 1,629 markers. **Extract the whole ZIP to a folder** first, then run `白银之城全收集地图助手.exe` (don't launch from inside the ZIP or pull out only the `.exe`).
   - **Lite edition (`SilverPalaceMapCompanion-v1.3.1-win-x64-lite.zip`)**: app executable only. On first launch, click **Download Data** (~7 MB) and you're ready in seconds.
2. **Set game display mode**: set Silver Palace to **Borderless Windowed** or **Windowed** so the map and floating minimap can stay on top of the game.
3. **Wait a few seconds on first launch**: the first run takes about **5–10 seconds** to build the local positioning index. Once it shows ready, switch back to the game — future launches are instant.
4. **Start clearing**: press `Alt + M` anytime to toggle between the main map and Floating Minimap, press `Alt + N` to track the nearest item, hold `Alt + Q` to Quick Peek location photos, and right-click markers as you collect them.

---

## Hotkeys

> Rebind any global hotkey under **Settings → Hotkeys & Theme** by clicking and pressing your preferred keys.

| Control | Action |
| :--- | :--- |
| `Alt + M` | Show the main map centered on you / collapse to Floating Minimap (or mini orb) and return focus to the game |
| `Alt + S` | After opening the in-game map with `M`, align the view and recalibrate your position |
| `Alt + N` | Find the nearest uncollected item (current district first) and start tracking |
| `Alt + Q` | Hold to Quick Peek the location photo and passcode for your tracked or nearby item; hides on release (switchable to toggle in Settings) |
| `Alt + 1~5` / `Alt + X` | Mark the matching Proximity HUD item collected / undo within 5 seconds |
| **Hover / click sewer badge** | Hover to preview the entrance photo · Left-click to enter the sewer layer · Right-click to open full size |
| **Left-click marker** | View notes, 4-digit passcode (one-click copy), track target, and location photo |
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

Yes. It strictly follows **0 injection, 0 memory access, 0 decompilation** — it only reads the screen to recognize your minimap, never injects DLLs, never reads game memory, never modifies game files, never opens the game process, and requires no admin rights. All source code is open in this repository.
</details>

<details>
<summary><strong>Why isn't the map showing on top of the game?</strong></summary>

Check two things:
1. Silver Palace is set to **Borderless Windowed** or **Windowed** (exclusive fullscreen hides all overlays).
2. **Always on top of the game** is turned on in **Settings → Hotkeys & Theme**.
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

Everything is stored locally and never uploaded. Go to **Settings → Data & Updates → Export** to save a file, then **Import** it on your new PC (keeps notes, custom height tags, and "Collect Later" items). It also works with the web **Gucia Library**.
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
# Rust unit tests
cargo test --manifest-path src-tauri/Cargo.toml --lib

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
