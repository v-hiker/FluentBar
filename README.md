# FluentBar

FluentBar 是面向 Windows 11 的任务栏替代应用，提供应用切换、系统托盘、状态区和配套面板，可按显示器配置任务栏布局与组件。项目用 Rust 开发，界面由 Windows 原生 GPU 渲染。

## 下载和运行

Windows 11 x64 提供安装版（推荐）与便携版，共用 `%APPDATA%\FluentBar\config.toml` 配置：

| 版本 | 文件 | 特点 |
| --- | --- | --- |
| **安装版（推荐）** | [FluentBar-x64-setup.exe](https://github.com/v-hiker/FluentBar/releases/latest/download/FluentBar-x64-setup.exe) | 安装至 `C:\Program Files\FluentBar`（受管理员写保护），带开始菜单快捷方式、系统「已安装的应用」卸载入口（自动还原原生任务栏）及应用内安装器原地升级 |
| **便携版** | [FluentBar.exe](https://github.com/v-hiker/FluentBar/releases/latest/download/FluentBar.exe) | 单文件免安装运行；放在用户可写目录时，开机自启将限定为标准用户权限以避免提权风险 |

- [下载校验汇总 SHA256SUMS.txt](https://github.com/v-hiker/FluentBar/releases/latest/download/SHA256SUMS.txt)
- [所有版本和更新说明](https://github.com/v-hiker/FluentBar/releases)

首次运行默认接管任务栏。右键点击托盘中的 FluentBar 图标，可以打开「FluentBar 设置」。启动时可能出现 Windows 管理员权限确认，标准权限也可通过命令行启动。

使用便携版时，FluentBar 正在运行也可直接双击另存的新版 `FluentBar.exe`，它会比较版本并自动覆盖正在使用的副本后重启。应用内更新与本地更新均强制校验 SHA-256。

## 界面截图

**任务栏预览与外观设置**

![FluentBar 外观设置，包含任务栏应用区与状态区预览](docs/screenshots/taskbar-settings.png)

**快捷设置**

<img src="docs/screenshots/quick-settings.png" alt="FluentBar 快捷设置，包含媒体播放、网络、蓝牙、投影和音量" width="400">

截图由 GitHub Actions 的 Windows 运行器使用演示数据渲染。

## 主要功能

- **应用区**　显示 Windows 的固定应用和正在运行的窗口。支持在 FluentBar 内拖动排序、实时窗口缩略图，并可设置缩略图的悬停延迟。
- **托盘与状态区**　显示应用托盘图标、网络、音量、电池、输入法和时钟。可以将图标在任务栏与折叠托盘间拖动。
- **系统面板**　提供开始菜单、搜索、任务视图、通知中心和日历。快捷设置可操作 Wi-Fi、蓝牙、音量和亮度，也提供兼容媒体会话的播放控制与进度。
- **布局与显示**　支持多屏、顶部或底部布局、图标对齐、悬浮 Dock、材质和动效。自动隐藏和全屏避让可以分别设置。
- **系统监控与扩展**　内置 CPU、GPU、内存和网络监控，并可承载兼容的第三方任务栏组件。兼容的 Argus 任务栏监视窗口保留原有读数、配色和交互，挂载受组件权限和 DPI 模式影响。

## 恢复 Windows 任务栏

右键点击托盘中的 FluentBar 图标，选择「退出 FluentBar」，即可退出并恢复 Windows 任务栏。界面不可用时，在可执行文件所在目录用 PowerShell 执行：

```powershell
.\FluentBar.exe --restore
```

| 参数 | 用途 |
| --- | --- |
| `--keep-native` | 保留 Windows 任务栏，并排预览 FluentBar |
| `--replace-native` | 以默认的任务栏替代模式启动 |
| `--standard-user` | 以标准用户权限启动 |
| `--self-test` | 运行本机兼容性自检 |

配置文件位于 `%APPDATA%\FluentBar\config.toml`。

## 从源码构建

在 Windows x64 上安装 Rust stable 和 MinGW-w64，并让 `windres.exe` 可从 `PATH` 调用。在仓库根目录执行：

```powershell
rustup target add x86_64-pc-windows-gnu
cargo build --locked --release --target x86_64-pc-windows-gnu
cargo test --locked --target x86_64-pc-windows-gnu
```

可执行文件位于 `target\x86_64-pc-windows-gnu\release\fluentbar.exe`。如需同时构建 NSIS 安装包（需安装 NSIS，可运行 `./scripts/install-nsis.ps1`）：

```powershell
./scripts/build-installer.ps1
```

安装包将生成到 `dist\FluentBar-x64-setup.exe`。

## 版本与许可

「设置 → 更新」默认从本仓库的 GitHub Releases 检查稳定版。

首版为 `0.0.1`。下一版先将 `Cargo.toml` 和 `Cargo.lock` 中的项目版本递增到 `0.0.2`，之后依次使用 `0.0.3`、`0.0.4`。提交遵循 [Conventional Commits](https://www.conventionalcommits.org/) 规范（如 `feat(monitor): ...`、`fix(wifi): ...`、`perf(telemetry): ...`、`refactor:`、`docs:`、`ci:`、`chore:`，破坏性变更使用 `!:` 或 `BREAKING CHANGE:`），可在 [CHANGELOG.md](CHANGELOG.md) 中填写对应 `## [v0.0.x]` 说明（未手写时发布流水线也会自动按 `feat` / `fix` / `perf` 等提交类型归类生成）；把版本与对应改动一起提交，再推送匹配的标签（例如 `v0.0.2`），GitHub Actions 会在 Windows 上测试和构建，并将可执行文件、SHA-256 校验及完整变动说明一并发布到 [GitHub Releases](https://github.com/v-hiker/FluentBar/releases)。

[Actions](https://github.com/v-hiker/FluentBar/actions) · [问题反馈](https://github.com/v-hiker/FluentBar/issues) · [MIT 许可证](LICENSE)
