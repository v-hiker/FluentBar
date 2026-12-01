# Changelog

All notable changes to **FluentBar** are documented in this file following [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Conventional Commits 1.0.0](https://www.conventionalcommits.org/).

> Publishing workflow: when pushing a `v0.0.x` tag, GitHub Actions extracts the matching `## [v0.0.x]` section from this file as the Release notes; if no manual entry exists yet, commits since the previous tag are automatically parsed and grouped (`⚠️ Breaking Changes` / `✨ Features` / `🐛 Bug Fixes` / `⚡ Performance` / `♻️ Refactor` / `📝 Documentation` / `🔧 Build & CI` / `📦 Other Changes`).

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
