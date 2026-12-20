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

ViceLauncher has five tabs on both Windows and Linux: **Play**, **Ports**, **Mods**, **Statistics**
and **Settings**. The centered top bar carries the active tab's gradient underline and switches
smoothly between them. **Settings → Appearance** adds built-in themes, motion controls and seasonal
decorations; the **Mods** tab is the built-in mod manager: browse PortWatch's community mod
catalogue with each port's tester compatibility, add, update, repair or remove a mod on any
installed port, add your own mod file, and launch a port with or without its mods.

## Contents

- [Screenshots](#screenshots)
- [What it is](#what-it-is)
- [Why it stands out](#why-it-stands-out)
- [Features](#features)
  - [Appearance, themes and motion](#appearance-themes-and-motion)
  - [Task bar and progress](#task-bar-and-progress)
  - [Ports and recipes](#ports-and-recipes)
  - [Installing and updating](#installing-and-updating)
  - [Versions and updates](#versions-and-updates)
  - [Saves and playtime](#saves-and-playtime)
  - [Mods](#mods)
  - [Session reports](#session-reports)
  - [Console window](#console-window)
  - [Local MCP control (Claude, OpenCode)](#local-mcp-control-claude-opencode)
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
| *The Play screen: the current centered top bar, last played, quick picks, the board's last 48 hours, what's new, and the status line.* | *A port's card: fit for this PC, progress, score, VERSION picker, save tools and every flag its documentation gives.* |
| ![Settings: Appearance](screenshots/appearance.png) | ![The task bar](screenshots/taskbar.png) |
| *Settings → Appearance: Dark, Light, System and five built-in palettes (Nord, Tokyo Night, Catppuccin Mocha, Gruvbox Dark, Rosé Pine Dawn), Reduce motion, and the seasonal Winter toggle.* | *The app-wide task bar: one main overall progress bar, the running task's name and current step (for example `Unpacking files… · 42%`), and Expand/Collapse for the full task list.* |
| ![The console](screenshots/console.png) | ![The Vice Board](screenshots/board.png) |
| *The console: the port's output with a live dashboard beside it. Frame-rate average, median, 1% and 5% lows, time in each frame-rate band, and CPU, GPU, memory and GPU memory cards; the sidebar resizes, hides and the window resizes freely.* | *The Vice Board: what people are playing, total playtime in hours with its “That's over … years” line, ports by verdict, the online split and live counts.* |
| ![The Statistics tab](screenshots/sessions.png) | ![A session report](screenshots/session.png) |
| *The Statistics tab: one card per play, with the whole session's frame-rate line and its median, plus port and time filters.* | *A report in full: average, median, 5% and 1% lows, a frame-rate chart and a graph per machine series.* |
| ![The Mods tab](screenshots/mods.png) | ![A mod's page](screenshots/mod.png) |
| *The Mods tab, filtered to one port: PortWatch's catalogue, with what works here and what is installed.* | *A mod's page: banner, what it does, each port's tester answer, and the install card with the menu key note and install state.* |

The screenshots are the launcher's own windows from the current **2.6.2** build (Windows client,
Dark theme, seasonal ornaments off for a clean capture), plus the live Vice Board. The Statistics
tab uses real reports so every graph has data; the rest show this machine's real library, mods and
board. The reference manifest is in [`screenshots/README.md`](screenshots/README.md).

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
- **A game's own dark theme.** Both clients ship a dark visual system with custom scrollbars,
  rounded cards, hover rings and chart styling, and the top bar, settings pages, mods, console and
  statistics share it on Windows and Linux.
- **Designed for real play.** Session reports, the live console dashboard, the Vice Board, save
  backups, mod trust warnings, download ETAs, queue control and a compact task bar all stay out of
  the way until you need them.

## Why it stands out

- **Several ports to pick from.** 36 ports are listed on the board today, from the visual-parity
  leaders to low-VRAM, native Linux and AMD-specific forks (including **PengVIn** and **AMER**).
  Each card says what it is good at, what it costs in frames and what it needs, and the list can be
  sorted by fit, speed, graphics, progress or reviews.
- **The look is yours.** Five built-in themes join Dark, Light and System; a Reduce motion switch
  calms the transitions; and the subtle Winter decorations (hatted logo and app icon, header
  lights, falling snow) can be switched off or left to turn themselves off on January 2.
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
- **A built-in Mods tab, with the testers' answers.** Windows and Linux both have a dedicated Mods
  tab carrying PortWatch's community catalogue. Every installed port shows what the testers found,
  and adding a mod to an unconfirmed or broken port warns first. Launch with or without them, per
  port.
- **Your game stays yours.** The game folder is only ever read. Ports get hardlinks, and a snapshot
  of the tree is taken at install and checked on every launch, naming any file that changed.
- **No account, no telemetry.** The optional public board is the only thing that talks back. It asks
  once, lists every field it would send before you answer, and a no is permanent.
- **It runs the build the way its author says.** Flags, environment, series profile and shader
  warm-up come from the project's own docs and are shown in the app, not hidden in a batch file.
- **One window for everything.** Install, launch, update, the Mods tab, saves, shader preparation,
  desktop shortcuts, Steam entries, logs and the board are in the same place.
- **Windows and Linux from the same source.** The same recipes drive both clients, so a port that
  works on one works on the other.

## Features

Everything below is in both the Windows and the Linux client unless it says otherwise. Session
recording, its tab, its reports and screenshots are in both clients (Windows captures the game
window; Linux uses silent desktop capture tools where available).

### Appearance, themes and motion

- **An Appearance page on both clients.** **Settings → Appearance** gathers the Theme picker,
  Reduce motion and the seasonal Winter options in one place.
- **Five extra built-in themes beside Dark, Light and System.** Pick **Nord**, **Tokyo Night**,
  **Catppuccin Mocha**, **Gruvbox Dark** or **Rosé Pine Dawn** in the same dropdown. Each theme is a
  complete palette: surfaces, borders, text, accent, status colours, brand colours, chart series,
  gradients and glow. Dark, Light and System follow the desktop; an old or unknown saved theme
  value falls back safely to Dark.
- **Reduce motion.** Turns off tab underline, hover and page transitions, plus progress-bar reveal
  animations, for a calmer interface on both Windows and Linux.
- **Christmas and Winter decorations.** A subtle seasonal pass on both clients: a Santa hat on the
  official logo and app icon, small string lights across the header, and snowflakes that fall from
  the top, sway and spin as they go. The **Christmas decorations** toggle lives under **Settings →
  Appearance → Winter**; decorations switch off automatically on January 2 (and the Winter card
  hides until it returns on November 15). The installed Linux app icon follows the same toggle.
- **Centered top bar.** The five tabs sit in the middle with a gradient underline on the active tab,
  a hover pill and a soft animated transition; when decorations are on, the active underline uses
  the seasonal red, green and gold.

### Task bar and progress

- **One app-wide task bar** sits above the status line on every tab. Installs, updates, uninstalls,
  mod changes, shader preparation, save operations, update checks and the app updater all report
  into it, on both Windows and Linux.
- **One main progress bar.** There is always a single overall bar for the work in front of you,
  even for one task; the panel stays small instead of stacking a bar under every task.
- **It tells you what is happening.** With one task running, the header shows that task's actual
  name and its current step and percentage or `Working…` (for example `INSTALLING LARP-MORE-BETTER`
  with `Unpacking files… · 42%`). With several tasks it shows `N TASKS RUNNING` and their combined
  percentage.
- **Expand and collapse.** Press **Expand** for each task's title, detail and status; **Collapse**
  folds the list away again. The panel returns to its compact collapsed state once the work ends,
  and finished or failed tasks stay briefly so the result is readable.
- **Progress everywhere.** Downloads show how much has arrived and the estimated time left, queued
  installs and updates can be paused, skipped or stopped, and the mod detail, port card, uninstall
  count and shared-save sync all report live progress.

### Ports and recipes

- **PortWatch is the port source.** Ports come from PortWatch, trimmed to the front-page top ten with
  `victory-xmem` always kept; the shipped runner catalog adds MiniXS, Vice-Tay, Darner, VODKA,
  SHADDER, Whiskey, AMER, PengVIn and more. Old Build Watch entries are marked outdated and hidden
  by default, with toggles under **Settings → Advanced → Port source**; installed old ports always
  stay visible and are never deleted.
- **Ports, recipes and runners in one list**, with the port's own progress, frame rate, stability and
  a PC-aware gold outline for the build that runs furthest on *this* machine.
- **A recipe per port**: executable, working folder, flags, environment variables, save folder and
  shader warm-up, all taken from the project's documentation and shown in the port's card.
- **Editable options**: every flag is a switch or a value in the port's card, grouped by what it
  changes (profile, picture, upscaling, graphics, input, performance, mods, runtimes or
  diagnostics), with the project's own wording.
- **A runner picker** for anything the trackers do not list. A runner is the same recipe format, can
  install from a git repository, a release asset, a direct URL or a folder, and is exportable and
  importable as JSON.
- **Filters and sorting**: all, installed, update available and custom runners, sorted by fit,
  speed, graphics, progress or reviews.
- **Scoring against this PC**: fit out of 100 from your card, VRAM, processor and memory, next to the
  build's own progress score. Missing stability or story data uses a neutral default, and VRAM
  tuning only helps near the card's size.

### Installing and updating

- **One-click install** into a folder on the game's drive, with the game files hardlinked instead of
  copied.
- **Downloads checked** against the SHA-256 and size GitHub publishes before anything is unpacked;
  a mismatch is deleted and the install stops.
- **Source builds** clone with git, which verifies every object, and install only the build tools the
  project actually needs.
- **Update checks** for every installed port and for the launcher, on a schedule you pick, with the
  port's GitHub release notes inline and one button to update.
- **Update all with a queue.** A single toolbar button checks installed ports then updates every
  outdated one in order; the install/update queue window can pause, skip an item or stop the run.
- **Downloads show their progress and ETA.** Size received, average speed and estimated time left
  appear in the port card, the list row and the app-wide task bar; checksums are verified before
  anything is unpacked.
- **Clear failures instead of stack traces.** DMCA-taken repositories, missing 32-bit game stubs,
  broken TLS/mirror responses, missing runtime tools, missing archives and Proton's truncated
  access-violation exit code are named with the fix to try; the support dialog can prefill a
  ready-to-edit GitHub report, and the **Update first** prompt checks for a newer launcher before
  filing against an old build.
- **Dismissible port warnings.** Recipe cautions, unsupported/custom-runner notices and tester
  findings can be dismissed per port and stay dismissed until the warning's text changes.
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
- **What's new in a port after it updates**, on both clients: once a port that was already installed
  finishes updating, the launcher opens that release's own markdown notes once, titled with the
  port's name, with a **Release page** button. A first install stays quiet.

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

### Mods

A mod is only useful if it was built for the port it lands in, and the wrong one can crash a build
that otherwise runs. ViceLauncher asks PortWatch's testers instead of guesswork: every mod in the
catalogue carries their answer for each port, and the page shows what they found before you add it.

- **A Mods tab on Windows and Linux.** The catalogue with banner images, category and star pills,
  the author and what each mod does, sorted by most used, stars, newest or name, and filterable to a
  single port installed on this PC.
- **A rebuilt mod page.** A hero card (banner, name, category, stars, licence, release and
  description), About and compatibility on one side, the install card and details on the other.
- **Compatibility at a glance.** A compact two-column grid of the ports actually installed
  (Ready, Running or Stopped — not leftover folders), best first, each with a coloured dot and
  **Works · 4/4**, **Testing · 2/4**, **Reported broken** or **Not tested**.
- **Install, update, remove.** The picker lists every installed port. Choosing one the testers did
  not confirm asks first with their findings — **Add anyway** installs, **Cancel** leaves it alone.
  **Download and add** records exactly which files it wrote by destination so **Remove** can take
  only those away. When the catalogue's build is newer than the installed one, the button reads
  **Update**; when an install is incomplete or used an older layout it reads **Repair**.
- **Built for each port's real layout.** Install rules derived from each mod's own README and
  release (`Data/mod-rules.json`) put files where that runner loads them: LarpCity/GIMZZY/larp forks
  take mods from the Larp folder's `mods` (with the `xinput1_4.dll` loader in `bin`), Vodka beside
  `vodka.exe`, MiniXS in `%LOCALAPPDATA%\larp\mods`, VIctory/foxhound in
  `%LOCALAPPDATA%\victory\mods`, darner in `%LOCALAPPDATA%\darner\mods` (and writes
  `DARNER_MODS=1`). Kerosene and its forks get the right `-larp` or `-victory-darner` zip plus
  their loader; VISE plugins and scripts install into VISE's `plugins`/`scripts` and VISE is
  installed automatically when needed; ViceHook mods get ViceHook when it is missing. Releases with
  no drop-in files (separate launchers, installers, desktop tools, source-only) say so instead of
  installing something that cannot work.
- **Survives port updates.** Loader and VISE files inside the port folder are kept when a port is
  updated or reinstalled, so mods keep loading afterwards.
- **Stays quick.** The catalogue is kept in memory for its 30-minute window, the installed manifest
  is cached until the file changes, and banners are decoded once and cached under `cache/mod-images`,
  so switching tabs or restarting does not reload the grid.
- **Clear errors.** A failed install says why in the install card instead of silently resetting the
  button. When GitHub's hourly request limit (60 an hour per connection) is used up, it says so and
  when the limit resets. The warning and remove dialogs use the launcher's own window, so they show
  on top and the controller can answer them.
- **Your own files.** **Add a mod file** installs a zip, dll, asi or luau into any installed port,
  going through the same manifest, so it can be removed cleanly too.
- **A Mods button beside Launch.** It opens the catalogue already filtered to that port — what
  works there, and what is installed (green card ring) — so there is no second UI to learn.
- **Launch with or without mods.** Launch shows how many mods the port has; **Launch without mods**
  starts the same port with its `mods` folder parked for that run and put back afterwards, which
  works for every core, not only the ones that read `LARP_NO_MODS`.
- **Suggest a mod** opens the GitHub form with `[Mod Suggestion]` and a template already filled in.
- **Installed state is shared** with the board's counts and the launcher's own folder layout; a mod
  installed on one port never shows as installed on another.

### Session reports

Every play leaves a report, kept on this PC, so a build's numbers are evidence rather than a memory.

- **What is recorded**: average, median, 5% and 1% lows, frames, the time in each frame-rate band
  (`<15`, `15–20`, `20–25`, `25–30`, `30–40`, `40–60`, `60+`), peak process memory, peak RAM and
  VRAM, average CPU, the build/version and the machine. Readings above **500 fps** are ignored as
  bogus on both clients, in session logs, window titles, the console and the report statistics.
- **Where the numbers come from**: the frame-time lines the port prints itself — `73.0 fps, 13.7
  ms/frame` for LARP builds, `frame times: … median … p95 … p99` for the VIctory family. On Windows,
  a port that starts through its own script sends that output to a log, so the launcher also reads
  the counter in the game window's title (`75 fps, 13.3 ms/frame`). The 5% and 1% lows use the
  build's own p95/p99 when it reports them, otherwise the sample distribution.
- **The first two minutes are left out** of every figure, so shader compilation and loading do not
  count against a build. A session shorter than that keeps every reading and says so.
- **Build notes** are kept too: the DLSS/FSR/XeSS, resolution, frame-cap and settings lines the port
  prints, so a report says how the build was configured.
- **Screenshots** while a port runs: Windows captures the game window directly; Linux uses the
  available silent desktop tools (`grim`, KDE `spectacle`, `scrot` or ImageMagick `import`) and
  never opens a screenshot app window or steals focus. One is taken at the interval you set in
  Settings → Statistics (12 minutes by default, from 15 seconds to two hours), at 960 pixels wide.
  They stay with the report, and up to 60 are kept in one session.
- **Sharing is a button, never automatic, and anonymous only.** With anonymous sharing off, Share
  offers to turn it on first; there is no other way to send a port report. The share window lists the
  launcher version, GPU, CPU, RAM and playtime that go with the report, then shows the session's
  screenshots so you can tick up to five. Only those frames are sent; the rest stay on this PC.
- **The last 20 sessions per port** stay with the launcher: `%LOCALAPPDATA%\ViceLauncher\sessions` on
  Windows, `~/.local/share/ViceLauncher/sessions` on Linux.
- **The Statistics tab** (after Mods) is built around the data: a reflowing card grid where each card
  carries the whole session's frame-rate line with its median marked, plus Average, Median and 1% low.
  Open a card for the full report: the median among the headline figures, a full-session frame-rate
  chart with the median, average and 1% low drawn over it and screenshots ticked on the timeline, one
  graph each for CPU, RAM and VRAM, the time in each band as one stacked bar, the build's notes, the
  machine, screenshots and Share. Linux shows the same report inline in the Statistics tab.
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
- **Settings → Statistics** on Windows (the Linux client has the same recording, screenshot and
  interval controls under Settings) turns the reports, the system sampling, the screenshots and
  their interval on or off.
- **The board's Sessions page** shows what people chose to share: a port-by-port table with runs,
  played time, the Windows/Linux split, average frames, 1% lows, peak and mean memory and VRAM, and
  each report in full with its chart, bands, notes and screenshot.

### Console window

The detached console that opens while a port runs is a live performance dashboard beside the
port's output, on both Windows and Linux.

- **Header**: status badge, port name, build, graphics card, processor and an elapsed clock.
- **Frame-rate hero card**: current FPS and milliseconds per frame, average, median, **1% low** and
  **5% low**, frames and measured time, a live frame-rate chart, and a stacked **time in bands**
  bar with a legend. Like every tracker in the app, readings above 500 fps are ignored.
- **CPU, GPU, memory and GPU memory cards** in a 2x2 grid: current reading, average, peak and a
  live chart scaled to the card.
- **Output panel**: line, warning and error counters, **Copy output**, and the port's own lines
  streaming in. ANSI colour codes are stripped and the console logs the same cleaned lines to the
  launcher's debug log.
- **Make room for the game**: **Hide sidebar / Show sidebar** folds the dashboard away, a draggable
  splitter resizes it (the width is remembered across hide/show), and the window resizes freely
  down to 480x320 instead of being capped at the work area.
- **Session card**: start time, build, hardware and the game's current/peak memory working set.
- **A development flag** `--console-preview <png>` renders the console with sample readings to a PNG
  for checking the layout without a desktop screenshot.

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

### Local MCP control (Claude, OpenCode)

- **Off by default**: Settings → Advanced → MCP control starts a small server on `127.0.0.1:8765`
  only, which stops when switched off or when the launcher closes. **Copy prompt** puts the
  OpenCode and Claude Code configs on the clipboard.
- **Tools**: read the launcher and port state, list and select ports, install, update, repair and
  verify a port, launch and stop a running port, read the live console and debug or port logs, read
  live console statistics, refresh the list, and change safe settings (theme, proxy, console,
  folders, log level).
- **The same tools on Windows and Linux**, over MCP Streamable HTTP (`POST /mcp`) with JSON
  responses and loopback-only Host/Origin checks.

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
- **The front-page totals** show who is playing now, total playtime in hours with a “That's over
  … years” line beneath it and a green hours-per-minute rate, and how many launchers have pinged
  the board; the 36-port list can be sorted by verdict, reviews, progress, players inside a port or
  name and filtered by GPU.
- **The Activity page** supports 6 h, 24 h, 3 d, 7 d, 1 M and Full-data ranges with date labels on
  longer charts, plus the 14-day hardware and verdict summaries.
- **A Sessions page** for the play reports people chose to share, port by port and one report at a
  time, with each session's frames, memory and screenshot. Each port's own page lists the sessions
  shared for it, with the build, time, frame rate and screenshot count.
- **A site that needs no install**: who is playing right now, each build's progress, average verdict
  and review count, hardware insights, shared sessions and a page per port.
- **Off until you answer** the one-time question, with every field listed before you answer.

### Windows and Linux

- **The same features on both**: recipes, flags, themes and appearance controls, seasonal
  decorations, the compact task bar, save manager, automatic save backups, playtime, runner picker,
  the same settings sections, session reports/screenshots and the board. Windows captures the game
  window for session screenshots; Linux uses silent desktop capture tools where available.
- **Every Linux package**: AppImage, `.deb`, `.rpm`, tarball and zip, built from the same tree.
- **Proton when needed, native when possible**: Windows builds run in a Proton prefix inside the
  port's folder; Larpcity and VIctory-xmem use their native Linux builds.
- **No root to install a port**: only the launcher's own dependencies come from the package.

## Every supported runner

The board currently lists **36 ports**, sorted here by its score (progress, frames and picture on a
reference card, out of 100). A dash means the build has no board score yet. "Native" means it runs its
own Linux build; "Proton" means the Windows build runs through Proton on Linux; "—" means Windows only.

| Port | GPU | Board | Linux | What it is |
| --- | --- | --- | --- | --- |
| Kelvaroq | NVIDIA | 96 | Proton | Public Rust runtime built on VIctory and victory-fork; rendering patches and submission improvements take it through the prologue and first mission. |
| SHADDER | NVIDIA/AMD/Intel | 94 | Proton | shadder6's 6 GB+ runtime: bundled DLSS, XeSS 3.0 and FSR 3.1.6 with 2x-4x frame generation, 95 replacement shaders and Ultimate Edition; 29 fps at 1440p DLSS Quality. |
| VODKA | NVIDIA | 94 | Proton | skuza's Larpcity fork tuned for RTX: 30.4 fps median in the city on an RTX 3070, native mouse and keyboard, DLSS frame generation and ultrawide. |
| Whiskey | NVIDIA | 94 | Proton | nerofrizzy's VODKA 0.7 fork: send-as-prepared submission, DLSS frame generation, FSR and XeSS, 28.7 fps at 1440p DLSS Quality on an RTX 5060 Ti. |
| Larpcity | NVIDIA | 93 | Native | The visual-parity leader: ray tracing, 28 fps, 90% graphics and 1:1 keyboard and mouse. |
| GIMZZY | NVIDIA | 93 | Proton | Larpcity fork with its own shader work, DLSS/FSR and keyboard icons; the 4.5 update is faster and sharper, about 29 fps on a 4070 Ti Super. |
| JAXE | NVIDIA | 93 | Proton | NVIDIA fork with its own launcher, profiles and shader cache; playable, with more testing still to come. |
| Larpcity AMD | AMD | 92 | — | Larpcity's build with the AMD fixes: FSR frame generation, Anti-Lag 2 and the shader-compiler crash fixes. Windows only. |
| larp-dilih | NVIDIA | 92 | — | RicerBoy's Larpcity fork (released as dilih-stable from 1.4): medium ray-traced sun shadows, black-texture fixes and near-Larpcity 4K numbers. |
| OceanDrive | NVIDIA | 91 | — | SpaYco's launcher and runtime: very steady 30 fps, though some shaders flicker black. |
| MiniXS | NVIDIA/AMD | 88 | Proton | Androtim's low-memory larp fork: 86 embedded shaders, DLSS/FSR and about 30 fps in the city on an RX 6750 XT at 1080p. |
| VIctory xmem | AMD | 84 | Native | Linux RADV build that maps the title's memory straight to the GPU, with a save backup script. The runner uses its live Gitea mirror. |
| Darner | NVIDIA | 83 | Proton | VIctory's NVIDIA build as its own program: settings on F1, stats on F3, frequent releases. |
| ReVIctory | AMD | 82 | Proton | AMD RDNA 4 fork built from source, with steady frames and per-card tuning. |
| mandy | NVIDIA | 79 | Proton | Leonida Continued: its own Direct3D 12 runtime, DLSS and frame generation. The repository is gone; existing installs stay supported. |
| foxhound | NVIDIA | 77 | Proton | NVIDIA fork with DLSS, frame generation and an in-game settings menu; faces are not drawn. |
| VIctory-MA | NVIDIA | 76 | Proton | Darner's stability and memory work plus DLSS, FSR frame generation and a settings menu. |
| Leila | NVIDIA | 74 | Proton | One-click launcher on VIctory-NVIDIA with its own engine patches, DLSS and a mod menu. |
| Vesper | AMD | 70 | Proton | RDNA 4 fork: fast and clean on AMD, very slow on NVIDIA. |
| VIvidia | NVIDIA | 69 | Proton | Its own Wave32 shader translation on the foxhound launcher, with DLSS. |
| VIctory lowmem | NVIDIA | 68 | Proton | Built on a 6 GB card with 16 GB of RAM; the steadiest low-end build, few drops and a clean picture. |
| Miranda | NVIDIA | 65 | Proton | VIctory-NVIDIA fork with crash fixes and offline shader checks; fast and clean. |
| KLBF Lab | NVIDIA | 64 | Proton | VIctory fork with DLSS, FSR and XeSS; the first start builds about 88,000 pipelines. |
| Project Echidna | NVIDIA | 63 | Proton | Low-end Leonida fork tuned for a 6 GB RTX 2060, aiming at a steady 30 fps on Series S settings. |
| hyphen | NVIDIA | 60 | Proton | VIctory-NVIDIA rebase with water fixes: the fastest NVIDIA build tested, with some prologue faults. Its repo is gone; the launcher uses the mirror. |
| VIctory Bogdy | AMD | 60 | Proton | AMD-focused VIctory fork; historical Beta.15 numbers are kept on its card. |
| Whiplash (AMD) | AMD | 55 | Proton | High-end hosted build aiming at 1:1 console parity, packaged here by the board. |
| Whiplash (NVIDIA) | NVIDIA | 55 | Proton | The same build with the NVIDIA package. |
| VIctory-RTX3050-4gb | NVIDIA | 54 | Proton | Tuned for 4 GB NVIDIA laptops; runs without crashing, but slowly, and faces are missing. |
| DexNom | NVIDIA | 47 | Proton | VIctory fork by DexNom; unverified on the board and its repository is gone. |
| AMER | NVIDIA/AMD | — | Proton | Moriz Brasco's 6/8 GB LarpCity fork with Standard, No-RT and Legacy runtimes, a VRAM optimizer and DLSS/FSR/XeSS frame generation; Linux runs through Proton. |
| larp-amd | NVIDIA/AMD | — | Proton | AMD-tuned Larpcity build from the older community list, kept for existing installs and reports. |
| larp-more-better | NVIDIA/AMD | — | Proton | v0.6.3 runtime: native shader translation, DLSS/DLSS RR, FSR, DittoSR and XeSS, 2x-6x frame generation, RT Ultra, hardware profiles, an F10 menu and 91 exposed flags. Linux runs through Proton. |
| PengVIn | AMD | — | Native | Native Linux AMD RDNA 2/3/4 runtime built from source with Cargo: own installer, patched-RADV setup, native `.so` mods and shader precompile. The Windows client refuses it. |
| Vice-Tay | NVIDIA | — | Proton | Fork tuned for an RTX 4090, using the Series S profile; built from source on first install. |
| VODKA RDNA | AMD | — | Proton | AMD RDNA-tuned VODKA variant listed from community board reports. |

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
   and run `ViceLauncher.exe`. The zip is just the single-file exe plus one `Data` folder holding the
   recipes, redistributables and other resources; keep the two together.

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
them, and the client says which one it is fetching. **Settings → Runtime → Runtime packs** lists the
same tools in one window on both clients, with installed checks and Install buttons; the dependency
rows under it have their own Fix buttons for anything missing.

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
charts, hardware insights, the number of Steam Deck users, the average length of one run, how many
launchers are new today and how many came back, shared sessions, and a page per port with its score,
its average run, the stages people reached, the problems they reported, reviews with the machine
each ran on, and the builds the board hosts.

The **Sessions** page is the play reports people chose to share: a port-by-port table with runs,
average frames, 1% lows, peak and mean memory and VRAM, then each report in full — its chart, the
time in each band, what the build reported, the machine and the screenshot its owner attached. Only a
report someone pressed Share on is there.

Sharing counts and reviews is optional and asked once. It sends your CPU, RAM, GPU (and on Linux the
distribution), whether the machine is a Steam Deck, the port, how far the build got and how it ran.
A session report is sent only when you press Share on that report, and it asks before attaching one
screenshot. Two small things go with the normal heartbeat even if you never share a report: the
length of the run that just ended, and the day the launcher checked in, which is what the average
session and returning-player numbers are counted from. Neither carries figures, screenshots,
settings, paths or a time of day. It never sends your name, account, game folder or saves. Yes, no
and not now are all fine; a no is permanent, and the switch is in **Settings > Share anonymous
counts and reviews with the board**. Nothing else talks to the board.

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
| Session reports and their screenshots | `%LOCALAPPDATA%\ViceLauncher\sessions\<port>` | the same under the XDG data folder |
| Ports | the ports folder chosen in Settings | the same |
| Game | your own game folder, only ever read | the same |
| Port cache (shaders, pipelines, images) | `LARP_CACHE_DIR` when **Settings → Folders → Cache folder** is set, else the port's own default | `LARP_LINUX_CACHE` when that folder is set, else `~/.cache/larp` |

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
- **A session has no screenshots.** Capture needs the game window (Windows) or a silent desktop
  capture tool on Linux (`grim`, `spectacle`, `scrot` or `import`); the launcher never opens
  `gnome-screenshot` or another window that could steal focus. Screenshots can also be switched off
  in Settings.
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

portwatch-verify-emtqhh5xow8j
