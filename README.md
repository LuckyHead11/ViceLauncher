# ViceLauncher

<p align="center"><img src="src/logo.png" alt="ViceLauncher" width="120"></p>

<p align="center">
  <a href="https://luckyhead11.github.io/ViceLauncher/"><img alt="Launchers online" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fvice.kirbybirdies.com%2Fapi%2Fbadge.json"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/LuckyHead11/ViceLauncher?color=7B5CFF"></a>
</p>

ViceLauncher installs and runs the public GTA VI PC port projects. It lists the builds the trackers
carry, scores each one against your PC, installs the one you pick into a folder on the game's drive,
and starts it with the flags its own documentation gives. Builds no tracker lists can be added as
runners.

It ships no game files: every port runs against the copy you already own, linked into its folder
instead of copied.

![The Play screen: last played, quick picks and what's new](screenshots/play.png)

![A port's card on the Ports screen, with its known-issue note and the gold rank](screenshots/port.png)

## Install

Download what your system uses from [Releases](https://github.com/LuckyHead11/ViceLauncher/releases/latest).

**Windows 10/11, x64** - run the installer, or unzip the portable build. It is self-contained, so no
.NET install is needed.

**Linux, x86_64** - the AppImage (make it executable, run it), the `.deb`, the `.rpm`, or the tarball:

```sh
sudo apt install ./ViceLauncher-<version>-linux-x86_64.deb    # Debian, Ubuntu, Mint
sudo dnf install ./ViceLauncher-<version>-linux-x86_64.rpm    # Fedora, RHEL, openSUSE
```

The tarball and zip carry `install-linux.sh`; the AppImage and the packages do not need it. Linux runs
the Windows ports through Proton, so it needs GTK 4.10 and Steam with a Proton build; the packages pull
in the GTK parts.

On first launch pick two folders: your game (the one with `game_scarlett_master.exe`) and a ports
folder on the same drive. Then choose a build and press Install. git, Rust, MinGW and the Visual C++
runtime are installed only when a port needs them.

### Steam Deck

On a Deck the launcher detects the hardware and switches to a Deck layout: maximised in Gaming Mode,
larger text and touch targets, one column, and a 2×2 status band that fits 1280×800. Settings →
Steam Deck turns that layout on or off, opens Gaming Mode, and adds entries to Steam.

Each port becomes a non-Steam game that runs the launcher headless (`--run <id>`), so the same Proton
prefix, flags and shaders as the Play button apply. Steam Input, the overlay and the Gamescope frame
limiter then work as they do for any Steam game. Leave Steam's **Force the use of a specific Steam Play
compatibility tool** off for these entries: the launcher runs Proton itself. Because Steam rewrites its
shortcut file when it exits, the launcher only writes it while Steam is closed; when Steam is running it
writes `vicelauncher*.desktop` entries instead, which appear in Steam's **Add a Non-Steam Game** picker.
The same thing is available from a terminal:

```sh
./vicelauncher --add-to-steam            # launcher and every installed port
./vicelauncher --add-to-steam darner     # one port
./vicelauncher --remove-from-steam
./vicelauncher --deck                    # is this a Deck, and which Steam did it find?
```

## The Vice Board

[The public site](https://luckyhead11.github.io/ViceLauncher/) shows what the launcher sees, without
installing anything: who is playing, each build's progress, average verdict and review count, 14-day
charts, and a page per port with its score, the stages people reached, the problems they reported,
reviews with the machine each ran on, and the builds the board hosts. Reviews are one per person, per
port, per day, posted from inside the launcher.

Sharing is optional and asked once. It sends your CPU, RAM, GPU (and on Linux the distribution), the
port, how far the build got and how it ran. It never sends your name, account, game folder, saves, logs
or address. Yes, no and not now are all fine; a no is permanent, and the switch is in
**Settings > Share anonymous counts and reviews with the board**. Nothing else talks to the board.

![The Vice Board](screenshots/board.png)

## Security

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

## Star History

<a href="https://www.star-history.com/?repos=luckyhead11%2Fvicelauncher&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&legend=top-left" />
 </picture>
</a>

If it has done well for you, a star helps other people find it.
