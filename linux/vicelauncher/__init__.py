"""ViceLauncher for Linux: a Python 3 + GTK4 port of the Windows launcher, with Proton support."""

import os
import re

APP_ID = "io.github.luckyhead11.ViceLauncher"
PRODUCT = "ViceLauncher"

# linux/vicelauncher/__init__.py -> repo root is two levels up from this package.
PACKAGE_DIR = os.path.dirname(os.path.realpath(__file__))
REPO_ROOT = os.path.dirname(os.path.dirname(PACKAGE_DIR))


def _read_version() -> str:
    """Read VERSION (written into packaged builds) or the project file in a repo checkout."""
    for rel in ("VERSION", "src/ViceLauncher.csproj", "ViceLauncher.csproj"):
        path = os.path.join(REPO_ROOT, rel)
        try:
            with open(path, encoding="utf-8") as f:
                text = f.read().strip()
        except OSError:
            continue
        if rel == "VERSION" and text:
            return text.lstrip("vV")
        m = re.search(r"<Version>\s*([0-9][0-9.]*)\s*</Version>", text)
        if m:
            return m.group(1)
    return "0.0.0"


VERSION = _read_version()


def resource(*parts: str) -> str:
    """A file shipped with the repository (Recipes/, logo.png), located beside the C# sources."""
    return os.path.join(REPO_ROOT, *parts)
