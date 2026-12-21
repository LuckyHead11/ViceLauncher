# ViceLauncher — agent guide

This repository is `C:\Users\jkkir\gta6-port-launcher` (GitHub: `LuckyHead11/ViceLauncher`, branch `main`).
It contains the Windows WPF/.NET 6 client, the Linux GTK 4/Python client, the Vice Board server and the public site.

## Where things live

- `src/` — Windows WPF/.NET 6 client (`ViceLauncher.csproj`), `--selftest` entry point in `App.xaml.cs`.
- `linux/vicelauncher/` — Linux GTK 4/Python client. Services in `services/`, windows in `ui/`.
- `board/server.py` — Vice Board SQLite API. `site/` — static public site and board assets.
- `Recipes/`, `Data/`, `runners.json` — port recipes and catalogue fallbacks.
- `.github/release-notes/<version>.md` — release notes, one file per released version.
- `screenshots/` — README screenshots; `screenshots/README.md` records capture dates.

## Verify changes

Windows (this PC):

```powershell
dotnet build src\ViceLauncher.csproj -c Release
src\bin\Release\net6.0-windows\ViceLauncher.exe --selftest   # expect ALL PASS
```

Linux (sync changed files to the `vps` host, tree at `/tmp/vl-build3`):

```bash
python3 -m compileall -q linux/vicelauncher
PYTHONPATH=linux XDG_DATA_HOME=/tmp/vl-data-selftest HOME=/tmp/vl-home2 \
  python3 -c 'from vicelauncher.services.selftest import run; raise SystemExit(run())'
# expect ALL PASS
HOME=/tmp/vl-home2 XDG_DATA_HOME=/tmp/vl-smoke-data GSK_RENDERER=cairo \
  VICELAUNCHER_SMOKE_SECONDS=10 timeout 30s xvfb-run -a -s "-screen 0 1600x1000x24" \
  dbus-run-session -- /tmp/vl-build3/vicelauncher   # expect smoke: OK
```

The Linux client is meant to be 1:1 Windows UI parity, except explicit platform-specific
behaviour (for example the PC-aware gold outline). Keep changes minimal and run the matching
client's selftest after touching either client.

## Working rules

- You may launch and view the app on the user's PC to verify your work, but start it minimized and
  keep it minimized so it doesn't steal focus or disrupt their desktop. Don't automate their input
  or close their other windows.
- Background/Linux helpers must be silent (no screenshot popups, no focus stealing). Linux session
  screenshots use only `grim`, `spectacle -b -n -o`, `scrot` or `import`; never `gnome-screenshot`.
- Test builds for the user are unlisted links, not releases.
- Release gate: only push commits/tags, publish site changes, cut a release or launch the GUI when the
  user's latest message explicitly asks for that action. General instructions like "fix everything" or
  "do all that" are not release permission — ask before pushing.
- When releasing: bump the version consistently in `src/ViceLauncher.csproj`, `board/server.py`,
  `site/download.html`, `site/index.html`, `site/privacy.html`; add `.github/release-notes/<v>.md`;
  push `main`, then push tag `v<version>` to trigger the Release workflow.

## Session workflow

- Start each unrelated task in a fresh chat with a short handoff (a few lines): repo + commit, what is
  done, next steps, constraints. Don't paste old transcripts. When a chat is getting long or has had
  two failed corrections on the same issue, stop and write a short handoff for a fresh chat.
- Before overhauls, give a plan and wait for GO. State Goal / Context / Constraints / Done when; number
  multi-part asks and batch visual defects into one screenshot + numbered list per test pass.
- Delegate broad read-only searches, audits and reviews to a scoped subagent (`explorer`, `oracle` or
  `designer`) and keep its result short; don't run large exploration inline in a long chat or start
  overlapping reviewers.
- Run the verify commands above and report one result line per check. Point to log paths or short
  excerpts; don't dump full build or test output.

## GitHub issues (configured)

- `gh` CLI is installed on this PC and authenticated as `LuckyHead11` (repo scope). OpenChamber's
  GitHub integration is connected to that gh CLI account.
- From the repo or any terminal:

```powershell
gh issue list --repo LuckyHead11/ViceLauncher --state open
gh issue view <number> --repo LuckyHead11/ViceLauncher
gh issue create --repo LuckyHead11/ViceLauncher --title "..." --body "..."
gh issue comment <number> --repo LuckyHead11/ViceLauncher --body "..."
gh issue close <number> --repo LuckyHead11/ViceLauncher --reason completed
```

OpenChamber's project knowledge panel also holds a project guide note. Fix verified issues, note the
fix and release link in a comment, then close them.
