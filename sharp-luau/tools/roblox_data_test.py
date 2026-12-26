"""Tests roblox-data.py with two small lists. Run: python3 -B tools/roblox_data_test.py"""
import copy
import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("roblox_data", Path(__file__).with_name("roblox-data.py"))
data = importlib.util.module_from_spec(spec)
spec.loader.exec_module(data)


def item(name, **more):
    return {"name": name, "tags": [], "deprecation_message": "", **more}


def security(read="None", write="None"):
    return {"read": read, "write": write}


DOCS = {
    "version": ["0.1.0", "version-abc"],
    "globals": [{"functions": [item("wait", tags=["Deprecated"], deprecation_message="Use `Library.task.wait()`.")]}],
    "libraries": [{"name": "task", "type": "library", "functions": [item("task.wait")]}],
    "enums": [{"name": "Shape", "items": [item("Ball")]}],
    "datatypes": [{"name": "Vector3", "type": "datatype", "constructors": [item("Vector3.new")],
                   "properties": [item("Vector3.X", type="number")]}],
    "classes": [
        {"name": "Instance", "inherits": [], "tags": ["NotCreatable"],
         "methods": [item("Instance:GetChildren", returns=[{"type": "List<Instance>"}]),
                     item("Instance:Destroy", returns=[{"type": "()"}])],
         "events": [item("Instance.Changed", parameters=[{"type": "string"}, {"type": "Tuple"}])]},
        {"name": "Part", "inherits": ["Instance"], "tags": [],
         "properties": [item("Part.Shape", type="Enum.Shape", security=security()),
                        item("Part.Mass", type="float", security=security(write="RobloxScriptSecurity")),
                        item("Part.Weld", type="Instance?", security=security())]},
    ],
}


def of(name, category="Primitive"):
    return {"Name": name, "Category": category}


def member(kind, name, **more):
    return {"MemberType": kind, "Name": name, "Security": "None", **more}


def prop(name, kind, write="None"):
    return {**member("Property", name, ValueType=kind), "Security": {"Read": "None", "Write": write}}


DUMP = {
    "Enums": [{"Name": "Shape", "Items": [{"Name": "Ball"}]}],
    "Classes": [
        {"Name": "Instance", "Superclass": "<<<ROOT>>>", "Tags": ["NotCreatable"], "Members": [
            member("Function", "GetChildren", ReturnType=of("Instances", "Group")),
            member("Function", "Destroy", ReturnType=of("null")),
            member("Event", "Changed", Parameters=[{"Type": of("string")}, {"Type": of("Tuple", "Group")}])]},
        {"Name": "Part", "Superclass": "Instance", "Members": [
            prop("Shape", of("Shape", "Enum")), prop("Mass", of("float"), "RobloxScriptSecurity"),
            prop("Weld", of("Instance", "Class"))]},
    ],
}


def made(change=lambda docs, dump: None, rows=""):
    docs, dump = copy.deepcopy(DOCS), copy.deepcopy(DUMP)
    change(docs, dump)
    corrections = data.Corrections(rows)
    lines = data.make(docs, dump, corrections).splitlines()
    return [line for line in lines if not line.startswith("#")], corrections.problems()


class Generator(unittest.TestCase):
    def test_two_lists_that_agree(self):
        lines, problems = made()
        self.assertEqual(problems, [])
        self.assertEqual(lines, [
            "G wait!task.wait", "L task wait", "L Vector3 new", "E Shape Ball", "D Vector3 ^X=number",
            "C Instance - N :GetChildren={Instance} :Destroy ~Changed=string",
            "C Part Instance - .Shape=Enum.Shape ^Mass=number .Weld=Instance?",
        ])

    def test_a_difference_needs_a_line(self):
        def new_things(docs, dump):
            dump["Enums"][0]["Items"].append({"Name": "Cylinder"})
            dump["Classes"][1]["Members"].append(prop("Color", of("Color3", "DataType")))
            dump["Classes"].append({"Name": "Wedge", "Superclass": "Part", "Members": []})
            dump["Classes"][1]["Members"][0]["ValueType"] = of("string")

        _, problems = made(new_things)
        self.assertEqual(sorted(problems), [
            "no line for class only dump: Wedge", "no line for item only dump: Shape.Cylinder",
            "no line for member only dump: Part.Color",
            "no line for type: Part.Shape: Enum.Shape in the docs, string in the dump",
        ])
        rows = "\n".join([
            "class only dump\t*\tdump\tnew", "item only dump\t*\tdump\tnew", "member only dump\tPart.*\tneither\tclosed",
            "type\tPart.Shape\tdump\tthe docs are old",
        ])
        lines, problems = made(new_things, rows)
        self.assertEqual(problems, [])
        self.assertIn("E Shape Ball Cylinder", lines)
        self.assertIn("C Part Instance - .Shape=string ^Mass=number .Weld=Instance?", lines)
        self.assertIn("C Wedge Part U", lines)

    def test_what_differs_in_other_ways(self):
        def differ(docs, dump):
            docs["classes"][1]["tags"] = ["Deprecated"]
            docs["classes"][1]["inherits"] = ["Object"]
            docs["classes"][1]["properties"][0]["tags"] = ["ReadOnly"]
            docs["classes"][1]["properties"].append(item("Part.Old Name", type="float", security=security()))
            docs["classes"][1]["properties"].append(item("Part.Gone", type="float", security=security()))
            dump["Classes"][0]["Members"][1]["Tags"] = ["Deprecated"]

        _, problems = made(differ)
        self.assertEqual(sorted(problem.split(": ")[0][12:] for problem in problems),
                         ["flag", "member only docs", "name", "outdated", "parent", "read-only"])

    def test_a_line_that_nothing_needs(self):
        _, problems = made(rows="type\tPart.Shape\tdump\tthe docs are old")
        self.assertEqual(problems, ["nothing needs this line any more: type Part.Shape"])

    def test_a_line_without_a_reason(self):
        for row in ("type\tPart.Shape\tdump", "type\tPart.Shape\tdump\t", "type\tPart.Shape\tboth\twhy"):
            with self.assertRaises(SystemExit):
                data.Corrections(row)

    def test_what_neither_list_has(self):
        lines, _ = made(rows="add\tG Wait!task.wait\tdump\tworks\nadd\tVector3 :Dot=number\tdump\tworks")
        self.assertIn("G Wait!task.wait", lines)
        self.assertIn("D Vector3 ^X=number :Dot=number", lines)

    def test_what_a_new_version_changes(self):
        old = "G wait\nE Shape Ball Box\nC Part - - .Size .Color .Old!\nC Seat Part - .Sit"
        new = "G wait!task.wait\nE Shape Ball Wedge\nC Part - - .Size!Scale .Glow .Old\nC Truss Part - .Style"
        self.assertEqual(data.changes(old, new), [
            "new: Enum.Shape.Wedge", "new: Part.Glow", "new: Truss",
            "gone: Enum.Shape.Box", "gone: Part.Color", "gone: Seat",
            "outdated: Part.Size", "outdated: wait", "no longer outdated: Part.Old",
        ])
        self.assertEqual(data.changes(new, new), [])


if __name__ == "__main__":
    unittest.main()
