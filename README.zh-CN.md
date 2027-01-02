<p align="center"><img src="src/logo.png" alt="ViceLauncher" width="128"></p>

<h1 align="center">ViceLauncher</h1>

<p align="center">
  <strong>用 Rust 打造的快速、稳定的 GTA PC 移植版启动器。</strong><br>
  找到适合你电脑的移植版，一键安装，即刻开玩。支持 Windows、macOS、Linux 和 Steam Deck。 还能在同一个窗口里加入联机服务器。
</p>

<p align="center">
  <a href="https://github.com/LuckyHead11/ViceLauncher/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/LuckyHead11/ViceLauncher?style=for-the-badge&label=download&color=7B5CFF"></a>
  <a href="#用-rust-打造"><img alt="Made in Rust" src="https://img.shields.io/badge/made%20in-Rust-CE422B?style=for-the-badge&logo=rust&logoColor=white"></a>
  <a href="https://luckyhead11.github.io/ViceLauncher/"><img alt="Launchers online" src="https://img.shields.io/endpoint?style=for-the-badge&url=https%3A%2F%2Fvice.kirbybirdies.com%2Fapi%2Fbadge.json"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/LuckyHead11/ViceLauncher?style=for-the-badge&color=E0A93B"></a>
</p>

<p align="center">
  <a href="#安装">安装</a> &middot;
  <a href="#联机游玩">联机</a> &middot;
  <a href="#用-rust-打造">Rust</a> &middot;
  <a href="#功能">功能</a> &middot;
  <a href="#内置移植版">移植版</a> &middot;
  <a href="#vice-board">Vice Board</a> &middot;
  <a href="#安全与隐私">隐私</a> &middot;
  <a href="#疑难解答">帮助</a>
</p>

<p align="center"><a href="README.md">English</a> &middot; <a href="README.de.md">Deutsch</a> &middot; <a href="README.es.md">Español</a> &middot; <a href="README.fr.md">Français</a> &middot; <a href="README.pt.md">Português</a> &middot; <a href="README.ru.md">Русский</a> &middot; <strong>简体中文</strong></p>

<p align="center"><img src="screenshots/play.png" alt="Play 标签页，显示推荐的移植版、已安装的移植版和 Vice Board" width="900"></p>

> [!IMPORTANT]
> ViceLauncher 不附带任何游戏文件。每个移植版都使用你已拥有的游戏副本运行，通过链接接入移植版的文件夹，
> 而不是复制。

> [!NOTE]
> 从 3.0.7 版起，可在首个设置页面或 Settings 的 Appearance 中将启动器切换为简体中文。更早版本仅有英文，因此下文中的按钮和页面名称保留英文。如有出入，以[英文版](README.md)为准。

## 联机游玩

**内置多人联机。** **联机**标签页把 FasterMP、VI:MP、AmericasM 和 LeonidaMP 的全部服务器列在一起，在线人数来自 [PortWatch](https://portwatch-vi.xyz/servers/)。选一个，点**加入**。

- **自动安装。** 启动器从模组作者的网站下载联机模组，装进你的移植版，设置玩家名称并带你进入服务器（Windows）。
- **移植版由你选**，每个模组单独设置，只列出该模组能运行的移植版。
- **找到你的服务器。** 可搜索，按模组、类型和语言筛选，收藏的服务器置顶。
- **单机游戏不受影响。** 联机结束后，FasterMP、VI:MP 和 LeonidaMP 会从移植版中移除。

联机模组由他人制作。在 Linux 和 macOS 上可以浏览列表并复制服务器名称或地址。

## 用 Rust 打造

为了速度和稳定性，ViceLauncher 3 使用 [Rust](https://www.rust-lang.org) 从零重写。

- **快速。** 它是由显卡绘制界面的原生程序，内部没有浏览器，运行前也无需安装其他软件。
- **稳定。** Rust 在程序构建之前就能排除多种内存错误。下载、安装和检查都在后台进行，窗口始终保持响应。
- **处处一致。** Windows、macOS、Linux 和 Steam Deck 使用同一套代码构建的同一个程序，界面相同。测试会在
  这三个系统上运行。

## 概览

| | |
| --- | --- |
| **内置联机** | FasterMP、VI:MP、AmericasM 和 LeonidaMP 的服务器列在一起。“加入”会安装模组并带你进入（Windows）。 |
| **用 Rust 打造** | 一个快速的原生程序，适用于 Windows、macOS、Linux 和 Steam Deck。 |
| **针对你的电脑评分** | 查看每个移植版与你的显卡、处理器和内存的匹配程度。 |
| **画面预设** | 一个滑块，从 Ultra FPS 到 Ultra Quality，适用于所有带画面选项的移植版。 |
| **页面由你布置** | 用可以拖动和调整大小的真实面板布置 Play 和每个移植版的页面。 |
| **自动找到最佳设置** | 在城市中进行短暂的测试飞行，为你的电脑选出画面预设。 |
| **手柄** | 支持 PlayStation 4 和 5、Xbox、Switch、Steam、8BitDo 及大多数其他手柄，可重新映射按键，并支持体感和鼠标控制。 |
| **模组** | PortWatch 上的所有模组（不含其他启动器），并显示测试者在你的移植版上的结果。 |
| **存档** | 每次启动前自动备份，所有移植版可共用一个存档，并显示剧情进度。 |
| **游玩报告** | 每次游玩的帧率、最低帧率、内存和图表。 |
| **病毒检查** | 移植版和模组在安装前都会接受检查：Windows 上使用 Microsoft Defender，Linux 上使用 ClamAV（如已安装）。 |

## 功能

### 移植版

<img src="screenshots/port.png" alt="打开了某个移植版页面的 Ports 标签页" width="100%">

- **随项目变化的列表。** 显示 [PortWatch](https://portwatch-vi.xyz) 的前十名以及[另外几个](#内置移植版)。
  你安装过的移植版会一直保留在列表中，出现新的移植版时，角落里的卡片会通知你。
- **针对你的电脑评分。** 在能运行的移植版中，金色边框会标出完成度最高的那一个。
- **其他人的表现。** 当使用相同显卡的玩家提交了足够多的报告后，移植版页面会显示他们的典型帧率，以及该移植版的
  所有评测。
- **一键安装。** 游戏通过链接接入移植版的文件夹，因此移植版只占用自身文件的空间。larp-more-better 是例外：
  它会准备自己的副本，约 65 GB。
- **连续安装多个，** 并可暂停或跳过其中任何一个。
- **选择版本。** 使用最新发布，或固定在旧版本。
- **已移除移植版的副本。** 当 GitHub 上不再提供某个移植版时，启动器会在 GTA HUB 上寻找副本。这些副本没有
  校验和。你可以在 **Settings, Updates** 中关闭此功能。
- **通俗易懂的错误说明。** 安装失败或崩溃时会显示专门的页面，并给出可以尝试的办法。
- **你自己的移植版。** 为列表中没有的移植版添加运行器。
- **检查你的电脑。** 显示哪些问题会让移植版无法运行或变慢，以及如何解决。
- **自己布置页面。** 点击 Play 或已安装移植版页面上的齿轮，即可拖动真实面板、调整大小并预览。布局可以保存，每个移植版都可以有自己的布局。
- **更新出问题时可退回。** 更新前的版本会保留。按一下即可恢复，你的存档不受影响。
- **已被下架的移植版。** 它们会在列表中保留一周，也可以一直保留。有一项设置可以列出全部。

### 选项

<img src="screenshots/options.png" alt="移植版的选项和画面预设滑块" width="100%">

- **五个预设：** Ultra FPS、FPS、Balanced、Quality 和 Ultra Quality。
- **针对你的显卡的建议，** 一键即可采用。
- **每个选项都用通俗的语言说明，** 内容来自移植版自己的文档，分组显示并可搜索。
- **找到我的最佳设置。** 选择想要的帧率，最多三次短暂的测试飞行就能找到能保持该帧率的最佳预设。仅限 Windows，由 [VIrage](https://github.com/VIrage-bench/VIrage) 提供。
- **配置代码。** 用一段短代码把某个移植版的选项和模组发给朋友。对方在使用前会看到所有更改。

### 输入

<table>
  <tr>
    <td width="50%"><img src="screenshots/input.png" alt="手柄的实时视图"></td>
    <td width="50%"><img src="screenshots/tilt.png" alt="使用 3D 手柄的体感控制"></td>
  </tr>
  <tr>
    <td align="center"><sub>实时视图显示你按下的按键，以及游戏收到的输入。</sub></td>
    <td align="center"><sub>体感控制会跟随你手中的手柄转动。</sub></td>
  </tr>
</table>

- **支持 PlayStation 4 和 5、Xbox、Switch 1 和 2、两代 Steam 手柄、8BitDo 及大多数其他手柄。** 两只 Joy-Con
  可作为一个手柄使用。
- **你的布局。** 更改任意按键，调整摇杆和扳机，并全部保存在配置文件中。
- **鼠标和体感。** 用摇杆或倾斜手柄来移动鼠标，也可通过倾斜来转向或环视。Xbox 手柄没有运动传感器，因此无法使用
  体感。
- **返回启动器。** 按住 HOME、Xbox 或 PS 键 5 秒，可从游戏返回启动器，再次按住即可回到游戏。
- **启动器本身** 也可以用手柄操作：A 选择，B 返回，LB 和 RB 切换标签页。

#### 键盘和鼠标

你不需要添加任何东西：移植版自带键盘和鼠标模式，按键会模拟手柄。如果想要真正的 PC 操作方式，可以使用下面两个
附加组件。**只使用其中一个，不要同时使用。**

| | TrueKeys | JF PC Native Controls |
| --- | --- | --- |
| **获取位置** | **Input, Setup** | **Mods** |
| **安装范围** | 安装到你的游戏，下列移植版共用 | 每次安装到一个移植版 |
| **适用于** | VODKA、Vodka Continued、Tequila、victory-bogdy、Suspect 和 PengVIn | VODKA、Larpcity、larp-more-better、victory-bogdy 和 Darner |
| **更改按键** | 在它自己的程序中 | 在游戏中按 F2 |

- **不确定用哪个？** 先使用移植版自带的模式。如果想要真正的 PC 操作方式，且你的移植版在 TrueKeys 一栏中，就用
  TrueKeys；larp-more-better、Larpcity 和 Darner 则使用 JF PC Native Controls。
- **两个都添加了？** JF PC Native Controls 启用期间，ViceLauncher 不会在该移植版中使用 TrueKeys。
- **Tequila 的 Native 引擎** 不支持 TrueKeys，它的普通引擎支持。

### 模组

<img src="screenshots/mods.png" alt="Mods 标签页" width="100%">

- **PortWatch 上的所有模组，** 不含其中列出的其他启动器，并显示测试者在各移植版上的结果。如果某个模组尚未确认
  适用于你的移植版，启动器会在添加前提醒你。少数模组无法代为安装，并会说明原因。
- **已安装的模组。** 按移植版查看、启用或停用、更新或移除，还可以一键添加你在其他移植版上使用的模组。
- **模组组合。** 为移植版保存命名的模组组合，并在它们之间切换。
- **不使用模组。** 可以单次启动不带模组的移植版。如果崩溃由某个模组引起，崩溃报告会指出它的名称。
- **你自己的文件。** 从文件添加模组，之后可以干净地移除。
- **这些模组好用吗？** 使用模组游玩后，说说它是否有效。每个模组都会显示其他玩家在各移植版上的反馈。
- **Native 或经典。** 指定模组适用于 Tequila、Suspect 或 Vodka Continued 的哪个版本。玩另一个版本时它会等待。

### 存档

- **每个移植版都有存档管理器。** 为存档命名保存，然后恢复、导出或删除。
- **自动备份，** 在每次启动和每次更新之前进行。
- **存档同步。** 在所有移植版中使用同一个存档。各移植版自己的存档会先行备份。
- **剧情进度，** 直接从存档中读取。

### 统计

<table>
  <tr>
    <td width="50%"><img src="screenshots/session.png" alt="一次游玩的报告"></td>
    <td width="50%"><img src="screenshots/stats.png" alt="Statistics 页面"></td>
  </tr>
  <tr>
    <td align="center"><sub>一次游玩，以及从头到尾的帧率。</sub></td>
    <td align="center"><sub>各移植版所有游玩记录的汇总。</sub></td>
  </tr>
</table>

- **每次游玩都有报告：** 平均值、中位数、1% 和 5% low、帧率图表、CPU、内存和显存，以及截图。每个移植版保留最近
  20 份。
- **不计入启动阶段，** 默认 10 分钟，可以更改，这样加载和着色器构建就不会影响移植版的成绩。
- **实时控制台** 会在移植版运行时显示其输出、帧率和内存。
- **是否共享由你决定。** 只有当你点击 **Share** 时，报告才会离开你的电脑，最多附带五张由你勾选的截图。
- **每个移植版都有帧率，** 包括自身不显示帧率的移植版。真实帧和生成帧以两条线显示在同一张图表中。支持 Windows 和 Linux。

### 外观

<table>
  <tr>
    <td width="50%"><img src="screenshots/themes.png" alt="一张图中的五个主题：Light、Nord、Gruvbox Dark、Dracula 和 Tokyo Night"></td>
    <td width="50%"><img src="screenshots/setup.png" alt="设置向导的第一页"></td>
  </tr>
  <tr>
    <td align="center"><sub>Light、Nord、Gruvbox Dark、Dracula 和 Tokyo Night，14 种选择中的五种。</sub></td>
    <td align="center"><sub>简短的设置向导帮你快速上手。</sub></td>
  </tr>
</table>

- **14 种主题，** 以及减少动态效果、高对比度、粗体文字和便于色觉障碍者辨认的状态颜色。
- **Steam。** 将启动器或任何已安装的移植版添加到 Steam。
- **缓存。** 查看各移植版的着色器和下载内容占用多少空间，并可清除。
- **AI 工具。** Claude Code 和 OpenCode 可以通过本地 MCP 服务器控制启动器。该功能默认关闭，需在
  **Settings, Advanced** 中开启，并且只在本机响应。

## 内置移植版

ViceLauncher 知道如何安装、启动和设置以下移植版。启动器中的列表显示 PortWatch 的前十名，加上 Coroq、VODKA、
Vodka Continued 以及你安装过的所有移植版，因此会有变化。最新的评分和评测请见
[Vice Board](https://luckyhead11.github.io/ViceLauncher/)。

| 移植版 | 显卡 | Linux | 简介 |
| --- | --- | --- | --- |
| AMER | NVIDIA、AMD | Proton | LarpCity 的分支，面向 6 或 8 GB 显存的显卡，并为不支持光线追踪的显卡提供单独构建。 |
| CNF 2.0 | NVIDIA?AMD | Proton | Larpcity ?????? D3D12 ????? FSR 4?DLSS?????????????? |
| Coroq | NVIDIA、AMD、Intel | Proton | 由 Kelvaroq 发展而来的移植版。ViceLauncher 会直接启动它的引擎。 |
| Darner | NVIDIA | Proton | VIctory 的 NVIDIA 构建的独立程序，F1 打开设置，F3 显示统计。 |
| Larpcity AMD | AMD | 不支持 | 带有 AMD 修复、FSR 帧生成和 Anti-Lag 2 的 Larpcity。 |
| larp-more-better | NVIDIA、AMD | Proton | 支持 DLSS、FSR 和 XeSS、帧生成、硬件配置，并带有 F10 菜单。 |
| PengVIn | AMD | 原生 | 仅限 Linux，面向 Radeon RDNA 2、3 和 4 显卡，从源代码构建。 |
| WingVIn | AMD | 不支持 | PengVIn 的 Windows 版本，支持开启 Resizable BAR 的 Radeon RX 6000、7000 和 9000 显卡。 |
| SHADDER | NVIDIA、AMD、Intel | Proton | 面向 6 GB 及以上显存的显卡，支持 DLSS、XeSS、FSR 和帧生成。 |
| Suspect | NVIDIA | Proton | VIctory 系列的移植版，下载包内含所有升频技术，F9 显示帧率，F10 打开设置。 |
| Tequila | NVIDIA | Proton | VODKA 系列的移植版，带有自己的启动器和均衡的着色器准备方式。 |
| Vice-Tay | NVIDIA | Proton | 在 RTX 4090 上调校的 VIctory 分支。 |
| VIctory lowmem | NVIDIA | Proton | 面向 6 GB 显存的显卡和 16 GB 内存。 |
| VIctory xmem | AMD | 原生 | 仅限 Linux，将游戏内存直接映射到显卡。 |
| VODKA | NVIDIA、AMD | Proton | Larpcity 的分支。**已停止维护**，0.9.2 是最后一个版本。 |
| Vodka Continued | NVIDIA、AMD | Proton | VODKA 的延续，主要修复内存和卡顿问题。 |

## 安装

从 [Releases](https://github.com/LuckyHead11/ViceLauncher/releases/latest) 下载最新版本。运行启动器无需安装其他
软件。移植版所需的工具会在安装该移植版时一并安装。

### Windows

需要 64 位的 Windows 10 22H2 或 Windows 11。

1. 运行 **ViceLauncher-Setup-\<version\>.exe**。它只为当前用户安装，因此不需要管理员权限。
2. 如果出现 SmartScreen，请选择 **更多信息**，然后选择 **仍要运行**。安装程序没有代码签名。

不想使用安装程序？将 **ViceLauncher-\<version\>-portable-win-x64.zip** 解压到任意位置，然后运行
`ViceLauncher.exe`。请保留旁边的文件和文件夹。设置仍会保存在你的用户文件夹中；如果想把设置也保存在程序旁边，请在
程序旁放一个名为 `portable.txt` 的空文件。

### macOS

需要配备 Apple 芯片（M1 或更新）的 Mac，以及 macOS 15 或更新版本。

1. 解压 **ViceLauncher-\<version\>-macos-arm64.zip**，将 **ViceLauncher** 移到 **应用程序** 文件夹并打开。
2. macOS 会提示无法检查该应用，因为它没有使用 Apple 开发者账号签名。关闭提示，打开 **系统设置、隐私与安全性**，然后点击 **仍要打开**。

以下移植版可在 Mac 上运行：

| 移植版 | 需要 |
| --- | --- |
| WinMac | 任意 Apple 芯片、Rosetta 和 Apple 的 Game Porting Toolkit |
| BareMetalVI | 任意 Apple 芯片，无需安装其他软件 |
| larp-macos | M3 或更新、macOS 27、24 GB 内存和 CrossOver Preview |

帧率测量和**找到我的最佳设置**目前还不能在 Mac 上使用。

### Linux

需要 64 位系统，例如 Ubuntu 24.04、Debian 13、Fedora 40 或更新版本，以及支持 Vulkan 的显卡驱动。Windows 移植版
还需要 Steam 和一个 Proton 版本。

**AppImage**，可自行更新：

```sh
chmod +x ViceLauncher-<version>-linux-x86_64.AppImage
./ViceLauncher-<version>-linux-x86_64.AppImage
```

<details>
<summary><strong>Debian、Ubuntu、Mint、Fedora，或无 root 权限</strong></summary>

**Debian、Ubuntu、Mint：**

```sh
sudo apt install ./ViceLauncher-<version>-linux-x86_64.deb
```

**Fedora：**

```sh
sudo dnf install ./ViceLauncher-<version>-linux-x86_64.rpm
```

**Tarball 或 zip**，仅为当前用户安装，无需 root：

```sh
tar -xzf ViceLauncher-<version>-linux-x86_64.tar.gz
cd ViceLauncher-<version>-linux-x86_64
./install-linux.sh
```

</details>

手柄可能需要授权一次。**Input** 标签页中的 **Setup** 页面会为你完成，并要求输入密码。

### Steam Deck

在桌面模式下使用 AppImage，然后在 **Settings, General** 中点击 **Add ViceLauncher to Steam**。从游戏模式启动时，
启动器会全屏显示，文字和按钮也会更大。每个已安装的移植版同样可以添加到 Steam。请不要为这些条目开启 Steam 的
**强制使用特定 Steam Play 兼容性工具**，因为启动器会自行运行 Proton。

### 首次运行

简短的设置向导会让你选择两个文件夹和几个选项：

1. **你的游戏文件夹**，即包含 `game_scarlett_master.exe` 的文件夹。
2. **存放移植版的文件夹**，须与游戏位于同一磁盘。游戏无法链接到其他磁盘。

然后选择一个移植版，点击 **Install**，再点击 **Play**。移植版首次启动时需要构建着色器，可能会花一些时间。

## 更新

- **移植版** 有更新时会显示更新按钮和发布说明。**Settings, Updates** 可以按计划检查并为你更新。
- **在 Windows 上安装的启动器、便携版 zip、Mac 应用、AppImage 和 tarball** 会自行更新，完成后启动新版本。重大更新会用整页介绍更改内容，错误修复
  更新则使用小窗口。
- **`.deb` 和 `.rpm` 软件包** 不会自动更新。请下载新软件包并以同样的方式安装。

从 2.6 或更早版本升级？设置、移植版和存档仍从原来的文件夹读取。

## Vice Board

[公开网站](https://luckyhead11.github.io/ViceLauncher/)无需安装任何软件即可使用。它会显示谁在游玩、各移植版的完成进度、
评测、硬件，以及大家选择共享的游玩报告。每个移植版都有自己的页面。

是否共享统计数据和评测由你决定。[具体会发送哪些数据](https://luckyhead11.github.io/ViceLauncher/privacy.html)（英文）
列出了每个字段。你可以在 **Settings, General** 中更改选择。

## 安全与隐私

- **用一次 ping 统计启动器数量。** 首次启动时，在你做出任何共享选择之前，它会向 Vice Board 发送一个随机编号、启动器
  版本，以及运行的是 Windows、macOS 还是 Linux。
- **其他一切由你决定。** 开启共享后，还会发送你的硬件信息、所玩的移植版、运行情况，以及启用了哪些列表中的模组。你的
  姓名、账号、游戏文件夹、存档和日志绝不会被发送。
- **启动器只读取你的游戏文件夹。** 移植版得到的是指向它的链接。如果移植版通过链接修改了游戏文件，启动器无法阻止，但会在
  移植版关闭时检查并告诉你。
- **其他连接** 包括 PortWatch、GitHub 和其他托管移植版的网站，以及构建移植版所需的工具。
- **崩溃报告** 会在浏览器中打开，你可以在发送前阅读和修改。
- **每个移植版和模组在解压前都会进行病毒检查，** Windows 上使用 Microsoft Defender，Linux 上使用 ClamAV（如已安装）。
  从源代码构建的移植版会在构建前检查。移植版页面会显示结果，可在 **Settings, Updates** 中关闭此功能。
- **联机标签页**从 PortWatch 读取服务器列表。加入时从作者网站下载联机模组，并与其公布的校验值比对；AmericasM 未公布。

## 疑难解答

- **键盘在移植版中没有反应。** 如果你同时添加了两个键盘附加组件，请移除其中一个，参见[键盘和鼠标](#键盘和鼠标)。
- **点击 Play 后没有反应。** 在 **Settings, General** 中检查游戏文件夹，然后从移植版的 **Tools** 中打开最新日志。
- **存档管理器显示了错误的文件夹。** 使用其中的 **Change folder**。
- **游玩记录没有帧率。** 该移植版不输出帧率，启动器也未能测量。报告会保留其他所有内容。
- **Linux 上的游玩记录没有截图。** 请安装 `grim`、`spectacle`、`scrot` 或 ImageMagick。
- **启动器找不到 Proton。** 安装 Steam 和一个 Proton 版本，然后重启启动器。
- **其他问题？** [提交 issue](https://github.com/LuckyHead11/ViceLauncher/issues) 并附上日志。

## 高级用户

<details>
<summary><strong>文件保存位置</strong></summary>

| 内容 | Windows | Linux |
| --- | --- | --- |
| 设置和日志 | `%LOCALAPPDATA%\ViceLauncher` | `~/.local/share/ViceLauncher` |
| 命名存档和备份 | 该文件夹中的 `saves` | 相同 |
| 游玩报告 | 该文件夹中的 `sessions` | 相同 |
| 移植版 | 你选择的文件夹 | 相同 |

在 Mac 上，设置和日志位于 `~/Library/Application Support/ViceLauncher`，其余相同。

卸载启动器会保留这些文件夹。如需彻底清除，请自行删除。

</details>

<details>
<summary><strong>命令行</strong></summary>

已安装的程序也可以在没有窗口的情况下使用：

```sh
vicelauncher --list            # 移植版列表及安装情况
vicelauncher --install <id>    # 安装移植版
vicelauncher --update <id>     # 更新已安装的移植版
vicelauncher --run <id>        # 启动移植版并等待其关闭
vicelauncher --shortcut <id>   # 在桌面创建快捷方式
vicelauncher --help            # 其他命令
```

</details>

<details>
<summary><strong>从源代码构建</strong></summary>

整个启动器都在 `rust/` 中。需要 Rust 1.100.1，`rust/rust-toolchain.toml` 会自动为你选择。

```sh
cd rust
cargo run -p vicelauncher                 # 构建并启动
cargo test --workspace                    # 测试
cargo run -p vicelauncher -- --selftest   # 自检
```

在 Ubuntu 上，请先安装：

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1 libdbus-1-dev
```

要制作 Linux 软件包，请在 `rust` 中运行 `cargo build --release --locked -p vicelauncher`，然后在主文件夹中运行
`./scripts/build-linux.sh --fetch-appimagetool`。生成的文件位于 `dist/`。

旧的 C# 和 Python 启动器仍保留在 `src/` 和 `linux/` 中，但不再更新。

</details>

## 翻译

本页面、启动器和 Vice Board 都可以翻译。[了解如何参与](Languages/README.md)（英文）。

## 星标历史

<a href="https://www.star-history.com/?repos=luckyhead11%2Fvicelauncher&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=light&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&legend=top-left" />
 </picture>
</a>

<p align="center">如果 ViceLauncher 对你有帮助，<a href="https://github.com/LuckyHead11/ViceLauncher/stargazers">点一颗星</a>能让更多人发现它。</p>

portwatch-verify-emtqhh5xow8j
