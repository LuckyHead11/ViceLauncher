# The Vice Board's server

The numbers behind <https://luckyhead11.github.io/ViceLauncher>. Python 3 standard library and one SQLite
file — no dependencies, no framework, no build step. It answers the heartbeat, the board, reviews,
shared sessions and their screenshots, the hardware summary and the history.

## What it promises, in code

- The only identifier is a random install id the launcher makes for itself. Nothing is derived
  from a machine, a name or a network.
- No access log. `server.py` never reads `X-Forwarded-For`, so the process cannot see an
  address even if it wanted to.
- An install nobody has seen for 90 days is deleted (`prune`).
- One review per install, per port, per UTC day, enforced by a unique index rather than by the
  client.

## Run it locally

```sh
VICEBOARD_DB=/tmp/board.db VICEBOARD_PORT=8790 python3 board/server.py
curl -s localhost:8790/api/health
curl -s localhost:8790/api/board
```

The site's script takes an `api` query parameter, so a local copy of `site/` can talk to a local
server: `http://localhost:8000/?api=http://localhost:8790`.

Self-test (rules only, no network):

```sh
python3 board/selftest.py
```

## Endpoints

| Method | Path | Body | Answer |
|---|---|---|---|
| POST | `/api/heartbeat` | `{install, version, os, port?, name?, gpu?, playtime?, cpu?, ram_gb?, pc_gpu?, distro?, mods?}` | `204` |
| GET | `/api/board` | — | counts, per-port rows, review summary, recent reviews |
| POST | `/api/review` | verdict, reached, fps?, resolution?, issues, cpu, ram_gb, gpu, os, version, build? | `201`, `409` with `next_allowed` if already today |
| GET | `/api/reviews?port=<id>` | — | the last 50 reviews of one port |
| POST | `/api/session` | a session report, plus `screenshots: [{at, image}]` (up to five base64 JPEG/PNG) | `201` |
| GET | `/api/sessions?port=<id>&limit=60` | — | recent shared sessions and per-port totals |
| GET | `/api/session/<sid>` | — | one session with bands, samples, notes and `shots` |
| GET | `/api/session/<sid>/shot/<n>` | — | one stored screenshot |
| GET | `/api/mods` | — | the mods on PortWatch's list, with players and testers' reports per port |
| GET | `/api/hardware` | — | cards, processors, memory and distributions, aggregated |
| GET | `/api/history?hours=24` | — | the last N hours as a dense grid of counts |
| GET | `/api/health` | — | `{ok: true}` |

`os` is `windows` or `linux`. `reached` is one of `menu`, `prologue`, `ingame`, `mission`.
`issues` is a comma list from `crash, fps, stutter, black, missing, stretched, lighting, audio,
controller, loading`. A resolution must look like `1920x1080`.

## History

One point is written every five minutes into `snapshot` (launchers online, in a port, Windows,
Linux) and `port_snapshot` (how many were in each port). Points are kept for 30 days. Missing
slots stay null, so a chart can tell its own downtime from a quiet night.

The timer does it even when nobody is using the board:

```
/etc/systemd/system/viceboard-snapshot.service   # python3 server.py --snapshot
/etc/systemd/system/viceboard-snapshot.timer     # OnCalendar=*:0/5
```

`/api/history?hours=24` returns `step`, `from`, `to`, `at` (the slot timestamps), `online`,
`playing`, `windows`, `linux`, `placeholders` (slots where a lone zero playing count was a
collection gap, labelled "No play counts"), and one entry per port with its series and its
`uptime` — the share of recorded slots that had at least one person in it. `hours` is capped at
720 (one month, the Activity page's `1M` tag). `/api/history?full=1` (or `?hours=full`) starts at
the earliest snapshot still kept instead of a fixed rolling window; the Activity page fetches that
once and switches between 6 h, 24 h, 3 d, 7 d, 1M and Full data in the browser.

## How it is deployed

- `/srv/viceboard/app/server.py` — owned by the `viceboard` system user, mode 640.
- `/srv/viceboard/site` — the static page, served by nginx.
- `/var/lib/viceboard/board.db` — the database, mode 600.
- `viceboard.service` — bound to `127.0.0.1:8790`, `ProtectSystem=strict`, `ProtectHome=yes`,
  `PrivateTmp=yes`, `NoNewPrivileges=yes`, `RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX`.
- nginx proxies `/api/` to it over loopback and rate-limits each address to 60 requests a
  minute. The vhost keeps no access log.

Deploying an update:

```sh
scp board/server.py <server>:/tmp/server.py
ssh <server> 'install -o viceboard -g viceboard -m 640 /tmp/server.py \
  /srv/viceboard/app/server.py && systemctl restart viceboard'
```

The schema is created on start, and `init_db` adds any column an older database is missing, so
an update never needs a migration step by hand.

## Backing up

```sh
sqlite3 /var/lib/viceboard/board.db ".backup '/var/backups/viceboard-$(date +%F).db'"
```

## The static page

`site/` is plain HTML, CSS and JS with no build step. `site/index.html` is the board,
`port.html?id=…` one port, `privacy.html` every field that is sent, `download.html` the
downloads. `.github/workflows/pages.yml` publishes that folder to GitHub Pages once the workflow
is on the default branch.
