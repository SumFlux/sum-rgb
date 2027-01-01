# sum-rgb

Windows x64 静态灯效工具，提供单次执行的 CLI 和原生 Win32 托盘。主板、风扇和显卡默认暖白，内存默认常灭。控制器保持灯效，托盘在消息队列中等待操作。 [English](#english)

## 安装与首次运行

1. 按下方步骤编译，复制 `sum-rgb.exe` 到固定目录。只需一个应用程序文件。控制内存另需安装 x64 PawnIO 和独立的签名模块。
2. 在 Windows 安装 [PawnIO](https://pawnio.eu/)，确认 `%ProgramFiles%\PawnIO\PawnIOLib.dll` 存在。用仓库脚本下载官方模块到 exe 旁，脚本会验证 0.2.12 发布包的 SHA-256。只用主板时可跳过这一步，首次运行前在配置里写 `ram_addresses = []` 和 `gpu = false`。
3. 退出其他控制相同设备的灯效软件。在具有 PawnIO 访问权限的 PowerShell 中运行 `probe`，检查设备列表后运行 `on`。启用内存控制时，普通权限启动托盘会请求 Windows 管理员授权。CLI 请用管理员 PowerShell 执行。

~~~powershell
.\scripts\fetch-pawnio-module.ps1 -Destination '.\dist'
.\dist\sum-rgb.exe probe
.\dist\sum-rgb.exe on
.\dist\sum-rgb.exe tray
~~~

## 命令和托盘

在程序目录中执行下表命令。PowerShell 里的 `#RRGGBB` 需要引号。

| 命令 | 行为 |
| --- | --- |
| `.\sum-rgb.exe probe` | 查询显示路径、主板通道、显卡身份与内存模式，将新设备和默认色补入配置，保留当前灯效 |
| `.\sum-rgb.exe status` | 读取配置中的总开关和目标颜色，离线可用 |
| `.\sum-rgb.exe off` | 全部写黑并保留各自开灯颜色 |
| `.\sum-rgb.exe on` | 恢复每个设备的固定色，黑色设备继续熄灭 |
| `.\sum-rgb.exe toggle` | 以配置中的总开关为准切换 |
| `.\sum-rgb.exe set mb.argb2 '#A8D8FF'` | 只修改第二路 ARGB，关灯期间改色要等到开灯才显示 |
| `.\sum-rgb.exe set ram.0x71 '#000000'` | 让一条内存常灭 |
| `.\sum-rgb.exe set all warm-white` | 将所有已识别部件的开灯颜色统一为暖白，包括内存 |
| `.\sum-rgb.exe apply` | 按配置重新应用当前开关和颜色，适用于手动改文件或睡眠唤醒后 |
| `.\sum-rgb.exe tray` | 启动托盘并按随屏设置初始化灯光，双击 exe 效果相同 |

`set` 支持 `probe` 输出的具体 ID，也支持 `all`（全部）、`mb`（主板全部）、`argb`（全部 ARGB）、`ram`（全部内存）。颜色支持 `#RRGGBB`、`R,G,B`、`off`、`warm-white`、`ice-blue` 等。单次命令执行完即退出，适用于计划任务和远程调用。

左键单击 RGB 图标或按 `Ctrl+Alt+L` 切换。右键可开关、统一或逐个选色、设常灭、查看自启方法或退出。选色器使用 Windows 原生 `ChooseColorW`。退出托盘后控制器继续保持当前状态。若需开机自启，在任务计划程序中创建“登录时”任务，使用 exe 的绝对路径，参数 `tray`，勾选“仅当用户登录时运行”，按 PawnIO 需要选择最高权限。先关闭其他灯效管理器的自启。

## 随屏幕自动开关

托盘右键菜单中的“随屏幕自动开关”对应 `follow_display`，旧配置默认开启。启动或重新勾选时，只有 Windows 报告亮屏且至少一台物理显示器处于活动状态才会开灯。无屏、仅有虚拟屏或系统息屏时写入全黑。变暗过渡保持原状态。关灯等待约 1.5 秒，开灯约 0.4 秒，合并切分辨率等操作产生的连续通知。

开关灯会同步 `on`、托盘图标（彩色开、灰色关）和菜单。开灯恢复各部件配色，`#000000` 继续熄灭。手动切换保持到下次屏幕亮灭，取消勾选后可完全手动控制。直接编辑 `follow_display` 后重启托盘。

在交互桌面运行 `probe` 查看当前会话的每条活动路径。`physical` 表示 PCI 显卡上的可用物理接口（如 DP、HDMI、内屏）。`virtual/ignored` 包括 UU 远程等间接显示、无线投屏、虚拟适配器，以及系统强制保留但显示器设备已消失的路径。EDID 可能来自缓存或虚拟屏，仅供诊断。若显示器按键关机后仍向 Windows 报告正常连接，且系统电源状态也没变，托盘无法感知这次关机。

## 配置和设备范围

配置位于 `%APPDATA%\sum-rgb\config.toml`，按 Windows 用户保存。文件可用 UTF-8 手动编辑。运行 `apply` 后更新灯效，修改热键后重启托盘。热键格式为 `Ctrl`、`Alt`、`Shift`、`Win` 中的一个或多个修饰键加单个英文字母或数字，空字符串禁用热键。正常写入会重新序列化 TOML，注释和格式会丢失，地址可能显示为十进制。

~~~toml
on = true
follow_display = true
hotkey = "Ctrl+Alt+L"
aura = true
ram_addresses = [0x71, 0x73]
gpu = true

[colors]
"mb.fixed1" = "#FFD6AA"
"mb.fixed2" = "#FFD6AA"
"mb.argb1" = "#FFD6AA"
"mb.argb2" = "#FFD6AA"
"mb.argb3" = "#FFD6AA"
"ram.0x71" = "#000000"
"ram.0x73" = "#000000"
gpu = "#FFD6AA"
~~~

- **主板**　ASUS Aura USB HID `0B05:19AF`，固件族 `AULA3-AR32-`。按控制器报告的顺序区分固定输出和 ARGB 接口，物理接线可逐路改色确认。以 Gen1 效果命令设置静态或关闭。`aura = false` 可禁用。
- **内存**　Intel i801 SMBus 上的 ENE `AUDA0-E6K5-0101`。只填写已知 ENE 地址，范围 `0x70` 至 `0x77`，用 `[]` 禁用。模块加载、读写和关闭全程持有 `Global\Access_SMBUS.HTP.Method` 与 `Global\Access_PCI`。校验签名、固件和灯数后，写易失颜色和模式，最后只执行 `0x80A0 = 0x01`，读回逐灯颜色和模式。不会触发 EEPROM 保存。
- **可选显卡**　七彩虹 RTX 4070，PCI `10DE:2786`、子系统 `7377:1561`。经 NVAPI 在 `0x61` 验证完整 `B00A` 或 `5501` 身份响应后，静态颜色使用 11 字节 V1 RGB 帧，关灯使用独立的 7 字节 V1 全黑命令，两者都带小端累加校验和。未检测到匹配显卡时，CLI 提示跳过，显式指定 `set gpu` 则返回非零。已匹配显卡的通信或写入失败时，命令返回非零并保留原配置。`gpu = false` 可交给其他软件管理。主板和显卡只能确认写入传输，实际颜色需肉眼核对。

主板或内存探测失败时，检查设备范围、权限、模块路径和其他软件占用。命令通过全局互斥锁串行化，在硬件操作之后替换配置文件。部分写入失败时，已完成的设备写入可能仍然有效，排除问题后用 `apply` 恢复已保存的状态。`status` 列出的历史颜色可能包括已移除的设备，当前可控范围以 `probe` 的硬件列表为准。

## English

sum-rgb is a native Windows x64 static lighting controller. Use the executable for one-shot commands or a Win32 notification icon. A short-lived process handles each tray action. The idle tray waits for messages with no refresh timer.

### Setup

Build using the commands below and place `sum-rgb.exe` in a permanent directory such as `dist`. ENE control also requires [PawnIO x64](https://pawnio.eu/) with `%ProgramFiles%\PawnIO\PawnIOLib.dll` and a signed `SmbusI801.bin` next to the executable. Run `.\scripts\fetch-pawnio-module.ps1 -Destination '.\dist'` from the repository. The installer script checks the upstream archive's SHA-256 and extracts only that module. For motherboard-only use, create the configuration above with `ram_addresses = []` and `gpu = false` before first use.

Close other applications controlling the same LEDs. Use an elevated PowerShell for PawnIO. With RAM control enabled, the tray requests elevation at launch if needed. Run `.\sum-rgb.exe probe` from the deployment directory to check the device list and populate missing colors without applying lighting. Run `on` to apply the colors or launch `tray` to initialize lighting and stay in the notification area. Double-clicking the executable also starts the tray.

### Usage

- `off` sends black while remembering colors. `on` restores them, including black for devices configured to stay dark. `toggle` switches the saved master state. `status` reads the saved state without opening hardware. `apply` reapplies that state after editing the file or resuming from sleep.
- `set mb.argb2 '#A8D8FF'` changes one header. `set ram.0x73 off` keeps one DIMM dark. `set all warm-white` overwrites every detected target, including RAM. Changes made while off become visible on the next `on`. Use an exact ID from `probe` or a group (`mb`, `argb`, `ram`, `all`). Quote hex colors in PowerShell. Decimal RGB triples and presets such as `ice-blue` are also accepted.
- Left-click the RGB icon or press `Ctrl+Alt+L` to toggle. Right-click for power, per-target and unified color pickers, permanent black, startup help and exit. The menu is in Chinese. For automatic startup, schedule the absolute executable path with argument `tray` at logon, only when the user is logged on, with highest privileges if needed. Disable competing RGB startup entries first.
- Edit `%APPDATA%\sum-rgb\config.toml` as UTF-8 using the example above. Use one or more of `Ctrl`, `Alt`, `Shift` and `Win` plus a letter or digit. An empty `hotkey` disables the shortcut. Restart the tray after changing it. Saving rewrites TOML formatting and comments, and may serialize addresses in decimal.

### Follow display

The tray menu item “随屏幕自动开关” toggles `follow_display` immediately. It defaults to `true` even in older configurations. Restart the tray after editing this setting by hand. At startup and when enabled, lighting requires both Windows display power and an active physical monitor. A headless or virtual-only session starts dark. Dimming retains the previous power state. Notifications are debounced for about 1.5 seconds before switching off and 0.4 seconds before switching on.

The tray updates `on`, its menu and icon (color for on, gray for off). It restores each saved color, including `#000000`. Manual changes last until the next screen transition. Uncheck the option for manual control.

Run `probe` on the interactive desktop to inspect active paths in that session. A `physical` path needs an available connector such as DP, HDMI or an internal panel on a PCI graphics adapter. `virtual/ignored` covers indirect displays such as remote desktop drivers, wireless displays, virtual adapters and forced paths with a missing monitor interface. Cached or emulated EDID alone cannot establish presence. A monitor power button is detectable only if Windows reports a power or connection change.

### Hardware and recovery

- ASUS Aura `0B05:19AF` with `AULA3-AR32-` firmware uses HID channel descriptors and Gen1 static/off reports. Test individual headers to map the reported slots to cables. Disable with `aura = false`.
- Intel i801 ENE DDR5 control supports `AUDA0-E6K5-0101`. Set `ram_addresses` only to known ENE addresses in `0x70` through `0x77` or use `[]` to disable. The application holds both global SMBus and PCI mutexes throughout each PawnIO session. It verifies identity and LED count, updates volatile colors and mode, issues only Apply (`0x80A0 = 0x01`), then verifies the registers. EEPROM save is never requested.
- Optional Colorful RTX 4070 support requires PCI `10DE:2786`, subsystem `7377:1561` and a complete `B00A` or `5501` NVAPI identity response at `0x61`. Static color uses an 11-byte V1 RGB frame, and turning off uses a separate 7-byte V1 black command. Both include a little-endian additive checksum. The CLI skips an absent GPU with a diagnostic unless explicitly targeted by `set gpu`. After a PCI match, communication or write failures return a nonzero exit code and keep the previous configuration. Disable with `gpu = false`. Check motherboard and GPU colors visually because these transports only confirm delivery to the driver.
- Commands serialize updates and replace the settings file after device writes. On a partial failure some hardware may already have changed. Check permissions, module location, enabled devices and competing software, then run `apply` to restore the saved state. Saved colors can outlive removed devices. Use the hardware section of `probe` for current availability.

## 构建与测试 / Build and test

在 Linux 或 WSL 安装 rustup 和 MinGW-w64 交叉编译器，仓库通过 `rust-toolchain.toml` 固定工具链。Linux or WSL builds require rustup and `x86_64-w64-mingw32-gcc` (Ubuntu package `gcc-mingw-w64-x86-64`). Run from the repository root.

~~~sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo build --locked --release --target x86_64-pc-windows-gnu
~~~

产物 / Output — `target/x86_64-pc-windows-gnu/release/sum-rgb.exe`. Use `cargo test --locked --target x86_64-pc-windows-gnu --no-run` and run the resulting test executable on Windows to include the Win32 shortcut tests.

## 协议参考与许可 / References and licensing

独立 Rust 实现采用 [MIT](LICENSE) 许可。Independent Rust implementation under MIT. Public protocol and module references follow their respective upstream licenses. No third-party driver or module binaries are bundled.

- OpenRGB — [ASUS Aura USB](https://github.com/CalcProgrammer1/OpenRGB/tree/master/Controllers/AsusAuraUSBController/AsusAuraUSBController), [ENE SMBus](https://github.com/CalcProgrammer1/OpenRGB/tree/master/Controllers/ENESMBusController), [Colorful GPU](https://github.com/CalcProgrammer1/OpenRGB/tree/master/Controllers/ColorfulGPUController), [NVAPI I²C](https://github.com/CalcProgrammer1/OpenRGB/blob/master/i2c_smbus/Windows/i2c_smbus_nvapi.cpp)
- PawnIO.Modules — [SmbusI801 source, LGPL-2.1-or-later](https://github.com/namazso/PawnIO.Modules/blob/0.2.12/SmbusI801.p), [signed release 0.2.12](https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.12)
