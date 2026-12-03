# Changelog

All notable changes to **Batten** are documented in this file following [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Conventional Commits 1.0.0](https://www.conventionalcommits.org/).

> Publishing workflow: when pushing a `v0.0.x` tag, GitHub Actions extracts the matching `## [v0.0.x]` section from this file as the Release notes; if no manual entry exists yet, commits since the previous tag are automatically parsed and grouped (`⚠️ Breaking Changes` / `✨ Features` / `🐛 Bug Fixes` / `⚡ Performance` / `♻️ Refactor` / `📝 Documentation` / `🔧 Build & CI` / `📦 Other Changes`).

## [v0.0.9]

### ✨ Features
- **animations**: upgrade expand/collapse chevrons and native-style controls across the Taskbar, Notification Center, Quick Settings, Task View, and Settings to smooth spring-driven Direct2D vector animations (honoring the reduced-motion / animations toggle).
- **start-menu**: add an embedded native Win32 IME-ready search box (`SearchEdit`), Windows Start native pin synchronization (`Export-StartLayout`) with local pin preservation, unified A–Z letter jump rail with drag bubble, and shared async app icon caching.
- **flyouts & taskbar**: add independent flyout backdrop material/opacity/blur settings using WinRT `HostBackdropBrush`, PerMonitorV2 + Common Controls v6 application manifest (`assets/batten.manifest`), first-run native Windows taskbar preference import, configurable taskbar/tray attention effects, and configurable notification history limits.

### 🐛 Bug Fixes
- **start-menu**: eliminate first-open and intermittent flicker via synchronous WinRT `Compositor` commits, startup backdrop warmup, RAII DWM cloaking + `GdiFlush`/`DwmFlush` atomic first-frame reveal, unchanged background index refresh deduplication, selective icon cache eviction, and pinned-icon prefetching.
- **render**: fix `DrawCtx::draw_rotating_text` transform matrix translation error causing rotated icons to drift off-center on HiDPI displays.
- **taskbar & services**: improve window minimize/restore warp transitions (with native fallback for Remote Desktop), move Jump List loading onto an async worker with hash caching, harden TSF IME right-click menus, tray icon harvesting/retry, WPN notification DB caching, and re-entry-safe Wi-Fi/Bluetooth actions.

### 🔧 Build & Packaging
- **installer**: replace PowerShell 7-only 3-argument `[IO.File]::Move` in `scripts/build-installer.ps1` with `Move-Item -Force` for Windows PowerShell 5.1 compatibility.

## [v0.0.8]

This is the first public release under the Batten name. If you are upgrading from FluentBar v0.0.5 or earlier, choose `Batten-x64-setup.exe` for an installed copy or `Batten.exe` for a portable copy.

- Layout presets and third-party components now open inside Settings, using its navigation, light and dark themes, and display scaling.
- Save or import a first layout directly from the presets page. Overwrite and delete actions ask for confirmation in the same view.
- The component page shows a compact empty state or a list with per-component display, hosting status and management controls.
- Use the parent breadcrumb or Escape to return to the previous settings page.

## [v0.0.7]

- Save, apply, import and export named taskbar layouts, and assign layouts to local display arrangements.
- Inspect the host, display and status of compatible third-party components and enable or disable management per component.
- Navigate the replacement taskbar with Win+T and expose the taskbar, Quick Settings and Settings controls to Windows accessibility clients.
- Split the Updates and About settings pages into separate modules. Taskbar pointer actions and keyboard navigation use the rendered control bounds.

## [v0.0.6]

- Rename FluentBar to Batten. Existing profiles and running-instance handoffs remain compatible across the rename.
- Share immutable search index snapshots across windows and invalidate search results when file indexing completes.
- Respect the configured telemetry interval during other hardware refreshes and preserve the order of device changes while dragging audio sliders.
- Apply clock seconds and custom Start/Search settings immediately and respect the saved standard-user startup preference.
- Reduce wallpaper preview blur cost, avoid redundant glass redraws and align Task View layout with the per-monitor visibility setting.
- Support supplementary Unicode characters in search and settings, show empty search results and keep file actions separate from app actions.
- Isolate concurrent notification database reads and release temporary database copies when the query finishes.

## [v0.0.5] - 2026-12-01

### ✨ Features
- **start-menu**: add comprehensive Start Menu customization settings (highlight newly installed apps with configurable 3/7/14/30-day window, default view Pinned vs All apps, All apps Grid/List toggle, recent files toggle, top search bar toggle, footer user profile toggle) and highlight newly installed apps with accent badges across Recommended, All apps ("Recently added" section), and Pinned tiles
- **uninstall**: add direct app uninstallation from Start Menu and Taskbar context menus (`src/services/uninstall.rs`) supporting Win32/MSI/NSIS/Inno/Electron Uninstall registry matching (with `MsiExec /I` -> `/X` normalization and `ShellExecuteExW` UAC elevation) and confirmed UWP/MSIX `Remove-AppxPackage` removal, with clean fallback to Windows Settings
- **ux**: add thumbnail and tray overflow vertical aim corridors, ellipsis thumbnail titles, thumbnail card right-click menu, Start Menu drag edge auto-scroll, and bolder/higher-contrast taskbar system monitor figures (`12.5pt SemiBold` digits with deeper ink and column headroom)

### 🐛 Bug Fixes
- **tray**: track `owner_pid` and deduplicate same-process sibling-window tray icon re-registrations (fixing duplicate Wallpaper Engine icons in tray overflow) while preserving multi-instance apps, multi-sensor icons, clickable callbacks, and `NIM_DELETE` semantics
- **start-menu**: add zero-polling `Start Menu` filesystem and `AppModel\Repository\Packages` registry change watcher, non-dropping refresh queue, icon cache invalidation on index updates, and stale `appsfolder:` / `.lnk` pinned shortcut rebinding when switching from WindowsApp to desktop installer versions
- **taskbar**: decouple Dock magnification from thumbnail previews and tighten vertical aim corridor leave grace so hover magnification stays smooth after previews appear; add `AppOverflowPopup` `WM_MOUSELEAVE` handling and magnified auto-hide hover margins

## [v0.0.4] - 2026-12-01

### ✨ Features
- **packaging**: add signed-ready NSIS x64 installer (`FluentBar-x64-setup.exe`) with ACL-hardened Program Files install, Start Menu shortcut, Apps & Features uninstaller (restoring the native taskbar), in-app installer updates, and privilege-safe portable autostart guards
- **start-menu**: redesign Start Menu with configurable compact/standard/spacious Windows 11 proportions, real Windows account avatar, ad-free two-column Recent items, `FOLDERID_AppsFolder` UWP/MSIX indexing, and drag-to-reorder pinned tiles
- **context-menu**: complete bidirectional Taskbar and Start Menu app context menus with floating hover side submenus (`More`), menu width clamping, and magnified taskbar icon zoom lock on right-click with overlap-free menu anchoring
- **settings**: add layout, badge style, notification width/grouping/preview, and clock/calendar size & single-line customization options
- **taskbar**: upgrade window minimize/restore warp/trapezoid animations and TSF language bar button discovery

### 🐛 Bug Fixes
- **notifications**: persist `ClearWatermark` across `LIMIT` windows and honor read history so cleared notifications never reappear when new toasts arrive
- **context-menu**: keep the floating side submenu open across outer menu margins, diagonal pointer sweeps, and sibling pane clicks/focus transitions
- **taskbar**: suppress continuous hover bounce during context-menu zoom locks and clear stale hover slots cleanly when pointers leave the bar

### 🔧 Build & CI
- **ci**: build, smoke-test, checksum (`SHA256SUMS.txt`), and publish both `FluentBar-x64-setup.exe` and `FluentBar.exe` on `v0.0.x` releases

## [v0.0.3] - 2026-12-01

### ✨ Features
- **monitor**: add built-in zero-driver taskbar performance monitor (`pdh.dll`, `nvml.dll`, system telemetry) with CPU/GPU/Memory/Disk/Network/Battery/Uptime metrics, 4 layout styles (`Labels`, `Curves`, `Capsules`, `Figures`), stay-open right-click quick panel, and grouped drag-to-reorder settings
- **glass**: add real-time Glass/Acrylic backdrop luminance sampling with overlay inversion and per-segment hysteresis contrast adaptation on dark wallpapers and dark windows
- **quick-settings**: support inline Wi-Fi password input box (WPA3-SAE / WPA2-PSK / WPA-PSK / WEP, reveal toggle, auto-connect, clipboard paste, Enter submit) and move status capsule items (`WLAN`, `Bluetooth`, `Volume`, `Battery`) to Quick Settings tab
- **taskbar**: add dedicated persistent `scroll_volume_enabled` toggle under Quick Settings

### 🐛 Bug Fixes
- **wifi**: stop jumping to `ms-settings:network-wifi` on unsaved encrypted Wi-Fi clicks; add native `WlanSetProfile` / `WlanDeleteProfile` flow, multi-entry SSID merging, WPA3-to-WPA2 XML fallback, and inline error feedback
- **monitor-panel**: fix muddy dark chips and heavy borders in Light theme caused by alpha overwrites, apply uniform scale-to-fit preview rendering, and replace solid dots with hollow radio rings

### ⚡ Performance
- **telemetry**: register PDH counters on demand by active metrics (skip `\GPU Engine(*)` when NVML is present), reuse scratch buffer for zero-alloc reads, skip history ring updates outside `Curves` mode, and use zero-clone slices plus cached text widths in taskbar rendering

## [v0.0.2] - 2026-12-01

### ✨ Features
- **updater**: compare downloaded EXE version against a running instance on double-click and replace the older instance cleanly
- **start-menu**: complete the Start context menu with system management, Terminal, Search, Run, and a grouped Shut down / sign out submenu (with sleep and hibernate detection)

### 🐛 Bug Fixes
- **start-menu**: fix unresponsive Restart / Shut down confirmations and surface Windows error messages when power actions fail

## [v0.0.1] - 2026-11-30

### ✨ Features
- **core**: initial stable release — native Windows 11 taskbar and Quick Settings built with Rust, DirectComposition, and Direct2D, supporting Liquid Glass / Acrylic / Mica backdrops, dock hover magnification, native system tray takeover, IME switcher, and tray drag reordering
