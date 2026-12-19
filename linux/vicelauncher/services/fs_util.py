"""FsUtil: deletes a tree without ever following a link out of it.

A port folder holds hardlinks and (as a fallback) symlinks into the user's game, and a Wine prefix
holds dosdevices/z: -> /. shutil.rmtree never follows symlinks and unlinking a hardlink leaves the
other name intact, so the game is safe. File modes are never changed: a hardlinked file shares its
inode with the game, so chmod here would change the user's file.
"""

from __future__ import annotations

import hashlib
import os
import shutil
import stat
import time
import zipfile


def _onexc(func, path, exc):
    # On Linux a delete fails on the parent's mode, not the file's: open the folder and retry once.
    parent = os.path.dirname(path)
    try:
        st = os.lstat(parent)
        os.chmod(parent, stat.S_IMODE(st.st_mode) | stat.S_IWUSR | stat.S_IXUSR | stat.S_IRUSR)
    except OSError:
        raise exc
    try:
        if func in (os.rmdir, os.unlink, os.remove):
            func(path)
        elif os.path.isdir(path) and not os.path.islink(path):
            shutil.rmtree(path)
        else:
            os.unlink(path)
    except FileNotFoundError:
        pass


def delete_tree(path: str, progress=None) -> None:
    if progress is None:
        if os.path.islink(path):
            os.unlink(path)
        elif os.path.isdir(path):
            shutil.rmtree(path, onexc=_onexc)
        elif os.path.lexists(path):
            os.unlink(path)
        return

    # The uninstall path: walk bottom-up so the bar can count what it has removed. Symlinked
    # directories stay links and are unlinked, never followed.
    if os.path.islink(path) or os.path.isfile(path):
        try:
            os.unlink(path)
        except OSError as ex:
            _onexc(os.unlink, path, ex)
        progress(1, 1)
        return
    if not os.path.isdir(path):
        return

    total = 0
    for _root, dirs, names in os.walk(path, followlinks=False):
        total += len(dirs) + len(names)
    done = 0
    last = 0.0
    progress(0, total)

    def bump(force: bool = False) -> None:
        nonlocal last
        now = time.monotonic()
        if force or done == total or now - last >= 0.08 or done % 64 == 0:
            last = now
            progress(done, total)

    for root, dirs, names in os.walk(path, topdown=False, followlinks=False):
        for name in names:
            full = os.path.join(root, name)
            try:
                os.unlink(full)
            except OSError as ex:
                _onexc(os.unlink, full, ex)
            done += 1
            bump()
        for name in dirs:
            full = os.path.join(root, name)
            try:
                if os.path.islink(full):
                    os.unlink(full)
                else:
                    os.rmdir(full)
            except OSError as ex:
                if os.path.islink(full):
                    _onexc(os.unlink, full, ex)
                else:
                    _onexc(os.rmdir, full, ex)
            done += 1
            bump()
    try:
        os.rmdir(path)
    except OSError as ex:
        _onexc(os.rmdir, path, ex)
    bump(force=True)


def free_gb(path: str) -> float:
    """Free space on the filesystem that holds path, in GB, or -1 when it cannot be read."""
    probe = path
    while probe and not os.path.exists(probe):
        parent = os.path.dirname(probe)
        if parent == probe:
            break
        probe = parent
    try:
        return shutil.disk_usage(probe).free / 1024 ** 3
    except OSError:
        return -1.0


def fs_type(path: str) -> str:
    """The filesystem type holding path ("ext4", "btrfs", "ntfs3", "fuseblk"), or "" if unknown.

    NTFS-3G, exFAT and network mounts do not carry the permissions, ownership and atomic rename a
    Rust build cache needs, so a failing build has to say which one it is on.
    """
    probe = path
    while probe and not os.path.exists(probe):
        parent = os.path.dirname(probe)
        if parent == probe:
            break
        probe = parent
    if not probe:
        return ""
    try:
        real = os.path.realpath(probe)
    except OSError:
        real = probe
    best, kind = "", ""
    try:
        with open("/proc/mounts", encoding="utf-8", errors="replace") as f:
            for line in f:
                parts = line.split()
                if len(parts) < 3:
                    continue
                mount = parts[1].replace("\\040", " ")
                if (real == mount or real.startswith(mount.rstrip("/") + "/")) and len(mount) >= len(best):
                    best, kind = mount, parts[2]
    except OSError:
        return ""
    return kind


# Filesystems a Rust build cache must not live on: no owners, no modes, no atomic rename, or a
# network in the way. A truncated .rmeta that cargo then calls "unknown rustc version" is one way
# this shows up.
UNSAFE_FS = ("ntfs", "ntfs3", "fuseblk", "vfat", "msdos", "exfat", "exfat-fuse", "cifs", "smb3",
             "nfs", "nfs4", "9p", "overlay", "squashfs", "fuse", "fuse.sshfs", "afs")


def fs_warning(kind: str) -> str:
    """A sentence for a filesystem that breaks a build, or "" for one that is fine."""
    if not kind or not any(kind == bad or kind.startswith(bad + ".") for bad in UNSAFE_FS):
        return ""
    return (f"The ports folder is on {kind}, which does not keep file permissions or atomic renames "
            "the way a build cache needs. Move the ports folder to a normal Linux filesystem in "
            "Settings; on this one a build can write half a file that every later attempt trips over.")


def sha256_file(path: str) -> str:
    """Hex SHA-256 of a file, read in chunks so a large archive does not land in memory."""
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def dir_size(path: str) -> int:
    """Bytes in regular files under path, not following symlinks."""
    total = 0
    for root, _dirs, files in os.walk(path, followlinks=False):
        for name in files:
            try:
                st = os.lstat(os.path.join(root, name))
                if stat.S_ISREG(st.st_mode):
                    total += st.st_size
            except OSError:
                pass
    return total


def write_atomic(path: str, text: str) -> None:
    """Writes beside the target and swaps, so a crash mid-write cannot truncate the file."""
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        f.write(text)
        f.flush()
        os.fsync(f.fileno())
    if os.path.exists(path):
        try:
            shutil.copy2(path, path + ".bak")
        except OSError:
            pass
    os.replace(tmp, path)

def extract_zip(zip_path: str, dest: str) -> int:
    """Extract a zip with Windows backslash entry names made portable; unsafe paths are skipped.

    Python's extractall only normalises os.sep, so on Linux a Windows zip's `assets\\file.ico`
    becomes a literal backslash filename (or EINVAL on a filesystem that rejects it) instead of
    `assets/file.ico`. Returns the number of skipped unsafe entries.
    """
    skipped = 0
    root = os.path.abspath(dest)
    os.makedirs(root, exist_ok=True)
    with zipfile.ZipFile(zip_path) as z:
        for info in z.infolist():
            raw = info.filename.replace("\\", "/")
            parts = [part for part in raw.split("/") if part not in ("", ".")]
            if (raw.startswith("/") or not parts or any(part == ".." for part in parts)
                    or (len(parts[0]) > 1 and ":" in parts[0])):
                skipped += 1
                continue
            target = os.path.abspath(os.path.join(root, *parts))
            if target != root and not target.startswith(root + os.sep):
                skipped += 1
                continue
            if raw.endswith("/") or info.is_dir():
                os.makedirs(target, exist_ok=True)
                continue
            os.makedirs(os.path.dirname(target), exist_ok=True)
            with z.open(info) as src, open(target, "wb") as out:
                shutil.copyfileobj(src, out)
    return skipped
