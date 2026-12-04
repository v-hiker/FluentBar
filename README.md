# Batten

Batten 是面向 Windows 11 的任务栏替代应用，提供应用切换、系统托盘、状态区和配套面板，可按显示器配置任务栏布局与组件。项目使用 Rust 开发，界面由 Windows 原生 Direct2D / DirectComposition / WinRT Composition 硬件加速渲染。

## 下载和运行

在 [GitHub Releases](https://github.com/v-hiker/FluentBar/releases) 选择 Windows 11 x64 的发布版本（自 0.0.6 起，产品名由 FluentBar 统一为 **Batten**）。

| 版本 | 文件 | 特点 |
| --- | --- | --- |
| **安装版（推荐）** | `Batten-x64-setup.exe` | 默认安装至 `C:\Program Files\Batten`，从旧版升级时沿用原安装目录。支持开始菜单快捷方式、应用内升级和系统卸载，卸载时自动恢复 Windows 任务栏。 |
| **便携版** | `Batten.exe` | 单文件静态链接运行。在用户可写目录中启用开机自启时，以标准用户权限启动。 |

- [下载校验汇总 SHA256SUMS.txt](https://github.com/v-hiker/FluentBar/releases/latest/download/SHA256SUMS.txt)
- [所有版本与更新说明](https://github.com/v-hiker/FluentBar/releases)

首次运行默认接管任务栏。右键点击托盘中的 Batten 图标或任务栏空白处，即可打开「Batten 设置」。正常启动时可能触发 Windows 管理员权限确认（用于标准系统窗口管控），也可通过命令行以标准用户权限启动。

使用便携版时，可直接双击下载好的新版 `Batten.exe`。程序会自动比对版本，替换正在运行的旧副本并重启。通过应用内下载的更新会自动核对 SHA-256 校验值；手动下载的文件可使用同一版本发布页提供的 `SHA256SUMS.txt` 进行校验。

## 界面截图

**任务栏预览与外观设置**

![Batten 外观设置，包含任务栏应用区与状态区预览](docs/screenshots/taskbar-settings.png)

**快捷设置**

<img src="docs/screenshots/quick-settings.png" alt="Batten 快捷设置，包含媒体播放、网络、蓝牙、投影和音量" width="400">

上述截图由项目的 Windows 离屏渲染测试使用演示数据生成。

## 主要功能

- **应用区**　显示 Windows 固定应用与运行中的窗口，支持任务栏内拖拽排序、实时窗口缩略图预览以及自定义缩略图悬停延迟与瞄准走廊。
- **托盘与状态区**　完整接管应用托盘图标、网络、音量、电池、输入法与时钟，支持图标在主任务栏与折叠托盘之间自由拖拽排序。
- **系统面板**　提供重构后的开始菜单（支持原生中文输入法搜索框、Windows 原生固定项同步、字母索引轨道与直接卸载）、快速搜索、多屏任务视图、通知中心和日历；快捷设置支持 Wi-Fi 内联输入密码、蓝牙、音量、屏幕/DDC 亮度、投影与兼容媒体会话控制。
- **材质与动效**　基于共享线程级 WinRT Composition 会话提供 Liquid Glass、Acrylic、Mica、纯色等多种材质及前景亮度自适应，支持多显示器独立策略、顶部或底部布局、悬浮 Dock、窗口最小化/还原形变过渡以及物理弹簧动效。
- **系统监控与扩展**　内置免驱动 CPU、GPU、内存、磁盘、网络、电池与运行时长监控面板，支持接管兼容的第三方任务栏组件（例如兼容的 Argus 监视窗口保留原有读数、配色与交互，具体挂载受组件权限与 DPI 模式影响）。

### 布局预设、键盘导航与组件管理

- **布局预设**：在设置的「多显示器」页点击「管理预设」，可为当前任务栏配置命名保存；支持手动一键切换，或绑定到当前显示器组合并在启动/插拔屏幕时自动切换。导出的 TOML 文件可在其他设备导入（屏幕绑定仅保存在本机）。
- **键盘导航**：接管任务栏时按 `Win+T` 从左侧进入焦点，按 `Win+Shift+T` 从右侧进入；使用 `Tab`、`Shift+Tab` 或方向键切换控件，`Enter` 或空格触发，`Esc` 返回上一窗口。
- **设置页辅助功能**：在设置窗口按 `F6` 切换左侧栏与正文，按 `Page Up` / `Page Down` 翻页；聚焦快捷设置的音量/亮度滑块时可用方向键调节数值，Windows 辅助技术可完整读取控件名称、开关与数值。
- **组件管理**：在设置的「托盘」页点击「管理组件」，可查看各兼容第三方组件所在显示器、托管状态与接管开关。预设与组件管理页均沿用设置窗口主题与缩放，点击页首面包屑或按 `Esc` 返回上级。

## 恢复 Windows 任务栏

右键点击托盘中的 Batten 图标或任务栏空白处，选择「退出 Batten / 恢复原生栏并退出」即可恢复原生任务栏。若界面无响应，可在可执行文件所在目录通过 PowerShell 执行：

```powershell
.\Batten.exe --restore
```

| 参数 | 用途 |
| --- | --- |
| `--keep-native` | 保留 Windows 原生任务栏，并排预览 Batten |
| `--replace-native` | 以默认的任务栏接管模式启动 |
| `--standard-user` | 以标准用户权限启动 |
| `--self-test` | 运行本机图形与系统兼容性自检 |

安装版与便携版共用同一套配置。新用户的配置文件位于 `%APPDATA%\Batten\config.toml`；保留原有 FluentBar 数据目录的用户会继续沿用原目录中的配置、备份与通知历史（两个目录同时存在时优先使用 Batten 目录）。

## 从源码构建

在 Windows x64 上安装 Rust stable 工具链（`x86_64-pc-windows-gnu`）与 MinGW-w64（确保 `gcc.exe` 与 `windres.exe` 在 `PATH` 中），并在仓库根目录执行：

```powershell
rustup target add x86_64-pc-windows-gnu
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --locked --release --target x86_64-pc-windows-gnu
cargo test --locked --target x86_64-pc-windows-gnu -- --test-threads=1
```

编译生成的独立静态链接可执行文件位于 `target\x86_64-pc-windows-gnu\release\batten.exe`。构建 NSIS 安装包前，可先运行 `./scripts/install-nsis.ps1` 准备 NSIS 工具：

```powershell
./scripts/build-installer.ps1
```

安装包将输出到 `dist\Batten-x64-setup.exe`。

## 版本与许可

「设置 → 更新」默认检查本仓库 GitHub Releases 的最新稳定版本。

发布新版本时同步更新 `Cargo.toml` 与 `Cargo.lock` 中的版本号，并在 [更新日志](CHANGELOG.md) 填写对应的 `## [v0.0.x]` 中文说明。推送匹配的版本标签后，GitHub Actions 会自动在 Windows 环境完成测试、静态编译、安装冒烟验证，并将可执行文件、SHA-256 校验值与更新说明上传至发布页。

[构建状态](https://github.com/v-hiker/FluentBar/actions) · [问题反馈](https://github.com/v-hiker/FluentBar/issues) · [MIT 许可证](LICENSE)
