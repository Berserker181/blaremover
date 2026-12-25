#!/usr/bin/env python3
"""Writes data/roblox.txt, the names that the error finder knows, from a
checkout of https://github.com/Roblox/creator-docs (needs PyYAML).

    python3 tools/roblox-data.py ../creator-docs data/roblox.txt
"""
import re
import sys
from pathlib import Path

import yaml

LOADER = getattr(yaml, "CSafeLoader", yaml.SafeLoader)
HEADER = """\
# Names from Roblox's engine reference, version {version}.
# Written by tools/roblox-data.py, do not edit.
#
# G global[!replacement]            ! marks something deprecated
# L library member...
# E enum item...
# D data type member...
# C class parent flags member...    N: cannot be created, S: service, D: deprecated
#
# Members: :method=result .property=type ^read-only-property=type ~event &callback
"""
# Data types whose properties cannot be assigned to. The reference does not say.
FIXED = set("""BrickColor CFrame Color3 ColorSequence ColorSequenceKeypoint DateTime EnumItem NumberRange NumberSequence
NumberSequenceKeypoint PhysicalProperties Ray RaycastResult Rect Region3 Region3int16 TweenInfo UDim UDim2 Vector2
Vector2int16 Vector3 Vector3int16""".split())

# Old spellings that still work. The reference leaves them out, but Roblox's own type definitions have most of them.
OLD = {"Delay": "task.delay", "ElapsedTime": "elapsedTime", "Game": "game", "Spawn": "task.spawn", "Stats": "stats",
       "Version": "version", "Wait": "task.wait", "Workspace": "workspace"}


def load(folder):
    return [yaml.load(path.read_text(encoding="utf-8"), LOADER) for path in sorted(folder.glob("*.yaml"))]


def short(name):
    return re.split(r"[.:]", name)[-1]


def replacement(item, deprecated):
    """`!name` for a deprecated item, or `!` if nothing usable replaces it."""
    for kind, reference in re.findall(r"`(Class|Library|Datatype)\.([\w.:]+)", item["deprecation_message"]):
        if kind == "Library":
            return "!" + reference
        if reference not in deprecated and short(reference) != short(item["name"]):
            return "!" + short(reference)
    return "!"


def result(kind):
    kind = (kind or "").rstrip("?")
    return "=" + kind if re.fullmatch(r"[A-Z]\w*", kind) else ""


def members(entry, deprecated):
    found = {}
    for key, mark in (("methods", ":"), ("properties", "."), ("events", "~"), ("callbacks", "&")):
        for item in entry.get(key) or []:
            text = mark
            if key == "properties" and (entry["name"] in FIXED or "ReadOnly" in item["tags"]):
                text = "^"
            text += short(item["name"])
            if key == "properties":
                text += result(item["type"])
            if key == "methods" and len(item["returns"]) == 1:
                text += result(item["returns"][0]["type"])
            if "Deprecated" in item["tags"]:
                text += replacement(item, deprecated)
            found.setdefault(short(item["name"]), text)
    return found.values()


def main():
    engine = Path(sys.argv[1], "content/en-us/reference/engine")
    kinds = {name: load(engine / name) for name in ("globals", "libraries", "enums", "datatypes", "classes")}
    deprecated = {
        item["name"]
        for entries in kinds.values()
        for entry in entries
        for key in ("methods", "properties", "functions", "events", "callbacks")
        for item in entry.get(key) or []
        if "Deprecated" in item["tags"]
    }
    version = (engine / "STUDIO_VERSION").read_text().split()[0]
    lines = [HEADER.format(version=version).rstrip()]
    for entry in kinds["globals"]:
        for item in (entry.get("properties") or []) + (entry.get("functions") or []):
            old = "Deprecated" in item["tags"]
            lines.append(f"G {item['name']}{replacement(item, deprecated) if old else ''}")
    lines.extend(f"G {name}!{new}" for name, new in OLD.items())
    statics = ("constructors", "constants", "functions")
    for entry in kinds["libraries"] + kinds["datatypes"]:
        keys = statics if entry["type"] == "datatype" else ("properties", "functions")
        names = {}
        for item in (item for key in keys for item in entry.get(key) or []):
            old = "Deprecated" in item["tags"]
            names.setdefault(short(item["name"]), short(item["name"]) + (replacement(item, deprecated) if old else ""))
        if names:
            lines.append(" ".join(["L", entry["name"], *names.values()]))
    for entry in kinds["enums"]:
        lines.append(" ".join(["E", entry["name"], *(item["name"] for item in entry["items"])]))
    for entry in kinds["datatypes"]:
        lines.append(" ".join(["D", entry["name"], *members(entry, deprecated)]))
    for entry in kinds["classes"]:
        flags = "".join(f for tag, f in (("NotCreatable", "N"), ("Service", "S"), ("Deprecated", "D")) if tag in entry["tags"])
        parent = (entry["inherits"] or ["-"])[0]
        lines.append(" ".join(["C", entry["name"], parent, flags or "-", *members(entry, deprecated)]))
    Path(sys.argv[2]).write_text("\n".join(lines) + "\n", encoding="utf-8")


main()
