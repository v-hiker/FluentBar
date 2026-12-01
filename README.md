# Batten

Batten 是面向 Windows 11 的任务栏替代应用，提供应用切换、系统托盘、状态区和配套面板，可按显示器配置任务栏布局与组件。项目用 Rust 开发，界面由 Windows 原生 GPU 渲染。

## 下载和运行

在 [GitHub Releases](https://github.com/v-hiker/FluentBar/releases) 选择 Windows 11 x64 的发布版本。自 0.0.6 起，产品名为 Batten。

| 版本 | 文件 | 特点 |
| --- | --- | --- |
| **安装版（推荐）** | `Batten-x64-setup.exe` | 默认安装至 `C:\Program Files\Batten`，从旧版升级时沿用原安装目录。支持开始菜单快捷方式、应用内升级和系统卸载，卸载时恢复 Windows 任务栏。 |
| **便携版** | `Batten.exe` | 单文件运行。在用户可写目录中启用开机自启时，以标准用户权限启动。 |

- [下载校验汇总 SHA256SUMS.txt](https://github.com/v-hiker/FluentBar/releases/latest/download/SHA256SUMS.txt)
- [所有版本和更新说明](https://github.com/v-hiker/FluentBar/releases)

首次运行默认接管任务栏。右键点击托盘中的 Batten 图标，可以打开「Batten 设置」。启动时可能出现 Windows 管理员权限确认，标准权限也可通过命令行启动。

使用便携版时，可双击另存的新版 `Batten.exe`。程序会比较版本，替换正在使用的副本并重启。通过应用内下载的更新会核对 SHA-256，手动下载的文件可用同一版本发布页的校验值核对。

## 界面截图

**任务栏预览与外观设置**

![Batten 外观设置，包含任务栏应用区与状态区预览](docs/screenshots/taskbar-settings.png)

**快捷设置**

<img src="docs/screenshots/quick-settings.png" alt="Batten 快捷设置，包含媒体播放、网络、蓝牙、投影和音量" width="400">

截图由项目的 Windows 离屏渲染测试使用演示数据生成。

## 主要功能

- **应用区**　显示 Windows 的固定应用和正在运行的窗口。支持在 Batten 内拖动排序、实时窗口缩略图，并可设置缩略图的悬停延迟。
- **托盘与状态区**　显示应用托盘图标、网络、音量、电池、输入法和时钟。可以将图标在任务栏与折叠托盘间拖动。
- **系统面板**　提供开始菜单、搜索、任务视图、通知中心和日历。快捷设置可操作 Wi-Fi、蓝牙、音量和亮度，也提供兼容媒体会话的播放控制与进度。
- **布局与显示**　支持多屏、顶部或底部布局、图标对齐、悬浮 Dock、材质和动效。自动隐藏和全屏避让可以分别设置。
- **系统监控与扩展**　内置 CPU、GPU、内存和网络监控，并可承载兼容的第三方任务栏组件。兼容的 Argus 任务栏监视窗口保留原有读数、配色和交互，挂载受组件权限和 DPI 模式影响。

### 布局预设、键盘导航与组件管理

- 在设置的「多显示器」页打开「管理预设」，为当前任务栏布局命名并保存。可以手动应用预设，也可以将预设绑定到当前屏幕组合，在启动或切换显示器时自动应用。导出的 TOML 文件可在另一台电脑导入，屏幕绑定保存在本机。
- Batten 接管任务栏时，按 `Win+T` 从左侧进入，按 `Win+Shift+T` 从右侧进入。`Tab`、`Shift+Tab` 或方向键切换项目，`Enter`、空格执行，`Esc` 返回先前的窗口。
- 在设置页按 `F6` 切换侧栏和正文，按 `Page Up`、`Page Down` 翻页。在快捷设置中聚焦音量或亮度滑块后，可用方向键调整数值。Windows 辅助技术可读取控件名称、开关状态和滑块值。
- 在设置的「托盘」页打开「管理组件」，可查看各组件所在的显示器和挂载状态，逐项启用或禁用管理。这两个管理页均沿用设置窗口的主题和导航，点击页首的上级页面名称或按 `Esc` 即可返回。

## 恢复 Windows 任务栏

右键点击托盘中的 Batten 图标，选择「退出 Batten」，即可退出并恢复 Windows 任务栏。界面不可用时，在可执行文件所在目录用 PowerShell 执行：

```powershell
.\Batten.exe --restore
```

| 参数 | 用途 |
| --- | --- |
| `--keep-native` | 保留 Windows 任务栏，并排预览 Batten |
| `--replace-native` | 以默认的任务栏替代模式启动 |
| `--standard-user` | 以标准用户权限启动 |
| `--self-test` | 运行本机兼容性自检 |

安装版与便携版使用同一份配置。新用户的配置文件位于 `%APPDATA%\Batten\config.toml`。已有 FluentBar 数据目录的用户继续使用原目录中的配置、备份及通知历史。如果两个目录都存在，优先使用 Batten 目录。

## 从源码构建

在 Windows x64 上安装 Rust stable 和 MinGW-w64，并让 `windres.exe` 可从 `PATH` 调用。在仓库根目录执行：

```powershell
rustup target add x86_64-pc-windows-gnu
cargo build --locked --release --target x86_64-pc-windows-gnu
cargo test --locked --target x86_64-pc-windows-gnu
```

可执行文件位于 `target\x86_64-pc-windows-gnu\release\batten.exe`。构建 NSIS 安装包前，可运行 `./scripts/install-nsis.ps1` 准备 NSIS。

```powershell
./scripts/build-installer.ps1
```

安装包将生成到 `dist\Batten-x64-setup.exe`。

## 版本与许可

「设置 → 更新」默认从本仓库的 GitHub Releases 检查稳定版。

发布时同步递增 `Cargo.toml` 与 `Cargo.lock` 中的项目版本，在 [CHANGELOG.md](CHANGELOG.md) 中填写对应的 `## [v0.0.x]` 说明。推送匹配的版本标签后，GitHub Actions 在 Windows 上测试和构建，并将可执行文件、校验值与变更说明上传至发布页。

[Actions](https://github.com/v-hiker/FluentBar/actions) · [问题反馈](https://github.com/v-hiker/FluentBar/issues) · [MIT 许可证](LICENSE)
