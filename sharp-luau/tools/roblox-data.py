#!/usr/bin/env python3
"""Writes data/roblox.txt, the names that the error finder knows. They come from two lists that Roblox publishes:

  - its documentation, https://github.com/Roblox/creator-docs (reading it needs PyYAML)
  - the API dump of the same version of Studio, which Studio itself writes:
    https://s3.amazonaws.com/setup.roblox.com/VERSION-API-Dump.json, with the VERSION on the second line of
    content/en-us/reference/engine/STUDIO_VERSION in the documentation

    python3 tools/roblox-data.py ../creator-docs VERSION-API-Dump.json data/roblox.txt

The two have to say the same, or tools/roblox-corrections.txt says which one is right, and why. In the end it shows what
is new, gone or outdated since the file that was there before. The same two lists always give the same file.

Only the documentation has the data types, such as Vector3, the globals and the libraries. Nothing compares those.
"""
import fnmatch
import json
import re
import sys
from collections import namedtuple
from pathlib import Path

HEADER = """\
# The names of Roblox's API, version {version}.
# Written by tools/roblox-data.py from Roblox's documentation and its API dump, do not edit.
#
# G global[!replacement]            ! marks something outdated
# L library member...
# E enum item...
# D data type member...
# C class parent flags member...    N: cannot be created, S: service, D: outdated, U: not described
#
# Members: :method=result .property=type ^read-only-property=type ~event=type,type &callback
# Types: a name, Enum.Name, number, string, boolean, {{a list of these}}, and ? if it can be nil
"""
# Data types whose properties cannot be assigned to. The reference does not say.
FIXED = set("""BrickColor CFrame Color3 ColorSequence ColorSequenceKeypoint DateTime EnumItem NumberRange NumberSequence
NumberSequenceKeypoint PhysicalProperties Ray RaycastResult Rect Region3 Region3int16 TweenInfo UDim UDim2 Vector2
Vector2int16 Vector3 Vector3int16""".split())
PLAIN = {"bool": "boolean", "boolean": "boolean", "string": "string", "int": "number", "int64": "number",
         "float": "number", "double": "number", "number": "number", "CoordinateFrame": "CFrame", "Instances": "{Instance}"}
KINDS = {"methods": ":", "properties": ".", "events": "~", "callbacks": "&",
         "Function": ":", "Property": ".", "Event": "~", "Callback": "&"}
FLAGS = {"NotCreatable": "N", "Service": "S", "Deprecated": "D"}
# What a script in a game or a plugin can use. The rest is only for Roblox's own code.
OPEN = {"None", "PluginSecurity", "LocalUserSecurity"}

# `mark` is one of :.^~& and `outdated` is None, or the name of what replaces it, which can be empty.
Member = namedtuple("Member", "mark type outdated")
Class = namedtuple("Class", "parent flags members")


def short(name):
    return re.split(r"[.:]", name)[-1]


def replacement(item, outdated):
    """The name of what replaces an outdated item, or nothing if it isn't usable."""
    for kind, reference in re.findall(r"`(Class|Library|Datatype)\.([\w.:]+)", item["deprecation_message"]):
        if kind == "Library":
            return reference
        if reference not in outdated and short(reference) != short(item["name"]):
            return short(reference)
    return ""


class Types:
    """Writes the names of types in one way. What isn't known, such as "any" or a kind of table, is nothing."""

    def __init__(self, classes, datatypes, enums):
        self.objects, self.enums = {*classes, *datatypes}, set(enums)

    def of(self, text, category=None):
        optional = "?" if text.endswith("?") else ""
        text = text.rstrip("?")
        if match := re.fullmatch(r"List<(.*)>|\{(.*)\}", text):
            inner = self.of(match[1] or match[2])
            return "{" + inner + "}" + optional if inner else ""
        if match := re.fullmatch(r"(?:Class|Datatype)\.(\w+)", text):
            text, category = match[1], "DataType"
        if match := re.fullmatch(r"Enum\.(\w+)", text):
            text, category = match[1], "Enum"
        if text in PLAIN:
            return PLAIN[text] + optional
        if text in self.enums and (category == "Enum" or text not in self.objects):
            return "Enum." + text + optional
        return text + optional if text in self.objects else ""

    def all(self, *lists):
        """The types of all values that an event gives, up to the last one that is known."""
        return ",".join(self.of(*one) for one in zip(*lists)).rstrip(",")


# ------------------------------------------------------------------------------------------------- the two lists


def read_docs(folder):
    """The documentation, as it is."""
    import yaml
    loader = getattr(yaml, "CSafeLoader", yaml.SafeLoader)
    engine = Path(folder, "content/en-us/reference/engine")

    def load(name):
        return [yaml.load(path.read_text(encoding="utf-8"), loader) for path in sorted((engine / name).glob("*.yaml"))]

    docs = {name: load(name) for name in ("globals", "libraries", "enums", "datatypes", "classes")}
    docs["version"] = (engine / "STUDIO_VERSION").read_text(encoding="utf-8").split()
    return docs


def only_read(security):
    """Whether scripts can read a property, but only Roblox's own code can set it."""
    if not isinstance(security, dict):
        return False
    read, write = (security.get(key) or security.get(key.lower()) for key in ("Read", "Write"))
    return read in OPEN and write not in OPEN


def members_of_docs(entry, outdated, types):
    found = {}
    for key in ("methods", "properties", "events", "callbacks"):
        for item in entry.get(key) or []:
            mark = KINDS[key]
            if mark == "." and (entry["name"] in FIXED or "ReadOnly" in item["tags"] or only_read(item.get("security"))):
                mark = "^"
            text = ""
            if key == "properties":
                text = types.of(item["type"])
            elif key == "methods" and item["returns"]:
                text = types.of(item["returns"][0]["type"])
            elif key == "events":
                text = types.all(one["type"] for one in item["parameters"] or [])
            old = replacement(item, outdated) if "Deprecated" in item["tags"] else None
            found.setdefault(short(item["name"]), Member(mark, text, old))
    return found


def classes_of_docs(docs, outdated, types):
    return {
        entry["name"]: Class(
            (entry["inherits"] or ["-"])[0],
            "".join(flag for tag, flag in FLAGS.items() if tag in entry["tags"]),
            members_of_docs(entry, outdated, types),
        )
        for entry in docs["classes"]
    }


def is_open(member):
    security = member["Security"]
    return (security["Read"] if isinstance(security, dict) else security) in OPEN


def classes_of_dump(dump, types):
    classes = {}
    for entry in dump["Classes"]:
        found = {}
        for item in entry["Members"]:
            tags = item.get("Tags", [])
            mark = KINDS[item["MemberType"]]
            if mark == "." and ("ReadOnly" in tags or only_read(item["Security"])):
                mark = "^"
            kind = item.get("ValueType") or item.get("ReturnType") or {"Name": "null", "Category": "Primitive"}
            kind = kind[0] if isinstance(kind, list) else kind
            old = "" if "Deprecated" in tags else None
            text = types.of(kind["Name"], kind["Category"])
            if mark == "~":
                given = [one["Type"] for one in item["Parameters"]]
                text = types.all([one["Name"] for one in given], [one["Category"] for one in given])
            found[item["Name"]] = (Member(mark, text, old), is_open(item) and "NotScriptable" not in tags)
        parent = entry["Superclass"]
        flags = "".join(flag for tag, flag in FLAGS.items() if tag in entry.get("Tags", []))
        classes[entry["Name"]] = Class("-" if parent == "<<<ROOT>>>" else parent, flags, found)
    return classes


# ------------------------------------------------------------------------------------------------- comparing them


class Corrections:
    """Which of the two is right, for each difference."""

    def __init__(self, text):
        self.rows, self.add, self.missing = [], [], []
        for number, line in enumerate(text.splitlines(), 1):
            if not line.strip() or line.startswith("#"):
                continue
            fields = line.split("\t")
            if len(fields) != 4 or not all(fields) or fields[2] not in ("docs", "dump", "neither"):
                raise SystemExit(f"line {number} of the corrections isn't: what, where, docs or dump or neither, reason")
            what, where, take, _ = fields
            (self.add if what == "add" else self.rows).append([what, where, take, False])

    def ask(self, what, where, says=""):
        """docs, dump or neither. A line for this one name comes before one with a *."""
        rows = [row for row in self.rows if row[0] == what and fnmatch.fnmatchcase(where, row[1])]
        if not rows:
            self.missing.append(f"{what}: {where}{says and ': ' + says}")
            return "neither"
        row = min(rows, key=lambda row: "*" in row[1])
        row[3] = True
        return row[2]

    def problems(self):
        unused = [f"nothing needs this line any more: {what} {where}" for what, where, _, used in self.rows if not used]
        return [f"no line for {one}" for one in self.missing] + unused


def one_type(docs, dump):
    """The more exact one of two types that can both be right, or None. A list of parts is a list of instances."""
    if docs == dump or not dump or dump == "{Instance}" and docs.startswith("{") or docs == dump + "?":
        return docs
    return dump if not docs or dump == docs + "?" else None


def join_member(where, docs, dump, corrections):
    def pick(what, a, b):
        if a == b:
            return a
        return b if corrections.ask(what, where, f"{a or 'nothing'} in the docs, {b or 'nothing'} in the dump") == "dump" else a

    if "".join((docs.mark, dump.mark)) in (".^", "^."):
        mark = pick("read-only", docs.mark, dump.mark)
    else:
        mark = pick("kind", docs.mark, dump.mark)
    outdated = docs.outdated
    if (docs.outdated is None) != (dump.outdated is None):
        outdated = pick("outdated", docs.outdated, dump.outdated)
    exact = one_type(docs.type, dump.type)
    return Member(mark, pick("type", docs.type, dump.type) if exact is None else exact, outdated)


def is_name(name, where, corrections):
    return re.fullmatch(r"[A-Za-z_]\w*", name) is not None or corrections.ask("name", where) != "neither"


def join_classes(docs, dump, corrections):
    joined = {}
    for name in sorted({*docs, *dump}):
        if name not in dump:
            if corrections.ask("class only docs", name) == "docs":
                joined[name] = docs[name]
            continue
        theirs = dump[name]
        if name not in docs:
            if corrections.ask("class only dump", name) == "dump":
                members = {one: member for one, (member, is_open) in theirs.members.items() if is_open}
                members = {one: member for one, member in members.items() if is_name(one, f"{name}.{one}", corrections)}
                joined[name] = Class(theirs.parent, theirs.flags + "U", members)
            continue
        ours, members = docs[name], {}
        for one, member in ours.members.items():
            where = f"{name}.{one}"
            if not is_name(one, where, corrections):
                continue
            if one in theirs.members:
                members[one] = join_member(where, member, theirs.members[one][0], corrections)
            elif corrections.ask("member only docs", where) == "docs":
                members[one] = member
        for one, (member, is_open) in theirs.members.items():
            where = f"{name}.{one}"
            if one not in ours.members and is_open and is_name(one, where, corrections):
                if corrections.ask("member only dump", where) == "dump":
                    members[one] = member
        parent, flags = ours.parent, ours.flags
        if parent != theirs.parent and corrections.ask("parent", name, f"{parent} and {theirs.parent}") == "dump":
            parent = theirs.parent
        if flags != theirs.flags and corrections.ask("flag", name, f"{flags} and {theirs.flags}") == "dump":
            flags = theirs.flags
        joined[name] = Class(parent, flags, members)
    return joined


def join_enums(docs, dump, corrections):
    joined = {}
    for name in sorted({*docs, *dump}):
        if name in docs and name in dump:
            items = [item for item in docs[name] if item in dump[name] or corrections.ask("item only docs", f"{name}.{item}") == "docs"]
            new = [item for item in dump[name] if item not in docs[name]]
            joined[name] = items + [item for item in new if corrections.ask("item only dump", f"{name}.{item}") == "dump"]
        else:
            source, items = ("docs", docs[name]) if name in docs else ("dump", dump[name])
            if corrections.ask(f"enum only {source}", name) == source:
                joined[name] = items
    return joined


# ------------------------------------------------------------------------------------------------- the file


def write_member(name, member):
    text = member.mark + name + (f"={member.type}" if member.type and member.mark != "&" else "")
    return text if member.outdated is None else f"{text}!{member.outdated}"


def make(docs, dump, corrections):
    """The text of data/roblox.txt."""
    outdated = {
        item["name"]
        for kind in ("globals", "libraries", "enums", "datatypes", "classes")
        for entry in docs[kind]
        for key in ("methods", "properties", "functions", "events", "callbacks")
        for item in entry.get(key) or []
        if "Deprecated" in item["tags"]
    }

    def mark(item):
        return f"!{replacement(item, outdated)}" if "Deprecated" in item["tags"] else ""

    types = Types(
        {entry["name"] for entry in docs["classes"]} | {entry["Name"] for entry in dump["Classes"]},
        {entry["name"] for entry in docs["datatypes"]},
        {entry["name"] for entry in docs["enums"]} | {entry["Name"] for entry in dump["Enums"]},
    )
    lines = [HEADER.format(version=" ".join(docs["version"])).rstrip()]
    for entry in docs["globals"]:
        for item in (entry.get("properties") or []) + (entry.get("functions") or []):
            lines.append(f"G {item['name']}{mark(item)}")
    lines.extend(text for _, text, _, _ in corrections.add if text.startswith("G "))
    extra = [text.split(" ") for _, text, _, _ in corrections.add if not text.startswith("G ")]
    for entry in docs["libraries"] + docs["datatypes"]:
        keys = ("constructors", "constants", "functions") if entry["type"] == "datatype" else ("properties", "functions")
        names = {}
        for item in (item for key in keys for item in entry.get(key) or []):
            names.setdefault(short(item["name"]), short(item["name"]) + mark(item))
        if names:
            lines.append(" ".join(["L", entry["name"], *names.values()]))
    enums = join_enums(
        {entry["name"]: [item["name"] for item in entry["items"]] for entry in docs["enums"]},
        {entry["Name"]: [item["Name"] for item in entry["Items"]] for entry in dump["Enums"]},
        corrections,
    )
    lines.extend(" ".join(["E", name, *items]) for name, items in enums.items())
    for entry in docs["datatypes"]:
        members = [write_member(name, one) for name, one in members_of_docs(entry, outdated, types).items()]
        lines.append(" ".join(["D", entry["name"], *members, *(text for name, text in extra if name == entry["name"])]))
    classes = join_classes(classes_of_docs(docs, outdated, types), classes_of_dump(dump, types), corrections)
    for name, one in classes.items():
        members = [write_member(member, about) for member, about in one.members.items()]
        added = (text for other, text in extra if other == name)
        lines.append(" ".join(["C", name, one.parent, one.flags or "-", *members, *added]))
    return "\n".join(lines) + "\n"


def names_in(text):
    """Everything in the file with its name, and whether it is outdated."""
    found = {}
    for line in text.splitlines():
        kind, name, *rest = line.split(" ") if line[:2] in ("G ", "L ", "E ", "D ", "C ") else ("", "")
        if not kind:
            continue
        whole, _, _ = name.partition("!")
        found[whole] = found.get(whole, False) or "!" in name or kind == "C" and "D" in rest[1]
        for member in rest[2:] if kind == "C" else rest:
            if one := re.match(r"[:.^~&]?(\w+)", member):
                found[f"Enum.{name}.{one[1]}" if kind == "E" else f"{whole}.{one[1]}"] = "!" in member
    return found


def changes(old, new):
    """What is new, gone or outdated, as lines of text."""
    before, after = names_in(old), names_in(new)
    # The members of something new or gone say nothing more.
    alone = lambda name, others: name.rpartition(".")[0] not in others or name.rpartition(".")[0] == ""
    new_ones = {name for name in after if name not in before}
    gone = {name for name in before if name not in after}
    lines = [f"new: {name}" for name in sorted(new_ones) if alone(name, new_ones)]
    lines += [f"gone: {name}" for name in sorted(gone) if alone(name, gone)]
    lines += [f"outdated: {name}" for name in sorted(after) if after[name] and before.get(name) is False]
    return lines + [f"no longer outdated: {name}" for name in sorted(after) if not after[name] and before.get(name)]


def main():
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    docs = read_docs(sys.argv[1])
    path = Path(sys.argv[2])
    version = docs["version"][-1]
    if not path.name.startswith(version):
        raise SystemExit(f"the documentation is about {version}, so this needs {version}-API-Dump.json")
    corrections = Corrections((Path(__file__).parent / "roblox-corrections.txt").read_text(encoding="utf-8"))
    text = make(docs, json.loads(path.read_text(encoding="utf-8")), corrections)
    if problems := corrections.problems():
        raise SystemExit("\n".join([*problems, f"{len(problems)} problems, so nothing is written"]))
    target = Path(sys.argv[3])
    old = target.read_text(encoding="utf-8") if target.exists() else ""
    target.write_text(text, encoding="utf-8", newline="\n")
    print("\n".join(changes(old, text)) or "nothing is new, gone or outdated")


if __name__ == "__main__":
    main()
