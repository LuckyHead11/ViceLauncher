"""RecipeStore: reads the repository's own Recipes/*.json (shared with the Windows build)."""

from __future__ import annotations

import json
import os

from .. import resource
from ..model import Recipe, SourceSpec


def recipes_dir() -> str:
    return os.environ.get("VICELAUNCHER_RECIPES") or resource("Recipes")


def all_ids() -> list:
    """Every shipped recipe id (without the underscore helpers)."""
    out = []
    if os.path.isdir(recipes_dir()):
        for name in sorted(os.listdir(recipes_dir())):
            if not name.endswith(".json") or name.startswith("_"):
                continue
            out.append(name[:-5])
    return out


def ids_for_buildwatch(name: str) -> list:
    """Recipes that install one of Build Watch's builds, matched by the name it uses."""
    key = (name or "").strip().lower()
    if not key or not os.path.isdir(recipes_dir()):
        return []
    found = []
    for path in sorted(os.listdir(recipes_dir())):
        if not path.endswith(".json") or path.startswith("_"):
            continue
        try:
            with open(os.path.join(recipes_dir(), path), encoding="utf-8-sig") as f:
                data = json.load(f)
        except (OSError, ValueError):
            continue
        if (data.get("buildwatch") or "").strip().lower() == key:
            found.append(data.get("id") or path[:-5])
    return found


def is_buildwatch_alias(name: str) -> bool:
    """An old Build Watch name for a build the list now carries under its new name."""
    key = (name or "").strip().lower()
    if not key or not os.path.isdir(recipes_dir()):
        return False
    live, aliases = set(), set()
    for path in sorted(os.listdir(recipes_dir())):
        if not path.endswith(".json") or path.startswith("_"):
            continue
        try:
            with open(os.path.join(recipes_dir(), path), encoding="utf-8-sig") as f:
                data = json.load(f)
        except (OSError, ValueError):
            continue
        if (data.get("buildwatch") or "").strip():
            live.add(data["buildwatch"].strip().lower())
        for alias in data.get("buildwatchAlias") or []:
            if isinstance(alias, str) and alias.strip():
                aliases.add(alias.strip().lower())
    return key in aliases - live


def has_recipe(pid: str) -> bool:
    """True only when this build ships a recipe of its own, not the generic fallback."""
    from . import runners
    return runners.has(pid) or os.path.isfile(os.path.join(recipes_dir(), pid + ".json"))


def load(pid: str) -> Recipe:
    from . import runners
    runner = runners.recipe(pid)
    if runner is not None:
        return _for_linux(runner)
    path = os.path.join(recipes_dir(), pid + ".json")
    if not os.path.isfile(path):
        generic = os.path.join(recipes_dir(), "_generic.json")
        if os.path.isfile(generic):
            g = _read(generic)
            g.id = pid
            return _for_linux(g)
        return Recipe(id=pid, source=SourceSpec(type="manual"))
    return _for_linux(_read(path))


def _for_linux(recipe: Recipe) -> Recipe:
    """A recipe that ships its own Linux package: use that source and command here."""
    if recipe.source_linux is not None:
        recipe.source = recipe.source_linux
    if recipe.run_linux is not None:
        recipe.run = recipe.run_linux
    if (recipe.saves_linux or "").strip():
        recipe.saves = recipe.saves_linux
    return recipe


def _read(path: str) -> Recipe:
    with open(path, encoding="utf-8-sig") as f:
        recipe = Recipe.from_json(json.load(f))
    for flag in recipe.flags:
        flag.is_checked = flag.default == "1" or (flag.default or "").lower() == "true"
        # An environment option that documents a starting value is applied from the first run.
        if flag.kind == "Env" and (flag.default or "").strip():
            flag.is_checked = True
        flag.value = None if flag.kind == "Switch" else flag.default
    return recipe
