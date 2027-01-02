"""Self-test for the board's rules. No network, no real database.

    python board/selftest.py
"""
from __future__ import annotations

import os
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import server  # noqa: E402

FAILS = 0


def check(name: str, condition: bool, detail: str = "") -> None:
    global FAILS
    if condition:
        print(f"PASS  {name}" + (f"  :: {detail}" if detail else ""))
    else:
        FAILS += 1
        print(f"FAIL  {name}" + (f"  :: {detail}" if detail else ""))


def raises(fn, status: int) -> str:
    try:
        fn()
    except server.Bad as bad:
        return "" if bad.status == status else f"status {bad.status}, wanted {status}"
    return "no error raised"


def fresh() -> "server.sqlite3.Connection":
    path = os.path.join(tempfile.mkdtemp(), "board.db")
    server.init_db(path)
    return server.connect(path)


def beat(conn, now, install="install-aaaaaa", port=None, name=None, gpu=None, os_name="windows",
         distro=None, cpu=None, ram_gb=None, pc_gpu=None, custom=False, deck=False, run_seconds=0, mods=None):
    body = {"install": install, "version": "1.2.0", "os": os_name}
    if deck:
        body["deck"] = True
    if port:
        body.update({"port": port, "name": name or port, "gpu": gpu or ""})
        if run_seconds:
            body["run_seconds"] = run_seconds
        if custom:
            body["custom"] = True
    if mods is not None:
        body["mods"] = mods
    if distro:
        body["distro"] = distro
    if cpu:
        body["cpu"] = cpu
    if ram_gb:
        body["ram_gb"] = ram_gb
    if pc_gpu:
        body["pc_gpu"] = pc_gpu
    server.heartbeat(conn, body, now)



def port_row(data, pid: str) -> dict:
    for port in data["ports"]:
        if port["id"] == pid:
            return port
    raise SystemExit("no port " + pid + " on the board")


def main() -> int:
    # The tests must not depend on what other sites publish today.
    server.buildwatch = lambda: {}
    raw_mods = [
        {"id": "vise", "name": "VISE", "category": "hooks", "repo": "a/vise", "gh": {"stars": 5},
         "works": [{"build": "cnf", "yes": 3, "n": 4}, {"build": "larpcity", "yes": 2, "n": 2, "dev": True}]},
        {"id": "trainer", "name": "Trainer", "category": "menus", "repoUrl": "javascript:x",
         "works": [{"build": "darner", "yes": 9, "n": 9}]},
        {"id": "rival", "name": "Rival", "category": "launchers", "works": []},
    ]
    listed = [row for row in map(server._mod_row, raw_mods) if row]
    server.mod_list = lambda: listed
    now = 1_764_460_800  # a fixed clock: 2025-11-30T00:00:00Z

    conn = fresh()
    empty = server.board(conn, now)
    check("an empty board is zero everywhere", empty["online"] == 0 and empty["playing"] == 0)
    check("but it still lists every port the launcher ships",
          {str(p.get("id")) for p in server.SHIPPED} <= {p["id"] for p in empty["ports"]}
          and all(p["playing"] == 0 for p in empty["ports"]),
          "%d shipped, %d on the board" % (len(server.SHIPPED), len(empty["ports"])))
    check("and the total playtime the front page counts", empty.get("played") == 0, str(empty.get("played")))

    beat(conn, now)
    got = server.board(conn, now)
    check("one heartbeat is one online install", got["online"] == 1 and got["installs"] == 1)

    beat(conn, now + 5 * 60, port="darner", name="Darner", gpu="NVIDIA")
    got = server.board(conn, now + 5 * 60)
    check("a playing install is counted as playing", got["playing"] == 1, str(got["playing"]))
    row = port_row(got, "darner")
    check("the port carries its name and family", row["name"] == "Darner" and row["gpu"] == "NVIDIA")
    check("the port's playing count follows", row["playing"] == 1 and row["online"] == 1)

    beat(conn, now + 6 * 60, port="darner", name="Renamed By A Stranger", gpu="AMD")
    row = port_row(server.board(conn, now + 6 * 60), "darner")
    check("the first name wins", row["name"] == "Darner", row["name"])
    check("so does the first family", row["gpu"] == "NVIDIA", row["gpu"])

    systems = server.board(conn, now + 6 * 60)["systems"]
    check("windows and linux are counted apart",
          systems["windows"]["online"] == 1 and systems["linux"]["online"] == 0, str(systems))
    beat(conn, now + 6 * 60, install="install-bbbbbb", os_name="linux")
    systems = server.board(conn, now + 6 * 60)["systems"]
    check("a linux install lands on the linux side", systems["linux"]["online"] == 1, str(systems))
    check("and the two sides add up",
          systems["windows"]["online"] + systems["linux"]["online"] == 2, str(systems))

    # a Mac counts on its own side, in the totals, in its port and in the record of the hour
    beat(conn, now + 6 * 60, install="install-macmac", os_name="macos", port="winmac",
         name="WinMac", gpu="Apple", cpu="Apple M5 Pro", ram_gb=24, pc_gpu="Apple M5 Pro")
    got = server.board(conn, now + 6 * 60)
    check("a Mac is counted as a Mac",
          got["systems"]["macos"] == {"online": 1, "installs": 1}
          and got["systems"]["windows"]["online"] == 1, str(got["systems"]))
    row = port_row(got, "winmac")
    check("a Mac port shows its system and its players",
          row["system"] == "macos" and row["players"] == {"windows": 0, "linux": 0, "macos": 1}, str(row))
    hw = server.hardware(conn)
    check("a Mac is filed under Apple",
          hw["os"]["macos"] == 1 and hw["families"][0]["name"] == "Apple", str(hw["families"]))
    check("the record of the hour has Macs",
          "macos" in server.history(conn, now + 6 * 60, 1))
    conn.execute("DELETE FROM install WHERE id = 'install-macmac'")
    for table in ("install_port", "install_day"):
        conn.execute(f"DELETE FROM {table} WHERE install_id = 'install-macmac'")
    conn.commit()

    # a Linux report carries its distribution, and one machine counts once
    beat(conn, now + 6 * 60, install="install-bbbbbb", os_name="linux",
         port="darner", name="Darner", gpu="NVIDIA", distro="Arch Linux")
    row = port_row(server.board(conn, now + 6 * 60), "darner")
    check("a Linux report names its distribution once",
          row["distros"] == [{"name": "Arch Linux", "count": 1}], str(row["distros"]))
    beat(conn, now + 6 * 60, install="install-bbbbbb", os_name="linux",
         port="darner", name="Darner", gpu="NVIDIA", distro="Arch Linux")
    row = port_row(server.board(conn, now + 6 * 60), "darner")
    check("the same machine is still one report",
          row["distros"] == [{"name": "Arch Linux", "count": 1}], str(row["distros"]))

    # The hardware is sent with every heartbeat, so a launcher that never reviewed still counts.
    beat(conn, now + 6 * 60, install="install-cccccc", port="darner", name="Darner",
         gpu="NVIDIA", cpu="Ryzen 9 7900", ram_gb=32, pc_gpu="RTX 5070")
    row = port_row(server.board(conn, now + 6 * 60), "darner")
    check("a heartbeat puts its hardware on the port",
          row["hardware"]["gpu"][:1] == [{"name": "RTX 5070", "count": 1}], str(row["hardware"]))
    hw = server.hardware(conn)
    check("the hardware page counts every machine with hardware",
          hw["machines"] == 1 and hw["gpus"] == 1 and hw["cpus"] == 1, str(hw["machines"]))
    check("and lists the card behind the machines",
          hw["gpu"][0]["name"] == "RTX 5070" and hw["gpu"][0]["machines"] == 1, str(hw["gpu"][:1]))
    check("the machines are split by OS",
          hw["os"]["windows"] == 1 and hw["os"]["linux"] == 0, str(hw["os"]))
    check("the card is filed under its family",
          hw["families"][0]["name"] == "NVIDIA", str(hw["families"][:1]))
    check("coverage counts ports against the catalogue",
          hw["coverage"]["total"] == len(server.catalogue()), str(hw["coverage"]))

    later = now + 17 * 60  # eleven minutes after the last heartbeat, which was at +6
    got = server.board(conn, later)
    check("a heartbeat older than ten minutes is offline", got["online"] == 0)
    check("and no longer playing", got["playing"] == 0)
    check("the installs still count as known", got["installs"] == 3)

    # --- reviews ---
    body = {"install": "install-aaaaaa", "port": "darner", "verdict": 4,
            "fps": 58, "resolution": "1920x1080", "issues": "stutter,crash,banana",
            "cpu": "Ryzen 7 5800X", "ram_gb": 32, "gpu": "RTX 3070", "os": "windows",
            "version": "1.2.0", "build": "abc123", "reached": "ingame"}
    answer = server.review(conn, body, now + 7 * 60)
    check("a review is accepted", "next_allowed" in answer)
    check("the next one waits for tomorrow",
          answer["next_allowed"] == server.next_day_epoch(now + 7 * 60),
          str(answer["next_allowed"]))

    got = port_row(server.board(conn, now + 7 * 60), "darner")
    check("the review counts on the port", got["reviews"] == 1)
    check("the mean verdict is one decimal", got["verdict"] == 4.0, str(got["verdict"]))
    check("only known issues are tallied",
          got["issues"] == {"stutter": 1, "crash": 1}, str(got["issues"]))

    problem = raises(lambda: server.review(conn, body, now + 8 * 60), 409)
    check("a second review the same day is refused with 409", problem == "", problem)

    tomorrow = now + 24 * 60 * 60
    server.review(conn, body, tomorrow)
    check("tomorrow it is allowed again", True)

    problem = raises(lambda: server.review(conn, {**body, "verdict": 9}, tomorrow + 60), 400)
    check("a verdict outside 1..5 is refused", problem == "", problem)

    problem = raises(lambda: server.review(conn, {**body, "reached": "orbit"}, tomorrow + 60), 400)
    check("an unknown stage is refused", problem == "", problem)

    problem = raises(lambda: server.review(conn, {**body, "port": "never-seen"}, tomorrow + 60), 422)
    check("a review of an unknown port is refused", problem == "", problem)

    problem = raises(lambda: server.review(conn, {**body, "install": "install-zzzzzz"}, tomorrow + 60), 422)
    check("a review from an unknown install is refused", problem == "", problem)

    problem = raises(lambda: server.heartbeat(conn, {"install": "x", "os": "windows"}, now), 400)
    check("a too-short install id is refused", problem == "", problem)

    problem = raises(lambda: server.heartbeat(
        conn, {"install": "install-aaaaaa", "os": "amiga"}, now), 400)
    check("an unknown os is refused", problem == "", problem)

    got = server.reviews(conn, "darner")
    check("reviews come back newest first",
          [r["at"] for r in got["reviews"]] == sorted((r["at"] for r in got["reviews"]), reverse=True))
    check("a review never carries the install id",
          "install" not in got["reviews"][0] and "install_id" not in got["reviews"][0])
    check("the review keeps the machine that sent it",
          got["reviews"][0]["cpu"] == "Ryzen 7 5800X" and got["reviews"][0]["gpu"] == "RTX 3070")
    check("and says how far the build got", got["reviews"][0]["reached"] == "ingame",
          str(got["reviews"][0]["reached"]))

    # --- custom runners ---
    # Four people is a private experiment: counted, never named on the board.
    for n in range(4):
        beat(conn, now + 20 * 60 + n, install=f"custom-{n:04d}", port="my-runner",
             name="My Runner", custom=True)
    got = server.board(conn, now + 20 * 60 + 4)
    check("custom players are counted", got["custom"]["players"] >= 1, str(got["custom"]))
    check("a small custom runner is not listed",
          all(p["id"] != "my-runner" for p in got["ports"]))
    beat(conn, now + 21 * 60, install="custom-0004", port="my-runner", name="My Runner", custom=True)
    got = server.board(conn, now + 21 * 60)
    check("five made-up installs do not put a name on the board",
          all(p["id"] != "my-runner" for p in got["ports"]))
    check("the hardware page does not name a private runner",
          all(p["id"] != "my-runner" for p in server.hardware(conn)["ports"]))
    server.APPROVED_CUSTOM = server.APPROVED_CUSTOM | {"my-runner"}
    got = server.board(conn, now + 21 * 60)
    row = port_row(got, "my-runner")
    check("five people put an approved custom runner on the board", row["custom"] is True and not row["shipped"])
    check("the board says how many are on custom runners", got["custom"]["players"] == 5,
          str(got["custom"]))

    # A custom runner named after a shipped port is that port under an old id, not a new one.
    for n in range(5):
        beat(conn, now + 22 * 60 + n, install=f"dup-{n:04d}", port="larpcity",
             name="larpcity", custom=True)
    got = server.board(conn, now + 22 * 60 + 5)
    check("a custom runner named after a shipped port is not a second port",
          all(p["id"] != "larpcity" for p in got["ports"]) and got["custom"]["players"] == 5,
          str(got["custom"]))
    check("a taken-down port is marked gone on the board",
          port_row(server.board(conn, now + 23 * 60), "dexnom")["gone"] is True)

    # --- history ---
    made = server.snapshot(conn, now + 30 * 60)
    check("a snapshot writes one point", made)
    check("the same five minutes are not written twice",
          server.snapshot(conn, now + 30 * 60) is False)
    beat(conn, now + 44 * 60, port="darner", name="Darner", gpu="NVIDIA")
    server.snapshot(conn, now + 45 * 60)

    got = server.history(conn, now + 45 * 60, 2)
    check("the history is a dense grid",
          len(got["at"]) == len(got["online"]) == 25, str(len(got["at"])))
    check("a slot with nothing recorded is null", got["online"][0] is None)
    check("the newest slot carries the count", got["online"][-1] == 1, str(got["online"][-1]))
    check("the window starts where asked",
          got["at"][-1] - got["at"][0] == 2 * 3600)
    port = next(p for p in got["ports"] if p["id"] == "darner")
    check("the port series says who was in it", port["playing"][-1] == 1, str(port["playing"]))
    check("uptime is the share of slots someone was in it",
          port["uptime"] == 0.5, str(port["uptime"]))
    check("every series is as long as the grid",
          all(len(p["playing"]) == len(got["at"]) for p in got["ports"]))
    seen = {v["name"]: v["online"] for v in got["versions"]}
    check("history counts open launchers by version",
          list(seen) == ["1.2.0"] and seen["1.2.0"][-1] == got["online"][-1]
          and seen["1.2.0"][0] is None, str(seen))

    # Full data starts at the earliest kept snapshot and includes every recorded slot.
    old_at = now - 4 * 3600
    check("a snapshot can be filed for an earlier slot", server.snapshot(conn, old_at))
    full = server.history(conn, now + 45 * 60, 1, full=True)
    check("full history starts at the earliest snapshot",
          full["from"] == old_at - (old_at % server.SNAPSHOT_STEP)
          and full["at"][0] == full["from"] and full["at"][-1] == full["to"]
          and len(full["at"]) == 58, f"{full['from']} {len(full['at'])}")
    check("full history keeps the same grid step",
          all(full["at"][i + 1] - full["at"][i] == server.SNAPSHOT_STEP for i in range(len(full["at"]) - 1)))
    at = {t - full["from"]: v for t, v in zip(full["at"], full["online"])}
    check("a point from the quarter hour days fills its quarter hour, and no more",
          at[0] is not None and at[300] == at[600] == at[0] and at[900] is None, str(list(at.values())[:5]))
    clamped = server.history(conn, now + 45 * 60, 99999)
    check("a range past a month is clamped to 1M",
          clamped["hours"] == server.MAX_HOURS
          and len(clamped["at"]) == server.MAX_HOURS * 12 + 1, str(clamped["hours"]))

    # Playing and online use the same ten-minute window, so a short board outage is not a zero.
    short = fresh()
    beat(short, now, install="install-gapaaa", port="darner", name="Darner")
    six = server.board(short, now + 6 * 60)
    check("a six-minute-old playing heartbeat still counts as online and playing",
          six["online"] == 1 and six["playing"] == 1, f"{six['online']} {six['playing']}")

    # A lone zero playing point between normal points is a collection gap, not real activity.
    gap_conn = fresh()
    gap_base = ((now + 3600) // server.OLD_STEP) * server.OLD_STEP
    for at, online, playing in [(gap_base, 3, 1), (gap_base + 300, 3, 0), (gap_base + 600, 3, 1)]:
        gap_conn.execute(
            "INSERT INTO snapshot (at, online, playing, windows, linux, macos, custom)"
            " VALUES (?, ?, ?, ?, ?, ?, ?)", (at, online, playing, 3, 0, 0, 0))
        gap_conn.execute("INSERT INTO version_snapshot (at, version, online) VALUES (?, ?, ?)",
                         (at, "1.2.0", online))
        if playing:
            gap_conn.execute("INSERT INTO port_snapshot (at, port, playing) VALUES (?, ?, ?)",
                             (at, "darner", playing))
    gap_conn.commit()
    gap_hist = server.history(gap_conn, gap_base + 600, 1)
    gi = gap_hist["at"].index(gap_base + 300)
    check("a lone zero playing point becomes a placeholder",
          gap_hist["playing"][gi] is None and gap_hist["online"][gi] == 3
          and gap_hist["placeholders"] == [{
              "at": gap_base + 300, "label": "No play counts",
              "text": "The board did not record who was in a port at this time."}],
          f"{gap_hist['playing'][gi]} {gap_hist.get('placeholders')}")
    gap_port = next(p for p in gap_hist["ports"] if p["id"] == "darner")
    check("the port series bridges the placeholder too",
          gap_port["playing"][gi] is None and gap_port["playing"][gi - 1] == 1
          and gap_port["playing"][gi + 1] == 1, str(gap_port["playing"][max(0, gi - 2):gi + 3]))

    # --- text handling ---
    check("control characters are stripped", server.text("a\x00b\nc", 10, "x") == "abc")
    check("text is capped", len(server.text("x" * 500, 120, "x")) == 120)
    check("the day is UTC", server.day_of(0) == "1970-01-01", server.day_of(0))

    # --- repositories (the launcher's rule, so a mirror port matches too) ---
    check("a GitHub link is owner/name",
          server.repo_of("https://github.com/o/r") == "o/r")
    check("a mirror forge keeps its host",
          server.repo_of("https://git.gtahub.st/o/r/releases") == "git.gtahub.st/o/r")
    check("a forum link is not a repository",
          server.repo_of("https://discord.gg/abc") == "" and server.repo_of("") == "")
    check("a Gitea mirror path matches its GitHub pair",
          server.repo_identity("git.gtahub.st/gimzzy/GimzzyLarp") == "gimzzy/gimzzylarp"
          and server.repo_identity("https://git.gtahub.st/github/lobomfz--VIctory-xmem")
          == "lobomfz/victory-xmem"
          and server.repo_identity("https://github.com/gimzzy/GimzzyLarp") == "gimzzy/gimzzylarp",
          server.repo_identity("git.gtahub.st/gimzzy/GimzzyLarp"))

    # --- the catalogue's tracker matching (the project was renamed to larpcity, #108) ---
    def catalogue_rules():
        larpcity = {"id": "larpcity", "name": "larpcity", "gpu": "NVIDIA",
                    "repo": "gamingwithhomie/larp", "score": 93, "verified": True}
        new = {"id": "newport", "name": "NewPort", "gpu": "AMD", "repo": "x/newport",
               "score": 50, "verified": False}
        saved = (server.SHIPPED, server.buildwatch)
        server.SHIPPED = [{"id": "cnf", "name": "Larpcity", "buildwatch": "larpcity",
                           "gpu": "NVIDIA", "repo": "larpcity/larp", "score": 0,
                           "verified": False, "source": "buildwatch"}]
        server.buildwatch = lambda: {
            "projects": [larpcity, new],
            "by_repo": {larpcity["repo"]: larpcity, new["repo"]: new},
            "by_slug": {larpcity["id"]: larpcity, new["id"]: new},
        }
        try:
            rows = {row["id"]: row for row in server.catalogue()}
            check("a renamed tracker project still updates the port it belongs to",
                  rows.get("cnf", {}).get("score") == 93 and rows["cnf"]["name"] == "Larpcity",
                  str(rows.get("cnf")))
            check("the renamed project is not listed twice",
                  "larpcity" not in rows and "buildwatch" not in rows["cnf"],
                  str(sorted(rows)))
            check("a tracker project we do not ship still appears",
                  rows.get("newport", {}).get("score") == 50, str(rows.get("newport")))
        finally:
            server.SHIPPED, server.buildwatch = saved

    catalogue_rules()

    # A shipped port is never a custom runner, even when an older launcher reported it that way.
    def shipped_not_custom():
        conn = fresh()
        beat(conn, 0, port="cnf", name="CNF", custom=True)
        row = conn.execute("SELECT custom FROM port WHERE id = 'cnf'").fetchone()
        check("a shipped port is never marked a custom runner",
              row is not None and row[0] == 0, str(tuple(row)) if row else "no row")

    shipped_not_custom()

    # Short port ids are real: cnf, jaxe, leila. The board used to require six characters and
    # rejected their heartbeats and reviews as invalid ids.
    check("a short port id is accepted", server.ident("cnf", "port", minimum=1) == "cnf")
    check("an id with a space is still refused",
          raises(lambda: server.ident("a b", "port", minimum=1), 400) == "")

    # A shared session is stored, listed, opened and served back with its screenshot.
    def sessions():
        conn = fresh()
        now = 1_764_460_800
        beat(conn, now, port="darner", name="Darner", gpu="NVIDIA")
        body = {
            "install": "install-aaaaaa", "id": "20261206-200000", "port": "darner",
            "name": "Darner", "build": "v1.1.12", "gpu": "NVIDIA",
            "machine": "RTX 5070 · Ryzen 5 · 31 GB", "started": now, "seconds": 1800,
            "measured": 1680, "avg": 27.4, "median": 28.1, "low5": 22.0, "low1": 18.3,
            "frames": 46000, "peak_working_set": 12_000_000_000, "peak_ram": 78.2,
            "peak_vram": 10.3, "avg_cpu": 42.0, "bands": [{"label": "<15", "seconds": 10, "percent": 0.6}],
            "samples": [{"t": 121, "fps": 28}], "notes": ["dlss on"], "version": "2.3.8",
        }
        answer = server.share_session(conn, body, now)
        check("a session is stored", len(answer.get("sid", "")) > 0, str(answer))
        listing = server.list_sessions(conn)
        check("and listed with its statistics",
              listing["total"] == 1 and listing["ports"][0]["runs"] == 1
              and listing["ports"][0]["peak_mem"] == 12_000_000_000, str(listing["ports"][:1]))
        check("the report remembers its system and playtime",
              listing["played"] == 1800
              and listing["systems"] == {"windows": 1, "linux": 0, "macos": 0}
              and listing["ports"][0]["played"] == 1800
              and listing["ports"][0]["systems"] == {"windows": 1, "linux": 0, "macos": 0},
              str(listing))
        detail = server.session_detail(conn, answer["sid"])
        check("the detail carries bands and samples",
              len(detail["bands"]) == 1 and len(detail["samples"]) == 1
              and detail["has_shot"] is False
              and detail["os"] == "windows" and detail["whole"] is False, str(detail))

        body["avg"] = 30.0
        server.share_session(conn, body, now)
        check("re-sharing updates the same session",
              server.list_sessions(conn)["total"] == 1
              and server.session_detail(conn, answer["sid"])["avg"] == 30.0)

        linux = dict(body, id="20261206-210000", os="linux", whole=True, avg=0)
        server.share_session(conn, linux, now)
        mixed = server.list_sessions(conn)
        check("a Linux report and a Windows one share the board",
              mixed["total"] == 2 and mixed["systems"] == {"windows": 1, "linux": 1, "macos": 0}
              and mixed["ports"][0]["runs"] == 2
              and mixed["ports"][0]["systems"] == {"windows": 1, "linux": 1, "macos": 0},
              str(mixed["ports"][:1]))

        check("an unknown install is refused",
              raises(lambda: server.share_session(conn, {**body, "install": "nope-nope"}, now), 422) == "")
        check("an unknown port is refused",
              raises(lambda: server.share_session(conn, {**body, "port": "nope"}, now), 422) == "")

        png = ("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGA"
               "hKmMIQAAAABJRU5ErkJggg==")
        server.share_session(conn, {**body, "screenshot": png}, now)
        detail = server.session_detail(conn, answer["sid"])
        data, kind = server.session_shot(conn, answer["sid"])
        check("a shared screenshot is served back",
              detail["has_shot"] and kind == "image/png" and data.startswith(b"\x89PNG"))

        gallery = dict(body, screenshots=[
            {"at": 90, "image": png}, {"at": 600, "image": png}, {"at": 1200, "image": png}])
        server.share_session(conn, gallery, now)
        detail = server.session_detail(conn, answer["sid"])
        check("a gallery of screenshots is stored with its times",
              len(detail["shots"]) == 3 and detail["has_shot"] and detail["shots"][1]["at"] == 600,
              str(detail["shots"]))
        data, kind = server.session_shot_at(conn, answer["sid"], 2)
        check("a gallery frame is served by its position",
              kind == "image/png" and data.startswith(b"\x89PNG"))
        room = server.SESSION_SHOT_BYTES
        server.SESSION_SHOT_BYTES = 100
        check("screenshots stop when the disk share is used up",
              raises(lambda: server.share_session(conn, gallery, now), 507) == ""
              and server.share_session(conn, body, now)["sid"] == answer["sid"])
        server.SESSION_SHOT_BYTES = room
        check("a graph that is too long is refused, not cut",
              raises(lambda: server.share_session(
                  conn, {**body, "samples": [{"note": "x" * 300}] * 900}, now), 413) == "")
        check("an endless number is a bad request",
              raises(lambda: server.number(float("inf"), "n", 0, 9), 400) == "")
        beat(conn, now, port="secret-runner", name="Secret", custom=True)
        private = server.share_session(
            conn, {**body, "id": "20261206-220000", "port": "secret-runner", "name": "Secret"}, now)
        check("a session of a private runner does not name it",
              "ecret" not in str(server.list_sessions(conn))
              and server.session_detail(conn, private["sid"])["name"] == "Custom runner")
        check("more than five frames are refused",
              raises(lambda: server.share_session(
                  conn, {**body, "screenshots": [{"at": 0, "image": png}] * 6}, now), 400) == "")
        check("a frame that is not an image is refused",
              raises(lambda: server.share_session(
                  conn, {**body, "screenshots": [{"at": 0, "image": "aGVsbG8="}]}, now), 400) == "")

        server.share_session(conn, dict(body, screenshots=[]), now)
        cleared = server.session_detail(conn, answer["sid"])
        check("an empty gallery clears the old frames",
              cleared["shots"] == [] and cleared["has_shot"] is False, str(cleared["shots"]))

    sessions()

    # Steam Deck, one run's length and retention all come from the same heartbeat. These run last
    # because they add installs and move the day, which the earlier counts expect not to change.
    beat(conn, now + 7 * 60, install="install-deck01", port="darner", deck=True)
    beat(conn, now + 8 * 60, install="install-deck01", port="darner", run_seconds=1800)
    decked = server.board(conn, now + 8 * 60)
    check("a Steam Deck heartbeat is counted",
          decked["deck"]["online"] == 1 and decked["deck"]["total"] == 1, str(decked["deck"]))
    check("a finished run records its length",
          decked["runs"]["count"] >= 1 and 29 <= decked["runs"]["avg_minutes"] <= 31, str(decked["runs"]))
    check("the port carries its average run",
          29 <= (port_row(decked, "darner")["avg_session"] or 0) <= 31,
          str(port_row(decked, "darner")["avg_session"]))
    check("today's unique launchers are counted",
          decked["today"] == len({row["install_id"] for row in
                                  conn.execute("SELECT install_id FROM install_day")}),
          str(decked["today"]))
    check("today splits into new and returning",
          decked["retention"]["new_today"] + decked["retention"]["returning"]
          == decked["retention"]["active_today"],
          str(decked["retention"]))
    check("a first-day launcher is new, not returning",
          decked["retention"]["new_today"] == decked["retention"]["active_today"]
          and decked["retention"]["returning"] == 0, str(decked["retention"]))
    next_day = now + 86400
    beat(conn, next_day, install="install-deck01")
    beat(conn, next_day + 60, install="install-newday", port="darner")
    later = server.board(conn, next_day + 60)
    check("a player back on another day is returning",
          later["retention"]["active_today"] == 2 and later["retention"]["returning"] == 1,
          str(later["retention"]))
    check("and a launcher seen for the first time is new",
          later["retention"]["new_today"] == 1, str(later["retention"]))
    check("new and returning add up to active today",
          later["retention"]["new_today"] + later["retention"]["returning"]
          == later["retention"]["active_today"], str(later["retention"]))

    # The site's own page views: one per view, filed under its UTC day, dense when read back.
    server.add_view(conn, now)
    server.add_view(conn, now + 60)
    server.add_view(conn, next_day)
    views = server.site_views(conn, next_day, 3)
    check("a page view lands on its UTC day", views["today"] == 1 and len(views["days"]) == 3,
          str(views["days"]))
    check("the day before keeps its own count", views["days"][-2]["views"] == 2, str(views["days"]))
    check("days with no view are zero, not missing",
          views["days"][0]["views"] == 0 and views["total"] == 3, str(views["total"]))

    # The dashboard's own numbers. GitHub is not asked from a test.
    server.releases = lambda: None
    figures = server.stats(conn, next_day + 60)
    check("the last day of the dashboard is today",
          figures["days"][-1]["active"] == 2 and figures["days"][-1]["new"] == 1,
          str(figures["days"][-1]))
    check("every run falls into one length group",
          sum(item["runs"] for item in figures["lengths"])
          == conn.execute("SELECT count(*) FROM port_run").fetchone()[0], str(figures["lengths"]))
    check("a week has 168 hours", len(figures["week"]) == 168, str(len(figures["week"])))
    private = {row["id"] for row in conn.execute(
        "SELECT p.id FROM port p LEFT JOIN install_port ip ON ip.port = p.id WHERE p.custom = 1"
        " GROUP BY p.id HAVING count(DISTINCT ip.install_id) < 5")}
    check("a private runner is never named", not private & set(figures["ports"]),
          str(private & set(figures["ports"])))
    detail = server.port_detail(conn, "darner", next_day + 60)
    check("a port page counts its runs",
          sum(item["runs"] for item in detail["lengths"]) >= 1 and detail["players_ever"] >= 1,
          str(detail["lengths"]))
    newest = conn.execute(
        "SELECT max(created_at) FROM review WHERE port = 'darner'").fetchone()[0]
    of_week = conn.execute("SELECT count(*), avg(verdict) FROM review WHERE port = 'darner'"
                           " AND created_at >= ?", (newest - 7 * 86400,)).fetchone()
    detail = server.port_detail(conn, "darner", newest)
    row = port_row(server.board(conn, newest), "darner")
    check("a verdict counts every review of the last seven days",
          of_week[0] > 0 and sum(detail["verdict"].values()) == of_week[0] == row["week_reviews"]
          and row["verdict"] == round(of_week[1], 1), str(detail["verdict"]))
    late = newest + 7 * 86400 + 1
    detail = server.port_detail(conn, "darner", late)
    row = port_row(server.board(conn, late), "darner")
    check("and none that is older",
          sum(detail["verdict"].values()) == 0 and row["verdict"] is None and row["reviews"] > 0
          and all(card["verdict"] is None for card in detail["cards"])
          and all(card["verdict"] is None for card in server.hardware(conn, late)["gpu"])
          and sum(server.reviews_summary(conn, late)["verdict"].values()) == 0, str(row["verdict"]))
    try:
        server.port_detail(conn, "nobody-made-this", next_day + 60)
        check("an unknown port has no page", False)
    except server.Bad as bad:
        check("an unknown port has no page", bad.status == 404, str(bad.status))
    # Mods: launchers are not mods, tracker names join our port, and only listed ids are kept.
    conn = fresh()
    check("a launcher is not listed as a mod", [m["id"] for m in listed] == ["vise", "trainer"])
    check("two names of one port are added up, without the maker's own answer", listed[0]["builds"] ==
          [{"id": "cnf", "name": "cnf", "yes": 4, "n": 5, "maker": True}], str(listed[0]["builds"]))
    check("only a safe address becomes a link", listed[0]["url"] == "https://github.com/a/vise"
          and listed[1]["url"] == "")
    check("testers' reports give the order at first", [server.mods(conn, now)["by"]] == ["n"]
          and server.mods(conn, now)["mods"][0]["id"] == "trainer")
    for i in range(server.MOD_PLAYERS):
        beat(conn, now, install=f"mod-player-{i:03}", port="darner", mods=["VISE", "my-own-file"])
    beat(conn, now, install="mod-player-000", port="cnf", mods=["vise", "trainer"])
    beat(conn, now, install="mod-player-999", port="my-runner", custom=True, mods=["trainer"])
    got = server.mods(conn, now)
    vise = got["mods"][0]
    check("then players do, each counted once", got["by"] == "players" and vise["id"] == "vise"
          and vise["players"] == server.MOD_PLAYERS and got["players"] == server.MOD_PLAYERS, str(vise))
    check("a port keeps its own count", {b["id"]: b["players"] for b in vise["builds"]}
          == {"darner": server.MOD_PLAYERS, "cnf": 1}, str(vise["builds"]))
    check("a file of someone's own is never stored", conn.execute(
        "SELECT count(*) FROM install_mod WHERE mod NOT IN ('vise', 'trainer')").fetchone()[0] == 0)
    check("a private runner's mods are not counted", got["mods"][1]["players"] == 1)
    check("a mod nobody ran for a month drops out",
          server.mods(conn, now + 31 * 86400)["players"] == 0)
    check("mods must be a list", raises(lambda: beat(conn, now, port="darner", mods="vise"), 400) == "")

    # What players say about a mod: one answer each, the newest, and only about listed mods.
    def say(works, install="mod-player-000", port="darner", mod="vise", at=now):
        server.mod_answers(conn, {"install": install, "port": port, "build": "v1",
                                  "answers": [{"mod": mod, "works": works, "version": "2"}]}, at)

    def told(at=now):
        found = next(m for m in server.mods(conn, at)["mods"] if m["id"] == "vise")
        return found["said_yes"], found["said_n"], {
            b["id"]: (b["said_yes"], b["said_n"]) for b in found["builds"] if b["said_n"]}
    say(False)
    say(True, at=now + 5)
    say(True, install="mod-player-001")
    say(False, install="mod-player-002")
    say(False, port="cnf")
    check("each player's newest answer counts", told(now + 5) == (2, 4, {"darner": (2, 3), "cnf": (0, 1)}),
          str(told(now + 5)))
    check("old answers no longer count", told(now + 91 * 86400) == (0, 0, {}))
    check("an answer about an unlisted mod is refused", raises(lambda: say(True, mod="my-own-file"), 422) == "")
    check("an answer from an unknown launcher is refused",
          raises(lambda: say(True, install="nobody-000001"), 422) == "")
    check("an answer for a private runner is refused", raises(lambda: say(True, port="my-runner"), 422) == "")
    check("an answer must be yes or no", raises(lambda: say("yes"), 400) == "")

    # Suspect and Tequila are listed once for each engine, with numbers of their own.
    saved = server.buildwatch
    row = {"id": "suspect", "name": "Suspect", "gpu": "NVIDIA", "repo": "", "score": 96, "verified": True}
    server.buildwatch = lambda: {"projects": [row], "by_repo": {}, "by_slug": {"suspect": row}}
    beat(conn, now, install="engine-000001", port="suspect-native", name="Suspect (Native)")
    listed_now = {p["id"]: p for p in server.board(conn, now)["ports"]}
    check("each engine has its own name", [listed_now[i]["name"] for i in ("suspect", "suspect-native")]
          == ["Suspect (Classic)", "Suspect (Native)"])
    check("players of Native are not counted for Classic",
          [listed_now[i]["playing"] for i in ("suspect", "suspect-native")] == [0, 1])
    check("the test score stays with Classic", listed_now["suspect"]["score"] == 96
          and listed_now["suspect-native"]["score"] is None)
    server.buildwatch = saved

    check("checksums are not downloads", server.release_kind("SHA256SUMS-win-2.6.5.txt") == ""
          and server.release_kind("ViceLauncher-Setup-2.6.5.exe") == "installer"
          and server.release_kind("ViceLauncher-2.6.5-portable-win-x64.zip") == "portable")

    print()
    print("ALL PASS" if FAILS == 0 else f"{FAILS} FAILED")
    return 1 if FAILS else 0


if __name__ == "__main__":
    raise SystemExit(main())
