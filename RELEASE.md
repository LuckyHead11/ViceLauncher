# Release checklist

Nothing here has been run. This is the order to do it in, on the day it is authorised — no push,
no tag, no upload before then.

## Before anything

- [ ] The version in `src/ViceLauncher.csproj`, `installer/PortWatchVI.iss` and the Linux fallback in
      `linux/vicelauncher/__init__.py` is the one being shipped.
- [ ] `dotnet build src/ViceLauncher.csproj -c Release` is clean, and `ViceLauncher.exe --selftest` says `ALL PASS`.
- [ ] `python -m compileall linux` is clean, every UI module imports against the stub `gi`
      package, and the Python self-test ends at the usual Windows-only failures.
- [ ] `python board/selftest.py` says `ALL PASS`.
- [ ] No personal data in the tree: no absolute dev paths, no server address, no names.
- [ ] `git status` is clean and the working tree is what is about to ship.

## The board

- [ ] The API is up, `/api/health` answers, and the database is empty or intentionally seeded.
- [ ] The vhost no longer carries the test allowlist or the test login, if the board is to be
      public.
- [ ] `https://luckyhead11.github.io/ViceLauncher/` loads from a connection that is not the owner's.
- [ ] A review posted by hand appears on the board and is refused a second time the same day.

## The app

- [ ] Close the running launcher: the build and the installer both fail while it holds the exe.
- [ ] `dotnet publish src/ViceLauncher.csproj` (or the existing release script) produces the portable folder, then zip it
      **with `portable.txt`** beside the exe so it keeps its data next to itself.
- [ ] Build the Inno setup from `installer/PortWatchVI.iss`.
- [ ] Install the setup locally, launch it, and check the card, a review and the consent prompt.

## GitHub

- [ ] Push `main`.
- [ ] Tag the version.
- [ ] Create the release, attach the Windows zip and setup, and let the Linux workflow attach the
      AppImage, `.tar.gz`, `.zip`, `.deb` and `.rpm`.
- [ ] Wait for the Linux workflow to attach its assets, then download and check them.
- [ ] Switch on Pages (Settings → Pages → Source: GitHub Actions) if the board is going public;
      the `site` workflow deploys `site/` on the next push that touches it.

## After

- [ ] Install the published build over the working one and confirm it still runs.
- [ ] Watch the board for an hour: heartbeats, the OS split, and one review landing.
