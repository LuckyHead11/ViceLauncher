# ViceLauncher

<p align="center"><img src="src/logo.png" alt="ViceLauncher" width="120"></p>

<p align="center">
  <a href="https://luckyhead11.github.io/ViceLauncher/"><img alt="Launchers online" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fvice.kirbybirdies.com%2Fapi%2Fbadge.json"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/LuckyHead11/ViceLauncher?color=7B5CFF"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/LuckyHead11/ViceLauncher?color=E0A93B"></a>
</p>

ViceLauncher installs and runs the public GTA VI PC port projects in one window. It lists every build
the trackers carry, scores each one against your PC, installs the one you pick into a folder on the
game's drive, and starts it with the flags its own documentation gives — on Windows and on Linux.

It ships no game files: every port runs against the copy you already own, linked into its folder
instead of copied.

## Contents

- [Screenshots](#screenshots)
- [What it is](#what-it-is)
- [Why it stands out](#why-it-stands-out)
- [Features](#features)
  - [Ports and recipes](#ports-and-recipes)
  - [Installing and updating](#installing-and-updating)
  - [Saves and playtime](#saves-and-playtime)
  - [Session reports](#session-reports)
  - [Steam Deck layout](#steam-deck-layout)
  - [The Vice Board](#the-vice-board)
  - [Windows and Linux](#windows-and-linux)
- [Every supported runner](#every-supported-runner)
- [Installation](#installation)
  - [Windows](#windows)
  - [Linux](#linux)
  - [Steam Deck](#steam-deck)
  - [First run](#first-run)
- [Updating](#updating)
- [The Vice Board](#the-vice-board-1)
- [Security and privacy](#security-and-privacy)
- [Troubleshooting](#troubleshooting)
- [Build from source](#build-from-source)
- [Star history](#star-history)

## Screenshots

| | |
| --- | --- |
| ![The Play screen](screenshots/play.png) | ![A port's card](screenshots/port.png) |
| *The Play screen: last played, quick picks, the board's last 48 hours and what's new.* | *A port's card: fit for this PC, score, and every flag its documentation gives.* |
| ![The console](screenshots/console.png) | ![The Vice Board](screenshots/board.png) |
| *The console: the port's output while it runs, with machine graphs beside it.* | *The Vice Board: what people are playing, how each build runs, and on which hardware.* |

The screenshots show this machine's real library and board data.

## What it is

There are more than thirty public builds of the title now, each a fork with its own patches, its own
flags and its own idea of where saves go. Doing that by hand means reading a forum thread, guessing
at a launch command, and finding out after five minutes of shader compilation that the folder was
wrong.

ViceLauncher turns that into: pick a build, press Install, press Play.

- **It knows the ports.** Every supported build has a recipe written from its own documentation: the
  executable, the working folder, the command-line flags, the environment variables, the save
  folder, and the setup steps it expects.
- **It knows your PC.** Each build is scored against your card, processor and memory, so the list is
  ordered by what will actually run well rather than by what is newest.
- **It knows where your game is.** Ports install beside the game and link its files in, so a port
  costs a few hundred megabytes of its own files instead of another 200 GB copy.

## Why it stands out

- **Several ports to pick from.** 31 builds today, from the visual-parity leaders to low-VRAM and
  AMD-specific forks. Each card says what it is good at, what it costs in frames and what it needs,
  and the list can be sorted by fit, speed, graphics, progress or reviews.
- **Built for a large Linux community.** The Linux client is not a Wine wrapper around the Windows
  app: it is a real GTK 4 application with the same ports, the same recipes, the same save manager
  and the same board, shipped as an AppImage, a `.deb`, an `.rpm`, a tarball and a zip. Windows builds
  run through Proton in their own prefix, native Linux builds run directly, and a Steam Deck turns on
  a Deck layout by itself.
- **A save manager that knows each port's folder.** Capture the current save as a named slot, then
  restore, import, export, rename or delete it. Ports that ship pre-made saves add them to the same
  list. Every port has a **Change folder** button, so a port that moves its saves can be fixed
  without waiting for a launcher update.
- **Playtime that adds up.** Hours are tracked per port, shown on its card and on the Play screen,
  and shared with the board (if you opted in) so other people can see which builds people actually
  play.
- **Your game stays yours.** The game folder is only ever read. Ports get hardlinks, and a snapshot
  of the tree is taken at install and checked on every launch, naming any file that changed.
- **No account, no telemetry.** The optional public board is the only thing that talks back. It asks
  once, lists every field it would send before you answer, and a no is permanent.
- **It runs the build the way its author says.** Flags, environment, series profile and shader
  warm-up come from the project's own docs and are shown in the app, not hidden in a batch file.
- **One window for everything.** Install, launch, update, saves, shader preparation, desktop
  shortcuts, Steam entries, logs and the board are in the same place.
- **Windows and Linux from the same source.** The same recipes drive both clients, so a port that
  works on one works on the other.

## Features

Everything below is in both the Windows and the Linux client unless it says otherwise.

### Ports and recipes

- **Every build the trackers carry in one list**, with the port's own progress, frame rate, stability
  and a gold, silver or bronze rank for the three that are furthest along.
- **A recipe per port**: executable, working folder, flags, environment variables, save folder and
  shader warm-up, all taken from the project's documentation and shown in the port's card.
- **Editable options**: every flag is a switch or a value in the port's card, grouped by what it
  changes (performance, graphics, audio, Linux), with the project's own wording.
- **A runner picker** for anything the trackers do not list. A runner is the same recipe format, and
  can install from a git repository, a release asset, a direct URL or a folder, and is exportable
  and importable as JSON.
- **Filters and sorting**: all, installed, update available, untested and custom runners, sorted by
  fit, speed, graphics, progress or reviews.
- **Scoring against this PC**: fit out of 100 from your card, VRAM, processor and memory, next to the
  build's own progress score.

### Installing and updating

- **One-click install** into a folder on the game's drive, with the game files hardlinked instead of
  copied.
- **Downloads checked** against the SHA-256 and size GitHub publishes before anything is unpacked;
  a mismatch is deleted and the install stops.
- **Source builds** clone with git, which verifies every object, and install only the build tools the
  project actually needs.
- **Update checks** for every installed port and for the launcher, on a schedule you pick, with the
  port's GitHub release notes inline and one button to update.
- **A desktop shortcut** for any port, and Steam entries for the Deck, that start it with the same
  flags as the Play button.
- **Runs in the tray** if you want it there, and can check for updates while minimised.

### Saves and playtime

- **Named saves per port**: capture the current save folder as a slot, restore it later, rename it,
  or add a note.
- **Import and export**: a slot is a zip, or a folder; either direction works, and an import backs
  the current saves up first.
- **The right folder by default**: the per-title folder under `%LOCALAPPDATA%`, the `data` folder
  beside a portable port, or the matching location inside the port's Proton prefix on Linux.
- **Change folder** on every port, and **Use recipe folder** to put it back.
- **Automatic backups**: before each Play (and after a session if you turn it on), the launcher zips
  the port's save folder and keeps the last few. A port is also backed up before it is updated. The
  backups appear in the save manager, ready to restore, export or delete. **Settings → Saves**
  controls it.
- **Saves from other ports**: every save the other ports keep appears under its own name, and one
  button copies it into the port on screen.
- **Pre-made saves** shipped by a port appear in the same list (CNF brings eleven).
- **Playtime**: per port, on its card and on the Play screen, and on the board if you share.

### Session reports

- **Every play is kept**, the last 20 per port, on this PC: average, median, 5% and 1% lows, the
  time in each frame-rate band, peak memory and what the build itself reported.
- **The first two minutes are left out** of every figure, so shader compilation and loading do not
  count against a build.
- **A fourth tab** lists the sessions. Each report has the FPS over time, the bands, the build's own
  notes, the machine and any screenshots, with a **Share** button.
- **Screenshots**: up to five an hour while a port runs, one about every 12 minutes, kept locally
  until a report is shared. Sharing asks before attaching one.
- **Settings → Sessions** turns the reports, the system sampling and the screenshots on or off.
- **The board's Sessions page** shows what people chose to share: port by port with average frames,
  1% lows and memory, and each report in full.

### Steam Deck layout

- **Detection**: a Deck is recognised on first start, without a setting to find.
- **A layout that fits 1280×800**: larger text and touch targets, one column, and a status band that
  leaves no row hidden.
- **Gaming Mode**: the launcher starts maximised there, and Settings can switch to or from the Deck
  layout any time.
- **Steam entries**: every installed port becomes a non-Steam game that runs the launcher headless
  with the same Proton prefix, flags and shaders as the Play button.

### The Vice Board

- **Optional anonymous counts and reviews** that give every port a public page with playtime,
  hardware, how far people got and what went wrong.
- **A site that needs no install**: who is playing right now, each build's progress, average verdict
  and review count, 14-day charts, hardware insights and a page per port.
- **Off until you answer** the one-time question, with every field listed before you answer.

### Windows and Linux

- **The same features on both**: recipes, flags, save manager, playtime, runner picker, the same
  four-section Settings and the board.
- **Every Linux package**: AppImage, `.deb`, `.rpm`, tarball and zip, built from the same tree.
- **Proton when needed, native when possible**: Windows builds run in a Proton prefix inside the
  port's folder; CNF and VIctory-xmem use their native Linux builds.
- **No root to install a port**: only the launcher's own dependencies come from the package.

## Every supported runner

The board's score is progress, frames and picture on a reference card, out of 100. A dash means the
build is not on the board yet. "Native" means it runs its own Linux build; "Proton" means the Windows
build runs through Proton on Linux; "—" means Windows only.

| Port | GPU | Board | Linux | What it is |
| --- | --- | --- | --- | --- |
| CNF | NVIDIA | 92 | Native | The visual-parity leader: ray tracing, barely a dropped frame, 16 fps and 92% graphics. |
| CNF-AMD | AMD | 92 | — | CNF's build with the AMD fixes: FSR frame generation, Anti-Lag 2 and the shader-compiler crash fixes. Windows only. |
| GIMZZY | NVIDIA | 92 | Proton | CNF fork with its own shader work and DLSS/FSR; about 25 fps and 90% graphics. |
| VIctory-xmem | AMD | 84 | Native | Linux RADV build that maps the title's memory straight to the GPU, with a save backup script. |
| Darner | NVIDIA | 83 | Proton | VIctory's NVIDIA build as its own program: settings on F1, stats on F3, frequent releases. |
| ReVIctory | AMD | 82 | Proton | AMD RDNA 4 fork built from source, with steady frames and per-card tuning. |
| mandy | NVIDIA | 79 | Proton | Leonida Continued: its own Direct3D 12 runtime, DLSS and frame generation, the fastest NVIDIA build tested. |
| foxhound | NVIDIA | 77 | Proton | NVIDIA fork with DLSS, frame generation and an in-game settings menu; faces are not drawn. |
| VIctory-MA | NVIDIA | 76 | Proton | Darner's stability and memory work plus DLSS, FSR frame generation and a settings menu. |
| Leila | NVIDIA | 74 | Proton | One-click launcher on VIctory-NVIDIA with its own engine patches, DLSS and a mod menu. |
| JAXE | NVIDIA | 72 | Proton | Multi-vendor build; playable, with more testing still to come. |
| Vesper | AMD | 70 | Proton | RDNA 4 fork: fast and clean on AMD, very slow on NVIDIA. |
| VIvidia | NVIDIA | 69 | Proton | Its own Wave32 shader translation on the foxhound launcher, with DLSS. |
| VIctory lowmem | NVIDIA | 68 | Proton | Built on a 6 GB card with 16 GB of RAM; the steadiest low-end build, few drops and a clean picture. |
| Miranda | NVIDIA | 65 | Proton | VIctory-NVIDIA fork with crash fixes and offline shader checks; fast and clean. |
| KLBF Lab | NVIDIA | 64 | Proton | VIctory fork with DLSS, FSR and XeSS; the first start builds about 88,000 pipelines. |
| Project Echidna | NVIDIA | 63 | Proton | Low-end Leonida fork tuned for a 6 GB RTX 2060, aiming at a steady 30 fps on Series S settings. |
| VIctory Bogdy | AMD | 60 | Proton | AMD-focused VIctory fork; historical Beta.15 numbers are kept on its card. |
| hyphen | NVIDIA | 60 | Proton | VIctory-NVIDIA rebase with water fixes: the fastest NVIDIA build tested, with some prologue faults. Its repo is gone; the launcher uses the mirror. |
| Whiplash (AMD) | AMD | 55 | Proton | High-end hosted build aiming at 1:1 console parity, packaged here by the board. |
| Whiplash (NVIDIA) | NVIDIA | 55 | Proton | The same build with the NVIDIA package. |
| VIctory-RTX3050-4gb | NVIDIA | 54 | Proton | Tuned for 4 GB NVIDIA laptops; runs without crashing, but slowly, and faces are missing. |
| DexNom | NVIDIA | 47 | Proton | VIctory fork by DexNom; unverified on the board. |
| Kelvaroq | NVIDIA | 42 | Proton | Runs the bundled engine directly; its launcher is a separate desktop window. |
| Vice-Tay | NVIDIA | — | Proton | Fork tuned for an RTX 4090, using the Series S profile; built from source on first install. |
| VIctory-NVIDIA | NVIDIA | — | Proton | The upstream NVIDIA build most of the others fork; installed from a verified mirror release. |
| VIctory-AMD | AMD | — | Proton | AMD-only fork (RDNA 2 and newer), shipped as a release folder. |
| VIctory-GTA6 | NVIDIA | — | Proton | Source build of the base fork; its repository is gone, so the launcher uses the mirror. |
| marvis | NVIDIA | — | Proton | The original VIctory layer the other builds fork; builds with Rust. |
| VItoriaBr | NVIDIA | — | Proton | Source-only Brazilian fork, built with Rust. |
| asda-nvidia | NVIDIA | — | — | Build Watch lists it behind a link that cannot be cloned and answers 401; the card opens its page instead. |

Scores move as the projects do; the [Vice Board](https://luckyhead11.github.io/ViceLauncher/) always
has the current order and every page.

## Installation

Pick your system below. The launcher is self-contained on Windows, and the Linux packages carry
everything the client needs; the ports install themselves afterwards.

### Windows

1. Download **ViceLauncher-Setup-\<version\>.exe** from
   [Releases](https://github.com/LuckyHead11/ViceLauncher/releases/latest) and run it. It installs for
   the current user, so no administrator prompt is needed.
2. If SmartScreen appears (the installer is not code-signed), choose **More info** then **Run
   anyway**.
3. Prefer no installer? Download **ViceLauncher-\<version\>-portable-win-x64.zip**, unzip it anywhere
   and run `ViceLauncher.exe`.

Needs Windows 10 22H2 or Windows 11, 64-bit. There is no .NET install: the build is self-contained.

### Linux

The client is the same on every distribution; pick the package you normally use.

**AppImage** - no install, and it updates itself:

```sh
chmod +x ViceLauncher-<version>-linux-x86_64.AppImage
./ViceLauncher-<version>-linux-x86_64.AppImage
```

**Debian, Ubuntu, Mint:**

```sh
sudo apt install ./ViceLauncher-<version>-linux-x86_64.deb
```

**Fedora, RHEL, openSUSE:**

```sh
sudo dnf install ./ViceLauncher-<version>-linux-x86_64.rpm
```

**Tarball or zip** - extract, then install for the current user (adds `~/.local/bin` and a desktop
entry; no root):

```sh
tar -xzf ViceLauncher-<version>-linux-x86_64.tar.gz
cd ViceLauncher-<version>-linux-x86_64
./install-linux.sh
```

The launcher needs GTK 4.10 (the packages pull it in) and, for Windows ports, Steam with a Proton
build. Everything a port needs is installed into its own folder; no `sudo` is used for ports.

### Steam Deck

On a Deck the launcher detects the hardware and switches to a Deck layout: maximised in Gaming Mode,
larger text and touch targets, one column, and a 2×2 status band that fits 1280×800. Settings →
Steam Deck turns that layout on or off, opens Gaming Mode, and adds entries to Steam.

Each port becomes a non-Steam game that runs the launcher headless (`--run <id>`), so the same Proton
prefix, flags and shaders as the Play button apply. Steam Input, the overlay and the Gamescope frame
limiter then work as they do for any Steam game. Leave Steam's **Force the use of a specific Steam
Play compatibility tool** off for these entries: the launcher runs Proton itself. The same thing is
available from a terminal:

```sh
./vicelauncher --add-to-steam            # launcher and every installed port
./vicelauncher --add-to-steam darner     # one port
./vicelauncher --remove-from-steam
./vicelauncher --deck                    # is this a Deck, and which Steam did it find?
```

### First run

Both clients start the same way:

1. **Pick your game folder** — the one with `game_scarlett_master.exe` in it.
2. **Pick a ports folder** on the same drive. Ports are hardlinked to the game, so another drive
   would mean a copy.
3. **Pick a port** from the list, read its card, and press **Install**.
4. **Press Play.** From then on the Play screen remembers it, the card tracks updates, and the save
   manager tracks its saves.

git, Rust, MinGW, cargo and the Visual C++ runtime are installed only when a port actually needs
them, and the client says which one it is fetching.

## Updating

- **Ports**: the card shows an Update button when the project publishes a newer build, with its
  release notes. Settings can check on a schedule you pick, and update installed ports automatically
  if you want.
- **The launcher, Windows**: the installer for the new version, or let it download and run it for you
  from Settings.
- **The launcher, AppImage**: **Install update** in the update dialog downloads the new AppImage,
  checks it against the SHA-256 GitHub publishes, replaces the file in place, and the next start is
  the new version. Nothing else to do.
- **The launcher, `.deb` / `.rpm`**: download the new package and install it with your package
  manager; the dialog gives the exact command.
- **The launcher, tarball**: download the new archive and replace the folder, or run its
  `install-linux.sh` again.
- **The launcher, git checkout**: `git pull --ff-only`, which the dialog copies for you.

## The Vice Board

[The public site](https://luckyhead11.github.io/ViceLauncher/) shows what the launcher sees, without
installing anything: who is playing, each build's progress, average verdict and review count, 14-day
charts, and a page per port with its score, the stages people reached, the problems they reported,
reviews with the machine each ran on, and the builds the board hosts.

Sharing is optional and asked once. It sends your CPU, RAM, GPU (and on Linux the distribution), the
port, how far the build got and how it ran. It never sends your name, account, game folder, saves,
logs or address. Yes, no and not now are all fine; a no is permanent, and the switch is in
**Settings > Share anonymous counts and reviews with the board**. Nothing else talks to the board.

## Security and privacy

- Every release asset is checked against the size and SHA-256 GitHub publishes before anything is
  unpacked. A file that does not match is deleted and the install stops. Source builds are cloned with
  git, which verifies every object. On Windows a finished install is handed to Windows Defender when
  it is there; Linux has no equivalent.
- Your game folder is only read. Files are hardlinked into the port, never copied or rewritten, and
  the launcher records a snapshot at install and checks it on every launch, naming any file that
  changed. A port that writes through a link cannot be prevented, only reported.
- No analytics, no telemetry, no account. Besides the port sources it contacts GitHub (releases, app
  updates, the runner list), the board only if you opted in, and rustup, winget or cargo only for a
  source build. Crash and install reports are prepared on your PC and opened in your browser, for you
  to read and edit before you send them.
- Settings and logs stay local: `%LOCALAPPDATA%\ViceLauncher` on Windows, the XDG data directory on
  Linux. Ports live only in the ports folder you chose.

## Troubleshooting

- **The first launch of a port takes a while.** Shader compilation is the port's own work; the card
  says when it is preparing shaders, and later launches are quick.
- **Nothing happens when you press Play.** Check the game folder in Settings still points at the
  folder with `game_scarlett_master.exe`, and read the port's log from the card (Open log).
- **A port wants a tool you do not have.** The install stops with the exact package or command; the
  card's Fix button installs it where that is possible.
- **The save manager shows the wrong folder.** Use **Change folder** on the port; the launcher keeps
  your choice and the recipe folder stays one button away.
- **Linux: Proton is missing.** Install Steam and one Proton version; Settings → Runner shows what
  the launcher found.
- **Something crashed.** The Review and report buttons attach the last lines of the log and open a
  prepared report in your browser, for you to read before sending.
- **Logs**: `%LOCALAPPDATA%\ViceLauncher\logs` on Windows, `~/.local/share/vicelauncher/logs` on
  Linux, and one install log per port in its folder.

## Build from source

**Windows** — .NET 6 SDK:

```sh
dotnet build src/ViceLauncher.csproj -c Release
src/bin/Release/net6.0-windows/ViceLauncher.exe --selftest
```

**Linux** — Python 3, GTK 4.10 and PyGObject:

```sh
cd linux
python3 vicelauncher            # run the client from the source tree
python3 -c "from vicelauncher.services.selftest import run; run()"
```

Packages are built on a Linux host with `./scripts/build-linux.sh --version <version>`, which produces
the AppImage, `.deb`, `.rpm`, tarball and zip in `dist/`.

## Star history

<a href="https://www.star-history.com/?repos=luckyhead11%2Fvicelauncher&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=light&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&legend=top-left" />
 </picture>
</a>

If it has done well for you, a star helps other people find it.
