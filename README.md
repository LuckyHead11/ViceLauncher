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
- [What changed in 2.3.0](#what-changed-in-230)
- [Fixed in 2.3.1](#fixed-in-231)
- [Fixed in 2.3.2](#fixed-in-232)
- [Fixed in 2.3.4](#fixed-in-234)
- [New in 2.3.5](#new-in-235)
- [Fixed in 2.3.5](#fixed-in-235)
- [Features](#features)
  - [Ports and recipes](#ports-and-recipes)
  - [Installing and updating](#installing-and-updating)
  - [Versions and updates](#versions-and-updates)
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
- [Where everything is kept](#where-everything-is-kept)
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
| ![The Sessions tab](screenshots/sessions.png) | ![A session report](screenshots/session.png) |
| *The Sessions tab: one card per play, with the whole session's frame-rate line and its median.* | *A report in full: average, median, 5% and 1% lows, a frame-rate chart and a graph per machine series.* |

The screenshots are the launcher's own windows. The Sessions tab uses example reports so every graph
has data; the rest show this machine's real library and board.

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
  list, and any save from another port can be copied in under its own name. Every port has a
  **Change folder** button, and automatic backups are taken before each Play and before every
  update, so a crash or a bad update never costs a save.
- **Playtime that adds up.** Hours are tracked per port, shown on its card and on the Play screen,
  and shared with the board (if you opted in) so other people can see which builds people actually
  play.
- **Every play leaves evidence.** A session report records the average, median, 5% and 1% lows, the
  time in each frame-rate band, peak memory and what the build itself reported, with a graph — kept
  on your PC and shared only when you press Share.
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

## What changed in 2.3.0

**New**

- **Session reports**: every play keeps its frame rates, the time in each band, memory and what the
  build reported, in a Sessions tab with a graph and a full report. The board's Sessions page and
  each port page show what people chose to share.
- **Automatic save backups**: before each Play, before every update, and after a session if you ask,
  with the newest 3, 5, 10 or 20 kept per port.
- **A rebuilt save manager**: the port's name, its save folder in a chip with **Change** and **Use
  recipe folder**, four counted sections and **AUTO** / **READY** / other-port badges.
- **Choose the port version**: Latest plus every release that has an installable file, pre-releases
  included and dated, saved per port; picking another release for an installed port turns Launch
  into Update, which installs it.
- **The Linux AppImage updates itself**: download, SHA-256 check, replace, next start. A one-time
  note explains it and what to do in a read-only folder.
- **What's New after an automatic update**, rendered as markdown on both clients; the manual update
  window uses the same renderer.
- **A proxy in Settings → Advanced** on both clients, and a first-start note explaining what the
  internet is for.
- **Controller support on both clients**: hint bar, focus ring, every dialog, hot-plug, and the Deck.
- **New ports**: VODKA, Larpcity, OceanDrive, larp-dilih and GIMZZY 3.0, with Larpcity installing
  its own package on Windows and Linux.

**Major fixes**

- **Every port's saves folder** now ends at its own per-title `.../7952987A/saves`. Kelvaroq, KLBF
  Lab and Vesper were pointing at a profile root above it, and a selftest keeps it that way.
- **Larpcity and Larpcity AMD are named correctly** everywhere, and a cached runner list can no
  longer rename them back to CNF-AMD.
- **The Linux AppImage updates itself** instead of the dialog claiming Linux has no package.
- **`pkg-config` and `xcb-xfixes`** are installed with the build's development packages
  ([#113](https://github.com/LuckyHead11/ViceLauncher/issues/113), thanks
  [@tinchoweinbaum](https://github.com/tinchoweinbaum)).
- **The portable glslang no longer shadows the system one**
  ([#108](https://github.com/LuckyHead11/ViceLauncher/issues/108), thanks
  [@tbon882-coder](https://github.com/tbon882-coder)).
- **The build gets the same PATH the launcher checks**, so a linked `widl` is visible
  ([#110](https://github.com/LuckyHead11/ViceLauncher/issues/110), thanks
  [@CatoriMitra](https://github.com/CatoriMitra)).
- **A release that renames its asset says so** instead of quietly installing another build
  ([#114](https://github.com/LuckyHead11/ViceLauncher/issues/114), thanks
  [@terradeath](https://github.com/terradeath)).
- **VIctory xmem installs with Proton's wine**
  ([#138](https://github.com/LuckyHead11/ViceLauncher/issues/138), thanks
  [@Maximuscircus](https://github.com/Maximuscircus)).
- **Sessions**: a wrapper port's peak memory is the game's, the Linux client checks in before its
  first share, and a port page with no shared sessions hides the section.
- **Controller**: Guide/Share count as activity, the pad drives every dialog, a pad plugged in later
  is picked up, a game returns to a visible launcher, and the Linux dropdown, radio and Back fixes.

## Fixed in 2.3.1

- **B/Back on the controller no longer opens a close prompt on the console while a game runs.**
  The console is a spectator window: Back/View does nothing there, and **Stop** is the way to end
  the game. The mouse close button still asks before it closes the game.
- **A repeated B press or a second close request cannot stack another prompt.** The window shows one
  confirm at most.
- **The Linux console follows the same rule**, and its Back/View guard clears when the game ends so
  B can close the finished console.

## Fixed in 2.3.2

- **Every port's card leads with its version**: **Installed** and **Latest**; a port installed from
  GitHub releases gets a **Change version** picker with pre-releases, and switching (older or newer)
  warns that saves or settings can break before the backup is taken.
- **Larpcity AMD installs again.** Its release renamed the package from `larp-amd-fix-*.zip` to
  `larp-amd-4.6.1.zip`; the recipe now follows `larp-amd-*.zip`, and the launcher starts the
  package's `bin\launch.ps1` directly instead of the wrapped `series-x.cmd` whose new `pause` would
  leave the process waiting after the game closed. Reported in
  [#161](https://github.com/LuckyHead11/ViceLauncher/issues/161),
  [#162](https://github.com/LuckyHead11/ViceLauncher/issues/162) and
  [#163](https://github.com/LuckyHead11/ViceLauncher/issues/163) — thanks.
- **What's New reads as text, not HTML** on both clients; the release header's `<p>`, `<img>` and
  `<a>` tags are stripped from the Play screen's release notes.
- **Every port graph on the Activity page shares one Y-axis.** The highest count in the window sets
  the top for every port, so if Larpcity had 60 players each port's graph is drawn to 60 and the
  charts compare at a glance.

## New in 2.3.5

- **VODKA is supported, on Windows and Linux.** skuza's Larpcity fork for NVIDIA RTX cards installs
  from its own release and starts with the game folder, with the Direct3D 12 Agility runtime the
  port asks for fetched and checked first. The card carries a Series S switch, an output resolution,
  a 60 fps cap and ultrawide. Linux runs the Windows build through Proton. AMD and Intel cards are
  not supported by this build — on AMD, use Larpcity AMD.

## Fixed in 2.3.5

- **The headless `--install` command finishes.** It was waiting on a continuation queued to a
  window loop that never runs in a headless process, so a scripted install stopped after linking
  the game files. The CLI now runs without that context.

## Fixed in 2.3.4

- **The Linux port list loads again with Build Watch alone.** PortWatch is off by default, and its
  absent result made the Linux client show `Tracker failed: 'NoneType' object has no attribute
  'fetched_at'` instead of the ports. The missing result is now handled, the Build Watch list
  appears, and the status says “checked …” rather than the error — Fedora and the other
  default-source installs are fixed.

## Features

Everything below is in both the Windows and the Linux client unless it says otherwise. Session
recording, its tab and its reports are in both clients; screenshots during a session are Windows-only
for now.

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

### Versions and updates

- **Choose the build, not just the port.** A **Version** picker on the port's card lists Latest and
  every release that has a file the recipe can install, pre-releases included and dated. The choice
  is saved per port: the installer asks GitHub for exactly that tag, and an installed port gets an
  **Install** button for it. A pinned port is not reported as behind, so the update prompt cannot
  argue with the release you chose.
- **The Linux AppImage updates itself.** It downloads the new AppImage, checks GitHub's SHA-256
  digest, replaces the running file, and the next start runs it. A `.deb`, `.rpm` or git checkout
  gets the one command that updates it instead of a rewrite behind the package manager's back.
- **A note on the first AppImage start** explains that 2.3.0 can update the file for you when
  **Install ViceLauncher updates automatically** is on, and says what to do when the AppImage sits in
  a folder it cannot write to.
- **What's New after an automatic update**, on both clients: the new version opens the release notes
  once, rendered as markdown with headings, bullets, tables, inline code and links. The manual update
  window uses the same renderer.

### Saves and playtime

- **A save manager beside Play on every port**, in a window of its own:
  - **My saves**: capture the current save folder as a named slot, then restore, export, rename or
    delete it. Restoring keeps the saves in place as an export first, so nothing is lost.
  - **Automatic backups**: taken before a play, after a session if you ask, and always before an
    update or reinstall.
  - **Pre-made saves** a port ships, with one button to add them to your own list.
  - **Saves in other ports**, each under the name it was saved with, with one button to copy it into
    the port on screen.
  - Each section says how many it holds; a save from another port carries that port's badge, and
    automatic backups carry **AUTO**.
- **Automatic backups**: before each Play (default on), after each session (off by default), and
  always before a port is updated or reinstalled, whatever the switches say. The newest **3, 5, 10
  or 20** per port stay; older ones go. They sit beside the named saves, under the launcher's data
  folder, and can be restored, exported or deleted from the save manager. **Settings → Saves**
  controls it.
- **Import and export**: a slot is a zip, or a folder; either direction works, and an import backs
  the current saves up first.
- **The right folder by default**: the per-title folder under `%LOCALAPPDATA%`, the `data` folder
  beside a portable port, or the matching location inside the port's Proton prefix on Linux. Every
  port is configured for its own layout, and **Change folder** is there for a port that moves them.
- **Use recipe folder** puts a changed folder back to what the port's recipe names.
- **Saves from other ports**: every save the other ports keep appears under its own name, and one
  button copies it into the port on screen.
- **Pre-made saves** shipped by a port appear in the same list (Larpcity brings eleven).
- **Playtime**: per port, on its card and on the Play screen, and on the board if you share.

### Session reports

Every play leaves a report, kept on this PC, so a build's numbers are evidence rather than a memory.

- **What is recorded**: average, median, 5% and 1% lows, frames, the time in each frame-rate band
  (`<15`, `15–20`, `20–25`, `25–30`, `30–40`, `40–60`, `60+`), peak process memory, peak RAM and
  VRAM, average CPU, the build/version and the machine.
- **Where the numbers come from**: the frame-time lines the port prints itself — `73.0 fps, 13.7
  ms/frame` for LARP builds, `frame times: … median … p95 … p99` for the VIctory family. On Windows,
  a port that starts through its own script sends that output to a log, so the launcher also reads
  the counter in the game window's title (`75 fps, 13.3 ms/frame`). The 5% and 1% lows use the
  build's own p95/p99 when it reports them, otherwise the sample distribution.
- **The first two minutes are left out** of every figure, so shader compilation and loading do not
  count against a build. A session shorter than that keeps every reading and says so.
- **Build notes** are kept too: the DLSS/FSR/XeSS, resolution, frame-cap and settings lines the port
  prints, so a report says how the build was configured.
- **Screenshots** (Windows): while a port runs the launcher takes one at the interval you set in
  Settings → Sessions - 12 minutes by default, anything from 15 seconds to two hours - at 960 pixels
  wide. They stay with the report, and up to 60 are kept in one session.
- **Sharing is a button, never automatic, and anonymous only.** With anonymous sharing off, Share
  offers to turn it on first; there is no other way to send a port report. The share window lists the
  launcher version, GPU, CPU, RAM and playtime that go with the report, then shows the session's
  screenshots so you can tick up to five. Only those frames are sent; the rest stay on this PC.
- **The last 20 sessions per port** stay with the launcher: `%LOCALAPPDATA%\ViceLauncher\sessions` on
  Windows, `~/.local/share/ViceLauncher/sessions` on Linux.
- **The Sessions tab** (after Ports) is built around the data: a reflowing card grid where each card
  carries the whole session's frame-rate line with its median marked, plus Average, Median and 1% low.
  Open a card for the full report: the median among the headline figures, a full-session frame-rate
  chart with the median, average and 1% low drawn over it and screenshots ticked on the timeline, one
  graph each for CPU, RAM and VRAM, the time in each band as one stacked bar, the build's notes, the
  machine, screenshots and Share. Linux shows the same report inline in the Sessions tab.
- **A card per play, a filter by port, and a grid that reflows** from three across to two to one as
  the window narrows. The header counts the reports and the time they add up to; the filter lists
  only ports that have a report.
- **The report in full is the evidence**: the headline figures, the caveat saying how much of the
  session was measured, the frame-rate chart, a graph each for CPU, RAM and VRAM, the bands as one
  stacked bar, the build's own notes and the machine it ran on.
- **Share shows what goes first**: the launcher version, GPU, CPU, RAM and playtime that travel with
  the report, then the session's screenshots with ticks. Choose up to five; only those are sent, and
  the rest stay on this PC.
- **The board's Sessions page and each port page** list what people chose to share; a port page
  hides its sessions section when there is nothing to show.
- **Nothing leaves the PC until Share.** The reports, their graphs and their screenshots are local
  files; sharing is one button, and with anonymous sharing off it offers to turn it on first.
- **Settings → Sessions** (Windows) turns the reports, the system sampling, the screenshots and their
  interval on or off. The Linux client records sessions by default (`session_reports` in its settings).
- **The board's Sessions page** shows what people chose to share: a port-by-port table with runs,
  played time, the Windows/Linux split, average frames, 1% lows, peak and mean memory and VRAM, and
  each report in full with its chart, bands, notes and screenshot.

### Controller

- **A whole launcher on the pad**: the d-pad and left stick move the focus by position, A selects,
  B goes back (and closes dialogs), X presses or toggles, Y moves to the next control, **LB/RB switch
  tabs**, **Start opens Settings**, and the **right stick or the triggers scroll** the page under the
  focus. Held directions repeat after a short first delay, so a stick feels like a console menu.
- **The same on Windows and Linux**: Windows reads XInput (Xbox pads, a DualSense in XInput mode, the
  Deck's controller through Steam); Linux reads the joystick API and falls back to evdev, which is
  what SteamOS and a Deck in Gaming Mode expose. Steam Input's keyboard mapping also drives the
  launcher, so either route works without setup.
- **A hint bar appears while a pad answers**, and the control that has the focus wears an accent
  ring; a real key or the mouse hides both until the pad moves again. Dialogs, the save manager, the
  save window, the sessions tab and the settings page are navigated the same way.
- **Text fields still need letters**: focus them with the pad and type with a keyboard, or on a Deck
  open the Steam on-screen keyboard (Steam + X). The launcher does not draw a keyboard of its own.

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
- **A Sessions page** for the play reports people chose to share, port by port and one report at a
  time, with each session's frames, memory and screenshot. Each port's own page lists the sessions
  shared for it, with the build, time, frame rate and screenshot count.
- **A site that needs no install**: who is playing right now, each build's progress, average verdict
  and review count, 14-day charts, hardware insights, sessions and a page per port.
- **Off until you answer** the one-time question, with every field listed before you answer.

### Windows and Linux

- **The same features on both**: recipes, flags, save manager, automatic save backups, playtime,
  runner picker, the same settings sections and the board. Session recording and its reports are in
  both clients; screenshots during a session are Windows-only for now.
- **Every Linux package**: AppImage, `.deb`, `.rpm`, tarball and zip, built from the same tree.
- **Proton when needed, native when possible**: Windows builds run in a Proton prefix inside the
  port's folder; Larpcity and VIctory-xmem use their native Linux builds.
- **No root to install a port**: only the launcher's own dependencies come from the package.

## Every supported runner

The board's score is progress, frames and picture on a reference card, out of 100. A dash means the
build is not on the board yet. "Native" means it runs its own Linux build; "Proton" means the Windows
build runs through Proton on Linux; "—" means Windows only.

| Port | GPU | Board | Linux | What it is |
| --- | --- | --- | --- | --- |
| Larpcity | NVIDIA | 93 | Native | The visual-parity leader: ray tracing, 28 fps, 90% graphics and 1:1 keyboard and mouse. |
| Larpcity AMD | AMD | 92 | - | Larpcity's build with the AMD fixes: FSR frame generation, Anti-Lag 2 and the shader-compiler crash fixes. Windows only. |
| OceanDrive | NVIDIA | 91 | — | SpaYco's launcher and runtime: very steady 27 fps even in Vice City, though some shaders flicker black. |
| GIMZZY | NVIDIA | 90 | Proton | Larpcity fork with its own shader work, DLSS/FSR and keyboard icons; the 3.0 update is sharper but slower, about 21 fps. |
| VODKA | NVIDIA | 90 | Proton | skuza's Larpcity fork tuned for RTX: 30.4 fps median in the city on an RTX 3070, native mouse and keyboard, DLSS frame generation and ultrawide. |
| larp-dilih | NVIDIA | 90 | — | RicerBoy's Larpcity fork: medium ray-traced sun shadows, black-texture fixes and near-Larpcity 4K numbers. |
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

0. **The first screen says what the internet is for** — checking the trackers for ports, downloading a
   port when you install it, and checking for launcher updates. Nothing from your game is uploaded.
1. **Pick your game folder** — the one with `game_scarlett_master.exe` in it.
2. **Pick a ports folder** on the same drive. Ports are hardlinked to the game, so another drive
   would mean a copy.
3. **Pick a port** from the list, read its card, and press **Install**.
4. **Press Play.** From then on the Play screen remembers it, the card tracks updates, and the save
   manager tracks its saves.

Behind a proxy? **Settings → Advanced → Network proxy** takes an `http://host:port` address, with
`user:pass@` if it needs a login. One HTTP proxy carries both HTTP and HTTPS sites. Port lists,
downloads, launcher updates, board calls and the install tools (git, cargo, curl) all use it. Left
off, the system proxy is used as before.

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
charts, hardware insights, shared sessions, and a page per port with its score, the stages people
reached, the problems they reported, reviews with the machine each ran on, and the builds the board
hosts.

The **Sessions** page is the play reports people chose to share: a port-by-port table with runs,
average frames, 1% lows, peak and mean memory and VRAM, then each report in full — its chart, the
time in each band, what the build reported, the machine and the screenshot its owner attached. Only a
report someone pressed Share on is there.

Sharing counts and reviews is optional and asked once. It sends your CPU, RAM, GPU (and on Linux the
distribution), the port, how far the build got and how it ran. A session report is sent only when you
press Share on that report, and it asks before attaching one screenshot. It never sends your name,
account, game folder or saves. Yes, no and not now are all fine; a no is permanent, and the switch is
in **Settings > Share anonymous counts and reviews with the board**. Nothing else talks to the board.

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
- Session reports and the screenshots with them stay on your PC until you press Share. A shared report
  carries the figures listed above and at most one screenshot you chose, and is visible to everyone on
  the board.
- Settings and logs stay local: `%LOCALAPPDATA%\ViceLauncher` on Windows, the XDG data directory on
  Linux. Ports and the local session library live only in the folders you chose.

## Where everything is kept

| What | Windows | Linux |
| --- | --- | --- |
| Settings, logs, run reports | `%LOCALAPPDATA%\ViceLauncher` | `~/.local/share/vicelauncher` |
| Named saves and automatic backups | `%LOCALAPPDATA%\ViceLauncher\saves\<port>` (backups in `auto\`) | the same library under the XDG data folder |
| Session reports and their screenshots | `%LOCALAPPDATA%\ViceLauncher\sessions\<port>` | Windows client only for now |
| Ports | the ports folder chosen in Settings | the same |
| Game | your own game folder, only ever read | the same |

Everything the launcher keeps is under its own data folder, never inside a port. The uninstaller
removes that folder; deleting it by hand clears the libraries too.

## Troubleshooting

- **The first launch of a port takes a while.** Shader compilation is the port's own work; the card
  says when it is preparing shaders, and later launches are quick.
- **Nothing happens when you press Play.** Check the game folder in Settings still points at the
  folder with `game_scarlett_master.exe`, and read the port's log from the card (Open log).
- **A port wants a tool you do not have.** The install stops with the exact package or command; the
  card's Fix button installs it where that is possible.
- **The save manager shows the wrong folder.** Use **Change folder** on the port; the launcher keeps
  your choice and the recipe folder stays one button away.
- **Where are the automatic backups?** In the port's save manager, under **Automatic backups**. They
  are made before each Play and before every update; **Settings → Saves** changes when and how many.
- **A session has no frame figures.** That build printed no frame-time lines, so the report keeps the
  time, memory and build notes only. It still appears as a card.
- **A session has no screenshots.** Capture needs the game window; a port started through a launcher
  script can hide it. Screenshots can also be switched off in **Settings → Sessions**.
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
