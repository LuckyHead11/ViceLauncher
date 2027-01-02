<p align="center"><img src="src/logo.png" alt="ViceLauncher" width="128"></p>

<h1 align="center">ViceLauncher</h1>

<p align="center">
  <strong>A fast, stable launcher for GTA PC ports, made in Rust.</strong><br>
  Find the port that fits your PC, install it with one press, and play. For Windows, macOS, Linux and the Steam Deck. Then join multiplayer servers from the same window.
</p>

<p align="center">
  <a href="https://github.com/LuckyHead11/ViceLauncher/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/LuckyHead11/ViceLauncher?style=for-the-badge&label=download&color=7B5CFF"></a>
  <a href="#made-in-rust"><img alt="Made in Rust" src="https://img.shields.io/badge/made%20in-Rust-CE422B?style=for-the-badge&logo=rust&logoColor=white"></a>
  <a href="https://luckyhead11.github.io/ViceLauncher/"><img alt="Launchers online" src="https://img.shields.io/endpoint?style=for-the-badge&url=https%3A%2F%2Fvice.kirbybirdies.com%2Fapi%2Fbadge.json"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/LuckyHead11/ViceLauncher?style=for-the-badge&color=E0A93B"></a>
</p>

<p align="center">
  <a href="#installation">Install</a> &middot;
  <a href="#play-online">Online</a> &middot;
  <a href="#made-in-rust">Rust</a> &middot;
  <a href="#features">Features</a> &middot;
  <a href="#built-in-ports">Ports</a> &middot;
  <a href="#the-vice-board">Vice Board</a> &middot;
  <a href="#security-and-privacy">Privacy</a> &middot;
  <a href="#troubleshooting">Help</a>
</p>

<p align="center"><strong>English</strong> &middot; <a href="README.de.md">Deutsch</a> &middot; <a href="README.es.md">Español</a> &middot; <a href="README.fr.md">Français</a> &middot; <a href="README.pt.md">Português</a> &middot; <a href="README.ru.md">Русский</a> &middot; <a href="README.zh-CN.md">简体中文</a></p>

<p align="center"><img src="screenshots/play.png" alt="The Play tab, with a recommended port, your installed ports and the Vice Board" width="900"></p>

> [!IMPORTANT]
> ViceLauncher ships no game files. Every port runs against the copy you already own, linked into the
> port's folder instead of copied.

## Play online

**Multiplayer is built in.** The **Online** tab puts every FasterMP, VI:MP, AmericasM and LeonidaMP server in one list, with live player counts from [PortWatch](https://portwatch-vi.xyz/servers/). Pick one and press **Join**.

- **It sets itself up.** The launcher downloads the multiplayer mod from its maker's own site, puts it into your port, sets your player name and takes you to the server (Windows).
- **You choose the port** for each mod. Only ports the mod runs in are offered.
- **Find your server.** Search, filter by mod, type and language, and keep favorites at the top.
- **Single player stays yours.** FasterMP, VI:MP and LeonidaMP are taken out of the port again after online play.

The multiplayer mods are made by others. On Linux and macOS you can browse the list and copy a server's name or address.

## Made in Rust

ViceLauncher 3 was written again from the ground up in [Rust](https://www.rust-lang.org), for speed and
stability.

- **Fast.** It is a native program, drawn by your graphics card. There is no browser inside it, and
  nothing else to install before it runs.
- **Stable.** Rust rules out many kinds of memory errors before the program is even built. Downloads,
  installs and checks run in the background, so the window keeps responding.
- **The same everywhere.** Windows, macOS, Linux and the Steam Deck get one program from one code
  base, with the same screens. Its tests run on all three systems.

## At a glance

| | |
| --- | --- |
| **Multiplayer built in** | FasterMP, VI:MP, AmericasM and LeonidaMP servers in one list. Join installs the mod and takes you there (Windows). |
| **Made in Rust** | One fast, native program for Windows, macOS, Linux and the Steam Deck. |
| **Ports rated for your PC** | See how well each one fits your graphics card, processor and memory. |
| **Graphics presets** | One slider from Ultra FPS to Ultra Quality, for every port with picture options. |
| **Pages your way** | Arrange Play and every port's page with real panels you drag and resize. |
| **Best settings, found for you** | Short test flights through the city pick the graphics preset for your PC. |
| **Controllers** | PlayStation 4 and 5, Xbox, Switch, Steam, 8BitDo and most others, with remapping, tilt and mouse control. |
| **Mods** | Every mod on PortWatch, without the other launchers, with what its testers found for your port. |
| **Saves** | Backups before each start, one save for all ports, and story progress. |
| **Session reports** | Frame rate, lows, memory and a chart for each time you play. |
| **Virus checks** | Ports and mods are checked before they are installed: with Microsoft Defender on Windows, or ClamAV on Linux if you have it. |

## Features

### Ports

<img src="screenshots/port.png" alt="The Ports tab with a port's page open" width="100%">

- **A list that changes with the projects.** It shows [PortWatch](https://portwatch-vi.xyz)'s top ten
  and a few [more](#built-in-ports). Ports you installed always stay in it, and a card in the corner
  tells you when a new one appears.
- **Rated for your PC.** A gold outline marks the port that is furthest along of those that run on it.
- **What others get.** A port's page shows the typical frame rate of players with your graphics card,
  once enough of them have reported it, and every review of that port.
- **One press to install.** The game is linked into the port's folder, so a port takes only the space
  of its own files. larp-more-better is the exception: it prepares its own copy, about 65 GB.
- **Install several in a row,** and pause or skip any of them.
- **Pick a version.** Stay on the latest release or pin an older one.
- **Copies of removed ports.** When GitHub no longer has a port, the launcher looks for a copy on GTA
  HUB. Those copies carry no checksum. You can turn this off in **Settings, Updates**.
- **Errors in plain words.** A failed install or a crash gets its own page with things to try.
- **Your own ports.** Add a runner for a port the list does not have.
- **A check of your PC.** It shows what would stop a port or slow it down, and how to fix it.
- **Pages you arrange yourself.** The cog on Play and on an installed port's page lets you drag, resize and
  preview the real panels. Layouts can be saved, and each port can have its own.
- **Go back after a bad update.** The version before an update is kept. One press brings it back, and your
  saves stay.
- **Ports that were taken down.** They stay in your list for a week, or for good if you want. A setting
  lists all of them.

### Options

<img src="screenshots/options.png" alt="The options of a port, with the graphics preset slider" width="100%">

- **Five presets:** Ultra FPS, FPS, Balanced, Quality and Ultra Quality.
- **Suggestions for your graphics card,** which you can take over with one press.
- **Every option in plain words,** from the port's own documentation, in groups you can search.
- **Find my best settings.** Pick the frame rate you want, and up to three short test flights find the best
  preset that holds it. On Windows, made by [VIrage](https://github.com/VIrage-bench/VIrage).
- **Setup codes.** Send your options and mods for a port to a friend as a short code. They see every change
  before they use it.

### Input

<table>
  <tr>
    <td width="50%"><img src="screenshots/input.png" alt="Live view of a controller"></td>
    <td width="50%"><img src="screenshots/tilt.png" alt="Tilt control with a 3D controller"></td>
  </tr>
  <tr>
    <td align="center"><sub>Live view shows what you press and what the game gets.</sub></td>
    <td align="center"><sub>Tilt control turns with the controller in your hands.</sub></td>
  </tr>
</table>

- **PlayStation 4 and 5, Xbox, Switch 1 and 2, both Steam Controllers, 8BitDo and most others.**
  Two Joy-Cons work as one controller.
- **Your layout.** Change any button, tune sticks and triggers, and keep it all in profiles.
- **Mouse and tilt.** Move the mouse with a stick or by tilting, and steer or look by tilting. Xbox
  controllers have no motion sensor, so tilting does not work on them.
- **Back to the launcher.** Hold HOME, Xbox or PS for 5 seconds to leave the game for the launcher, and
  again to go back.
- **The launcher itself** can be used with a controller: A selects, B goes back, and LB and RB switch
  tabs.

#### Keyboard and mouse

You do not have to add anything: ports have their own keyboard and mouse mode, where your keys act as a
controller. Two add-ons give you real PC controls instead. **Use one of them, not both.**

| | TrueKeys | JF PC Native Controls |
| --- | --- | --- |
| **Where to get it** | **Input, Setup** | **Mods** |
| **Installed for** | Your game, so all ports below share it | One port at a time |
| **Works with** | VODKA, Vodka Continued, Tequila, victory-bogdy, Suspect and PengVIn | VODKA, Larpcity, larp-more-better, victory-bogdy and Darner |
| **Change keys** | In its own program | F2 in the game |

- **Not sure?** Start with the port's own mode. If you want real PC controls, take TrueKeys when your port
  is in its column, and JF PC Native Controls for larp-more-better, Larpcity and Darner.
- **Both added?** While JF PC Native Controls is on, ViceLauncher keeps TrueKeys out of that port.
- **Tequila's Native engine** does not work with TrueKeys. Its normal engine does.

### Mods

<img src="screenshots/mods.png" alt="The Mods tab" width="100%">

- **Every mod on PortWatch,** without the other launchers it lists, with what its testers found for
  each port. The launcher warns you before it adds a mod that was not confirmed for yours. A few cannot
  be installed for you, and say why.
- **Installed mods.** See them per port, turn them on or off, update or remove them, and add a mod you
  use on another port with one press.
- **Sets.** Keep named sets of mods for a port and switch between them.
- **Without mods.** Start a port once without its mods. If a mod is behind a crash, the crash report
  names it.
- **Your own files.** Add a mod from a file, and remove it cleanly later.
- **Do these mods work?** After you played with a mod, say whether it worked. Every mod shows what other
  players said for each port.
- **Native or Classic.** Say which version of Tequila, Suspect or Vodka Continued a mod is for. It waits
  while you play the other one.

### Saves

- **A save manager for every port.** Keep saves under a name, then restore, export or delete them.
- **Automatic backups** before each start and before every update.
- **Save sync.** Use one save in all your ports. Each port's own save is backed up first.
- **Story progress,** read from the save itself.

### Stats

<table>
  <tr>
    <td width="50%"><img src="screenshots/session.png" alt="The report of one session"></td>
    <td width="50%"><img src="screenshots/stats.png" alt="The Statistics page"></td>
  </tr>
  <tr>
    <td align="center"><sub>One session, with its frame rate from start to end.</sub></td>
    <td align="center"><sub>All sessions together, for each port.</sub></td>
  </tr>
</table>

- **A report for every session:** average, median, 1% and 5% lows, a frame rate chart, CPU, memory and
  video memory, and screenshots. The last 20 per port are kept.
- **The start is left out,** 10 minutes unless you change it, so loading and shader building do not
  count against a port.
- **A live console** shows the port's output, frame rate and memory while it runs.
- **Sharing is up to you.** A report leaves your PC only when you press **Share**, with up to five
  screenshots you tick.
- **Frame rates for every port,** also for those that show none, with real and generated frames as two
  lines in one chart. On Windows and Linux.

### Your look

<table>
  <tr>
    <td width="50%"><img src="screenshots/themes.png" alt="Five themes in one picture: Light, Nord, Gruvbox Dark, Dracula and Tokyo Night"></td>
    <td width="50%"><img src="screenshots/setup.png" alt="The first page of the setup"></td>
  </tr>
  <tr>
    <td align="center"><sub>Light, Nord, Gruvbox Dark, Dracula and Tokyo Night, five of the 14 choices.</sub></td>
    <td align="center"><sub>A short setup gets you started.</sub></td>
  </tr>
</table>

- **14 theme choices,** reduced motion, high contrast, bold text and colour-blind friendly status colours.
- **Steam.** Add the launcher or any installed port to Steam.
- **Caches.** See how much space each port's shaders and downloads take, and clear them.
- **AI tools.** Claude Code and OpenCode can control the launcher through a local MCP server. It is off
  until you turn it on in **Settings, Advanced**, and it only answers on this PC.

## Built-in ports

ViceLauncher knows how to install, start and set up these. The list in the launcher shows PortWatch's
top ten, plus Coroq, VODKA and Vodka Continued and every port you installed, so it changes. The
[Vice Board](https://luckyhead11.github.io/ViceLauncher/) has the current scores and reviews.

| Port | Graphics cards | Linux | What it is |
| --- | --- | --- | --- |
| AMER | NVIDIA, AMD | Proton | A LarpCity fork for cards with 6 or 8 GB, with separate builds for cards without ray tracing. |
| CNF 2.0 | NVIDIA, AMD | Proton | A new D3D12 rewrite of the Larpcity port, with FSR 4, DLSS, frame generation and a controller-only interface. |
| Coroq | NVIDIA, AMD, Intel | Proton | A port that grew out of Kelvaroq. ViceLauncher starts its engine directly. |
| Darner | NVIDIA | Proton | VIctory's NVIDIA build as its own program, with settings on F1 and stats on F3. |
| Larpcity AMD | AMD | No | Larpcity with the AMD fixes, FSR frame generation and Anti-Lag 2. |
| larp-more-better | NVIDIA, AMD | Proton | DLSS, FSR and XeSS, frame generation, hardware profiles and an F10 menu. |
| PengVIn | AMD | Native | A Linux-only port for Radeon RDNA 2, 3 and 4 cards, built from source. |
| WingVIn | AMD | No | A Windows port of PengVIn for Radeon RX 6000, 7000 and 9000 cards with Resizable BAR. |
| SHADDER | NVIDIA, AMD, Intel | Proton | For cards with 6 GB and up, with DLSS, XeSS, FSR and frame generation. |
| Suspect | NVIDIA | Proton | A port in the VIctory line with every upscaler in the download, a frame rate display on F9 and settings on F10. |
| Tequila | NVIDIA | Proton | A port in the VODKA line with its own launcher and balanced shader preparation. |
| Vice-Tay | NVIDIA | Proton | A VIctory fork tuned on an RTX 4090. |
| VIctory lowmem | NVIDIA | Proton | Made for a 6 GB card and 16 GB of memory. |
| VIctory xmem | AMD | Native | A Linux-only port that maps the game's memory straight to the graphics card. |
| VODKA | NVIDIA, AMD | Proton | A Larpcity fork. **No longer maintained**; 0.9.2 is the last version. |
| Vodka Continued | NVIDIA, AMD | Proton | Carries on from VODKA, mostly with memory and stutter fixes. |

## Installation

Download the newest version from
[Releases](https://github.com/LuckyHead11/ViceLauncher/releases/latest). Nothing else is needed to
run the launcher. Tools that a port needs are installed when you install that port.

### Windows

Needs 64-bit Windows 10 22H2 or Windows 11.

1. Run **ViceLauncher-Setup-\<version\>.exe**. It installs for you only, so it does not ask for an
   administrator.
2. If SmartScreen appears, choose **More info**, then **Run anyway**. The installer is not
   code-signed.

No installer? Unzip **ViceLauncher-\<version\>-portable-win-x64.zip** anywhere and run
`ViceLauncher.exe`. Keep the files and folders beside it. Settings still go to your user folder; put an
empty file named `portable.txt` beside the program to keep them there too.

### macOS

Needs a Mac with an Apple chip (M1 or newer) and macOS 15 or newer.

1. Unzip **ViceLauncher-\<version\>-macos-arm64.zip**, move **ViceLauncher** to your **Applications** folder
   and open it.
2. macOS says that it cannot check the app, because it is not signed with an Apple developer account. Close
   the message, open **System Settings, Privacy & Security**, and press **Open Anyway**.

These ports run on a Mac:

| Port | Needs |
| --- | --- |
| WinMac | Any Apple chip, Rosetta and Apple's Game Porting Toolkit |
| BareMetalVI | Any Apple chip and nothing else to install |
| larp-macos | M3 or newer, macOS 27, 24 GB of memory and CrossOver Preview |

Measured frame rates and **Find my best settings** do not work on a Mac yet.

### Linux

Needs a 64-bit system such as Ubuntu 24.04, Debian 13, Fedora 40 or newer, and a graphics driver with
Vulkan. Windows ports also need Steam with a Proton version.

**AppImage**, which can update itself:

```sh
chmod +x ViceLauncher-<version>-linux-x86_64.AppImage
./ViceLauncher-<version>-linux-x86_64.AppImage
```

<details>
<summary><strong>Debian, Ubuntu, Mint, Fedora, or without root</strong></summary>

**Debian, Ubuntu, Mint:**

```sh
sudo apt install ./ViceLauncher-<version>-linux-x86_64.deb
```

**Fedora:**

```sh
sudo dnf install ./ViceLauncher-<version>-linux-x86_64.rpm
```

**Tarball or zip**, for your user only and without root:

```sh
tar -xzf ViceLauncher-<version>-linux-x86_64.tar.gz
cd ViceLauncher-<version>-linux-x86_64
./install-linux.sh
```

</details>

Controllers may need permission once. The **Setup** page on the **Input** tab does it for you and asks
for your password.

### Steam Deck

Use the AppImage in Desktop Mode, then press **Add ViceLauncher to Steam** in **Settings, General**. From
Game Mode the launcher opens in full screen with larger text and buttons. Each installed port can be
added to Steam as well. Leave Steam's **Force the use of a specific Steam Play compatibility tool** off
for these entries, because the launcher runs Proton itself.

### First run

A short setup asks for two folders and a few choices:

1. **Your game folder**, the one with `game_scarlett_master.exe` in it.
2. **A folder for ports** on the same drive. The game cannot be linked to another drive.

Then pick a port, press **Install**, and press **Play**. The first start of a port can take a while,
because it builds its shaders.

## Updating

- **Ports** show an update button with the release notes. **Settings, Updates** can check on a schedule
  and update them for you.
- **The launcher installed on Windows, the portable zip, the Mac app, the AppImage and the tarball** update themselves and start
  the new version when they are done. A major update shows what changed on a full page, a bug fix update in a small window.
- **The `.deb` and `.rpm` packages** do not. Download the new package and install it the same way.

Coming from 2.6 or older? Settings, ports and saves are read from the same folders as before.

## The Vice Board

[The public site](https://luckyhead11.github.io/ViceLauncher/) works without installing anything. It
shows who is playing, how far each port is, reviews, hardware, and the session reports people chose to
share. Every port has its own page.

Sharing counts and reviews is optional. [What is sent,
exactly](https://luckyhead11.github.io/ViceLauncher/privacy.html) lists every field. You can change your
answer in **Settings, General**.

## Security and privacy

- **One ping counts the launcher.** On its first start it sends a random number, its version and
  whether it runs on Windows, macOS or Linux to the Vice Board, before you choose anything about sharing.
- **Everything else is your choice.** With sharing on, it also sends your hardware, the port you play,
  how it ran, which listed mods were on and your answers about them. Your name, account, game folder, saves and logs are never
  sent.
- **Your game folder is only read** by the launcher. Ports get links to it. If a port changes a game
  file through a link, the launcher cannot stop it, but it checks when the port closes and tells you.
- **Other connections** are PortWatch, GitHub and the other sites that host ports, and the tools a port
  needs to be built.
- **Crash reports** open in your browser, so you can read and change them before you send them.
- **Every port and mod is checked for viruses** before it is unpacked, with Microsoft Defender on
  Windows and ClamAV on Linux if you have it. A port built from source is checked before it is built.
  The port's page shows the result, and **Settings, Updates** can turn this off.
- **The Online tab** reads the server list from PortWatch. Joining downloads the multiplayer mod from its maker's site and checks it against the maker's checksum; AmericasM publishes none.

## Troubleshooting

- **The keyboard does nothing in a port.** If you added both keyboard add-ons, remove one of them, see
  [Keyboard and mouse](#keyboard-and-mouse).
- **Nothing happens when you press Play.** Check the game folder in **Settings, General**, then open the
  latest log from the port's **Tools**.
- **The save manager shows the wrong folder.** Use **Change folder** there.
- **A session has no frame rate.** The port does not tell it and the launcher could not measure it. The
  report keeps everything else.
- **A session has no screenshots on Linux.** Install `grim`, `spectacle`, `scrot` or ImageMagick.
- **The launcher does not find Proton.** Install Steam and one Proton version, then restart the
  launcher.
- **Anything else?** [Open an issue](https://github.com/LuckyHead11/ViceLauncher/issues) and attach the
  log.

## For advanced users

<details>
<summary><strong>Where everything is kept</strong></summary>

| What | Windows | Linux |
| --- | --- | --- |
| Settings and logs | `%LOCALAPPDATA%\ViceLauncher` | `~/.local/share/ViceLauncher` |
| Named saves and backups | `saves` in that folder | the same |
| Session reports | `sessions` in that folder | the same |
| Ports | the folder you chose | the same |

On a Mac, settings and logs are in `~/Library/Application Support/ViceLauncher`, and the rest is the same.

Uninstalling the launcher leaves these folders in place. Delete them yourself to remove everything.

</details>

<details>
<summary><strong>Command line</strong></summary>

The installed program also works without a window:

```sh
vicelauncher --list            # ports, and what is installed
vicelauncher --install <id>    # install a port
vicelauncher --update <id>     # update an installed port
vicelauncher --run <id>        # start a port and wait for it to close
vicelauncher --shortcut <id>   # put a shortcut on the desktop
vicelauncher --help            # everything else
```

</details>

<details>
<summary><strong>Build from source</strong></summary>

The whole launcher is in `rust/`. You need Rust 1.100.1; `rust/rust-toolchain.toml` picks it for you.

```sh
cd rust
cargo run -p vicelauncher                 # build and start
cargo test --workspace                    # tests
cargo run -p vicelauncher -- --selftest   # self-test
```

On Ubuntu, install these first:

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1 libdbus-1-dev
```

To make the Linux packages, run `cargo build --release --locked -p vicelauncher` in `rust`, then
`./scripts/build-linux.sh --fetch-appimagetool` in the main folder. They end up in `dist/`.

The old C# and Python launchers are still in `src/` and `linux/`, but they get no more updates.

</details>

## Translations

This page, the launcher and the Vice Board can all be translated. [How to help](Languages/README.md).

## Star history

<a href="https://www.star-history.com/?repos=luckyhead11%2Fvicelauncher&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=light&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&legend=top-left" />
 </picture>
</a>

<p align="center">If ViceLauncher has done well for you, <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers">a star</a> helps other people find it.</p>

portwatch-verify-emtqhh5xow8j
