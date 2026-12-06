# ViceLauncher

<p align="center"><img src="src/logo.png" alt="ViceLauncher" width="120"></p>

<p align="center">
  <a href="https://luckyhead11.github.io/ViceLauncher/"><img alt="Launchers online" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fvice.kirbybirdies.com%2Fapi%2Fbadge.json"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/LuckyHead11/ViceLauncher?color=7B5CFF"></a>
</p>

ViceLauncher installs and runs the public GTA VI PC port projects. It lists the builds
buildwatch.online carries, scores each one against your PC, installs the one you pick into a folder on
the game's drive, and starts it with the flags its own documentation gives. Builds buildwatch.online
does not carry can be added as runners.

It ships no game files: every port runs against the copy you already own, linked into its folder
instead of copied.

![The Play screen: last played, quick picks and what's new](screenshots/play.png)

![A port's card on the Ports screen, with its known-issue note and the gold rank](screenshots/port.png)

## Why it stands out

- It **runs** the build, not just links to it. Every supported port has a recipe built from its own
  documentation: the executable, the working folder, the flags, the environment and the save folder,
  so a port starts the way its author says it should.
- **Your game is never copied or changed.** Ports live in a folder on the same drive, the game files
  are hardlinked into them, and a snapshot is taken so any file that changes is named on the next
  launch.
- One place for **saves, playtime and updates**: a save manager on every port (with eleven pre-made
  CNF saves), hours played on each card and on the board, and update checks for the port and the
  launcher.
- **No account, no telemetry.** The optional public board is the only thing that talks back, it asks
  once, and it lists every field it would send before you answer.
- **Windows and Linux from the same source**, with the Linux build shipping as an AppImage, deb, rpm,
  tarball and zip, and a Deck layout that turns on by itself.

## Features

- Every build buildwatch.online carries in one list, scored against your exact card, processor and
  memory, with the port's own progress, frame rate and stability beside it, and a gold, silver or
  bronze rank for the three that are furthest along.
- Installs into a folder on the game's drive and hardlinks the game files instead of copying them.
  The game folder is only read, and a snapshot of it is taken so a changed file is named on launch.
- A recipe for every supported port: the flags, environment, save folder and shader warm-up its own
  documentation gives, shown in the app and kept up to date with the port.
- A Play screen with the last port you played and its playtime, quick picks for the best port for
  this PC, the one you pinned, what is trending and what is installed, and the latest release notes.
- A save manager on every port: capture the current save as a named snapshot, then restore, import,
  export, rename or delete it. Ports can share one save folder, and ports that ship pre-made saves
  (CNF brings eleven) add them to the same list.
- A runner picker for ports buildwatch.online does not list, with the same recipe, flags, launch
  options and update checks as a shipped port, and JSON export and import for sharing one.
- Updates for both the ports and the launcher, checked on a schedule you pick, with the port's
  GitHub release notes inline.
- Windows and Linux from the same source: the Linux build ships as an AppImage, deb, rpm, tarball
  and zip, and runs the Windows ports through Proton with their own prefix.
- Steam Deck: detection, a Deck layout with larger text and one column, Gaming Mode, and Steam
  entries that launch a port headless with the same flags as the Play button.
- Controller navigation on both systems: the d-pad and left stick move the selection and the focus,
  A is Enter, B is Escape, the shoulders switch pages, and the Deck's own controls work in Gaming
  Mode through Steam Input as well as through a pad that speaks the joystick API. A bar under the
  page shows what each button does while a pad is connected, and the control the pad is on wears an
  accent ring.
- The Vice Board: optional anonymous counts and reviews that give every port a public page with
  playtime, hardware, how far people got and what went wrong. Off until you answer the one-time
  question, and it lists every field it would send.

## The ten furthest-along ports

The board's score is progress, frames and picture on a reference card, out of 100. Every port below
has a page on the [Vice Board](https://luckyhead11.github.io/ViceLauncher/) with its reviews, the
machines people ran it on and the stages they reached.

| # | Port | GPU | Score | What it is |
| --- | --- | --- | --- | --- |
| 1 | [GIMZZY](https://luckyhead11.github.io/ViceLauncher/port.html?id=gimzzy) | NVIDIA | 93 | LARP with GIMZZY's shader work and DLSS/FSR: about 25 fps and 90% graphics. Windows, and Linux through Proton. |
| 2 | [CNF-AMD](https://luckyhead11.github.io/ViceLauncher/port.html?id=cnf-amd) | AMD | 92 | CNF's build with the AMD fixes (FSR frame generation, Anti-Lag 2, the shader-compiler crash fixes): 16 fps, 92% graphics on Radeon. |
| 3 | [CNF](https://luckyhead11.github.io/ViceLauncher/port.html?id=cnf) | NVIDIA | 92 | The visual-parity leader: 16 fps, 92% graphics, ray tracing, and barely a dropped frame. |
| 4 | [VIctory-xmem](https://luckyhead11.github.io/ViceLauncher/port.html?id=victory-xmem) | AMD | 84 | Linux-first RADV build that maps the title's memory straight to the GPU, with a backup script for saves. |
| 5 | [Darner](https://luckyhead11.github.io/ViceLauncher/port.html?id=darner) | NVIDIA | 83 | VIctory's NVIDIA build as its own program: settings on F1, stats on F3, frequent releases. |
| 6 | [ReVIctory](https://luckyhead11.github.io/ViceLauncher/port.html?id=revictory) | AMD | 82 | AMD RDNA 4 fork built from source, with the same steady frame rate and per-card tuning. |
| 7 | [mandy](https://luckyhead11.github.io/ViceLauncher/port.html?id=mandy) | NVIDIA | 79 | Leonida Continued: the story-focused fork, quick to install and easy to update. |
| 8 | [foxhound](https://luckyhead11.github.io/ViceLauncher/port.html?id=foxhound) | NVIDIA | 77 | NVIDIA fork with DLSS, frame generation and an in-game settings menu. |
| 9 | [VIctory-MA](https://luckyhead11.github.io/ViceLauncher/port.html?id=victory-ma) | NVIDIA | 76 | Darner's stability and memory work plus DLSS and FSR frame generation. |
| 10 | [Leila](https://luckyhead11.github.io/ViceLauncher/port.html?id=leila) | NVIDIA | 74 | D-engine port with its own launcher, data folder and saves, installed and updated here. |

Scores move as the projects do; the [board](https://luckyhead11.github.io/ViceLauncher/) always has
the current order and every other supported port.

## Install

Download what your system uses from [Releases](https://github.com/LuckyHead11/ViceLauncher/releases/latest),
then:

1. **Point it at your game folder** (the one with `game_scarlett_master.exe`) and a ports folder on
   the same drive. Both are in Settings, and the launcher offers them on the first start.
2. **Pick a port** from the list, read its card, and press **Install**. The launcher downloads it,
   writes the flags its documentation gives, and links the game files in.
3. **Press Play.** Updates for the port and the launcher show up on the card and in Settings; saves,
   playtime and the release notes are all in the same window.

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

git, Rust, MinGW and the Visual C++ runtime are installed only when a port needs them.

### Why the Linux build is worth it

- **The same ports, not a cut-down list.** Windows builds run through Proton in their own prefix
  inside the port folder, and the ports that ship a native Linux build (CNF, VIctory-xmem) use it.
- **A package for every distribution**: AppImage, `.deb`, `.rpm`, tarball and zip, all built from the
  same tree. No root is needed to install a port: only the launcher's dependencies come from the
  package.
- **Updates that install themselves**: an AppImage copy downloads the new release, checks the SHA-256
  GitHub publishes, and replaces its own file; a git checkout or a distribution package gets the one
  command that updates it instead, never a rewrite behind its back.
- **Everything the Windows app has**: per-port recipes and flags, the save manager, playtime, the
  runner picker, the same four-section Settings, and the board.
- **Built for a controller**: the d-pad and left stick move the focus, A is Enter, B is Escape and the
  shoulders switch pages. A bar under the page names each button while a pad is connected, and the
  focused control is ringed. It works with the Deck's own controls in Gaming Mode and with a pad on a
  desktop.
- **Your game stays untouched**: ports install beside it, the game files are hardlinked in, and the
  game folder is only ever read.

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

The launcher itself works from the controller: the d-pad and left stick move the selection and the
focus, A is Enter, B is Escape, the shoulders switch between Play, Ports and Settings, and Y is Tab.
That works with the Deck's controls in Gaming Mode (Steam Input maps them) and with a pad read from
the Linux joystick, so no keyboard is needed. A connected Xbox or DualSense pad does the same on
Windows through XInput.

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
