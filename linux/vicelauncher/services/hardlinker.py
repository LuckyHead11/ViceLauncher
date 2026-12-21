"""Hardlinker: mirrors the game tree into a port workspace without copying it.

Read-only game files are hardlinked. Files matching a recipe's "writable" globs are real copies,
so a port that writes them never reaches the user's game. On filesystems that cannot hardlink
(exFAT, many FUSE mounts) the fallback is a symlink, never a copy: a copy would duplicate a
200 GB game.
"""

from __future__ import annotations

import errno
import os
import re
import shutil
import stat
from dataclasses import dataclass
from typing import Callable, Iterable, List, Optional

from ..model import FileStamp
from . import paths
from .cancel import CancelToken

# Folders and files that are not part of a game tree and that walking into can fail or hurt.
PROTECTED = {
    "lost+found", "config.msi", "system volume information", "$recycle.bin",
    "pagefile.sys", "hiberfil.sys", "swapfile.sys", "dumpstack.log.tmp",
}

# os.link errors that mean "this filesystem cannot hardlink", not "this file is unreadable".
LINK_UNSUPPORTED = {errno.EPERM, errno.EXDEV, errno.EMLINK, errno.ENOSYS, errno.EACCES}
for _name in ("ENOTSUP", "EOPNOTSUPP"):
    if hasattr(errno, _name):
        LINK_UNSUPPORTED.add(getattr(errno, _name))

# Ticks between 0001-01-01 and the Unix epoch, so snapshots match DateTime.Ticks from the C# app.
_EPOCH_TICKS = 621355968000000000


@dataclass
class LinkResult:
    linked: int
    copied: int
    total: int
    skipped: int
    symlinked: int = 0


def is_protected(name: str) -> bool:
    n = name.lower()
    return n in PROTECTED or n.startswith(".trash-")


def all_files(root: str) -> List[str]:
    """Every file under root, skipping protected and unreadable folders instead of throwing.

    Directory symlinks are not followed (no loops, no walking out of the tree); file symlinks are
    listed, since a game installed through links is still that game.
    """
    files: List[str] = []
    pending = [root]
    while pending:
        d = pending.pop()
        try:
            with os.scandir(d) as it:
                entries = list(it)
        except OSError:
            continue
        for e in entries:
            if is_protected(e.name):
                continue
            try:
                if e.is_dir(follow_symlinks=False):
                    pending.append(e.path)
                elif e.is_file(follow_symlinks=True):
                    files.append(e.path)
            except OSError:
                continue
    return files


def ticks(st: os.stat_result) -> int:
    return st.st_mtime_ns // 100 + _EPOCH_TICKS


def rel_posix(root: str, path: str) -> str:
    return os.path.relpath(path, root).replace(os.sep, "/")


def link(src_root: str, dst_root: str, copy_globs: Iterable[str],
         progress: Optional[Callable[[int], None]] = None,
         cancel: Optional[CancelToken] = None,
         log: Optional[Callable[[str], None]] = None) -> LinkResult:
    src_path = os.path.abspath(src_root)
    dst_path = os.path.abspath(dst_root)
    if not paths.same_filesystem(src_path, dst_path):
        raise RuntimeError(
            f"The ports folder has to be on the same filesystem as the game ({paths.mount_root(src_path)}), "
            f"not {paths.mount_root(dst_path)}: hardlinks cannot cross filesystems. Pick a ports folder beside "
            "the game in Settings.")

    globs = list(copy_globs)
    files = all_files(src_path)
    linked = copied = skipped = symlinked = done = 0
    can_hardlink = True
    warned = False

    for src in files:
        if cancel is not None:
            cancel.throw_if_cancelled()
        rel = os.path.relpath(src, src_path)
        dst = os.path.join(dst_path, rel)
        try:
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            if os.path.lexists(dst):
                done += 1
                continue

            if any(glob_match(rel, g) for g in globs):
                shutil.copy2(src, dst)
                copied += 1
            else:
                made = False
                if can_hardlink:
                    try:
                        os.link(src, dst)
                        linked += 1
                        made = True
                    except OSError as ex:
                        if ex.errno not in LINK_UNSUPPORTED:
                            raise
                        can_hardlink = False
                        if log and not warned:
                            warned = True
                            log(f"This filesystem refused a hardlink ({os.strerror(ex.errno)}); "
                                "falling back to symlinks so nothing is copied.")
                if not made:
                    os.symlink(os.path.realpath(src), dst)
                    symlinked += 1
        except OSError:
            # A file we cannot read is not a reason to lose the whole install; a file that already
            # exists is a resumed run, not a skip.
            if not os.path.lexists(dst):
                skipped += 1

        done += 1
        if progress is not None and done % 20 == 0:
            progress(done)

    if progress is not None:
        progress(done)
    return LinkResult(linked, copied, len(files), skipped, symlinked)


def snapshot(directory: str) -> List[FileStamp]:
    out: List[FileStamp] = []
    if not os.path.isdir(directory):
        return out
    for f in all_files(directory):
        try:
            st = os.stat(f)
        except OSError:
            continue
        out.append(FileStamp(rel=rel_posix(directory, f), size=st.st_size, mtime=ticks(st)))
    return out


def verify(directory: str, snap: List[FileStamp]) -> List[str]:
    changed: List[str] = []
    for stamp in snap:
        path = os.path.join(directory, stamp.rel.replace("\\", "/"))
        try:
            st = os.stat(path)
            if not stat.S_ISREG(st.st_mode) or st.st_size != stamp.size or ticks(st) != stamp.mtime:
                changed.append(stamp.rel)
        except OSError:
            changed.append(stamp.rel)
    return changed


_glob_cache: dict = {}


def _glob_rx(pattern: str):
    rx = _glob_cache.get(pattern)
    if rx is None:
        esc = re.escape(pattern)
        esc = esc.replace(r"\*\*", ".*").replace(r"\*", "[^/]*").replace(r"\?", ".")
        rx = re.compile("^" + esc + "$", re.IGNORECASE)
        _glob_cache[pattern] = rx
    return rx


def glob_match(rel_path: str, pattern: str) -> bool:
    """Case-insensitive glob with **, * and ?; matches the whole path or just the file name.

    A pattern may hold several alternatives separated by `|` (e.g. a renamed release asset).
    """
    rel = rel_path.replace("\\", "/")
    for alternative in (pattern or "").split("|"):
        pat = alternative.replace("\\", "/")
        if not pat:
            continue
        if pat.endswith("/**"):
            if rel.lower().startswith(pat[:-3].lower() + "/"):
                return True
            continue
        rx = _glob_rx(pat)
        if rx.match(rel) or rx.match(rel.rsplit("/", 1)[-1]):
            return True
    return False
