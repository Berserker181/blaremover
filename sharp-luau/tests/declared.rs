//! What the types that people write say about a value, and the hints that come from them. Such a hint is never an error:
//! nobody checks the types while a game runs.

use sharp_luau::diag::Severity;
use sharp_luau::lint::{check, errors_in, mistakes_in};
use sharp_luau::parser::parse;

/// The rule, the code, and a part of the message.
const FINDS: &[(&str, &str, &str)] = &[
    // The twelve types of Roblox that the plan names.
    ("UnknownMember", "return function(v: Vector2) return v.Magnitud end", "did you mean 'Magnitude'"),
    ("ReadOnlyMember", "return function(v: Vector3) v.X = 5 end", "make a new Vector3"),
    ("TypeMismatch", "return function(c: CFrame) return c + 5 end", "Adding a CFrame and a number fails"),
    ("UnknownMember", "return function(c: Color3) return c.Rd end", "Color3"),
    ("ReadOnlyMember", "return function(u: UDim2) u.X = nil end", "UDim2"),
    ("MethodCall", "return function(i: Instance) i.Destroy() end", "colon"),
    ("UnknownMember", "return function(m: Model) m:PivotToo(CFrame.new()) end", "did you mean 'PivotTo'"),
    ("ReadOnlyMember", "return function(p: BasePart) p.AssemblyMass = 5 end", "BasePart"),
    ("UnknownMember", "return function(p: Player) p:Kik() end", "did you mean 'Kick'"),
    ("UnknownMember", "return function(h: Humanoid) h.Helth = 5 end", "did you mean 'Health'"),
    ("UnknownMember", "return function(s: RBXScriptSignal) s:Conect(print) end", "did you mean 'Connect'"),
    ("UnknownMember", "return function(c: RBXScriptConnection) c:Disconect() end", "did you mean 'Disconnect'"),
    // Services, enums and classes that inherit something.
    ("UnknownMember", "return function(s: Players) s:GetPlayer() end", "did you mean 'GetPlayers'"),
    ("TypeMismatch", "return function(k: Enum.KeyCode) return k == 'E' end", "never equals"),
    ("UnknownMember", "return function(p: Part) p.Trnsparency = 1 end", "did you mean 'Transparency'"),
    // A value that can be nil is still of that type if it is there.
    ("UnknownMember", "return function(p: Player?) if p then p:Kik() end end", "did you mean 'Kick'"),
    ("UnknownMember", "return function(p: Player | nil) if p then p:Kik() end end", "did you mean 'Kick'"),
    // Variables, casts, loops, and what a function gives back.
    ("UnknownMember", "local p: Player = shared.p p:Kik()", "line 1"),
    ("UnknownMember", "(shared.p :: Player):Kik()", "did you mean 'Kick'"),
    ("UnknownMember", "local p = shared.p :: Player p:Kik()", "did you mean 'Kick'"),
    ("UnknownMember", "for _, p: Player in shared.all do p:Kik() end", "did you mean 'Kick'"),
    ("UnknownMember", "return function(all: {Player}) for _, p in all do p:Kik() end end", "did you mean 'Kick'"),
    (
        "UnknownMember",
        "return function(all: {Player}) for _, p in ipairs(all) do p:Kik() end end",
        "did you mean 'Kick'",
    ),
    ("UnknownMember", "return function(all: {[Player]: number}) for p in pairs(all) do p:Kik() end end", "'Kick'"),
    ("UnknownMember", "return function(all: {Player}) all[1]:Kik() end", "did you mean 'Kick'"),
    ("UnknownMember", "local function get(): Player return shared.p end get():Kik()", "did you mean 'Kick'"),
    (
        "UnknownMember",
        "local function get(): (number, Player) return 1, shared.p end local _, p = get() p:Kik()",
        "'Kick'",
    ),
    ("UnknownMember", "local M = {} function M.get(): Player return shared.p end M.get():Kik()", "did you mean 'Kick'"),
    ("UnknownMember", "return function(get: (number) -> Player) get(1):Kik() end", "did you mean 'Kick'"),
    // Types of the script itself.
    ("UnknownMember", "type Data = {Owner: Player} return function(d: Data) d.Owner:Kik() end", "did you mean 'Kick'"),
    ("UnknownMember", "type Owned = {Owner: Player} return function(d: Model & Owned) d.Owner:Kik() end", "'Kick'"),
    (
        "UnknownMember",
        "type Data = {Price: number} return function(d: Data) return d.Prise end",
        "did you mean 'Price'",
    ),
    ("UnknownMember", "type Data = {Price: number} return function(d: Data) d.Prise = 1 end", "did you mean 'Price'"),
    (
        "UnknownMember",
        "type Box<T> = {Value: T} return function(b: Box<Player>) b.Value:Kik() end",
        "did you mean 'Kick'",
    ),
    ("TypeMismatch", "type Id = number return function(id: Id) return id == 'a' end", "never equals"),
    ("TypeMismatch", "return function(n: number) return n.Name end", "This is a number"),
    // Values that don't fit.
    (
        "TypeMismatch",
        "local function give(n: number) return n end give('5')",
        "'n' takes a number, but this is a string",
    ),
    (
        "TypeMismatch",
        "local M = {} function M.give(p: Player, n: number) end M.give(shared.p, true)",
        "'n' takes a number",
    ),
    ("TypeMismatch", "local M = {} function M:give(n: number) end M:give('a')", "'n' takes a number"),
    ("TypeMismatch", "local function give(p: Part) return p end give(Instance.new('Sound'))", "'p' takes a Part"),
    ("TypeMismatch", "local n: number = 'five' print(n)", "'n' takes a number"),
    ("TypeMismatch", "type Item = {Price: number} local i: Item = {Price = 'five'} print(i)", "'Price' takes a number"),
    (
        "TypeMismatch",
        "type Item = {Price: number} return function(): Item return {Price = 'five'} end",
        "'Price' takes",
    ),
    (
        "TypeMismatch",
        "type Item = {Price: number} return function(i: Item) i.Price = 'five' end",
        "'Price' takes a number",
    ),
    (
        "TypeMismatch",
        "local all: {number} = {1, 'two', 3} print(all)",
        "This list takes a number, but this is a string",
    ),
    ("TypeMismatch", "type A = {B: {C: number}} local a: A = {B = {C = true}} print(a)", "'C' takes a number"),
    ("TypeMismatch", "local n: number = 5 n = 'five' print(n)", "'n' takes a number"),
    ("TypeMismatch", "local function count(): number return 'five' end print(count())", "gives back a number"),
];

const SILENT: &[&str] = &[
    // Asked, so it is something else than its type says.
    "return function(x: Instance): CFrame? if typeof(x) == 'CFrame' then return x end return nil end",
    "return function(x: Instance) if x:IsA('Humanoid') then x.Health = 5 end end",
    // It can't be both, so nothing more is known.
    "return function(x: Instance): BasePart? if x:IsA('Model') and x:IsA('BasePart') then return x end return nil end",
    // Tables that fit, or that have one of several types.
    "type Item = {Price: number?, Name: string} local i: Item = {Name = 'Bow'} print(i)",
    "type Item = {Price: number} | {Name: string} local i: Item = {Price = 'five', Name = 'Bow'} print(i)",
    "local all: {number | string} = {1, 'two', 3} print(all)",
    "type Item = {Price: number} return function(i: Item) i.Price = nil end",
    "type Item = {Price: any} return function(i: Item) i.Price = 'five' end",
    // A name could be that of a child, and a more specific class can have more.
    "return function(m: Model) return m.Door end",
    "return function(i: Instance) if i:IsA('BasePart') then i.Anchored = true end end",
    // Nobody says what these are.
    "return function(p: any) p:Kik() end",
    "return function(p: unknown) return p end",
    "return function(p: Types.Player) p:Kik() end",
    "return function<T>(p: T) p:Kik() end",
    "return function<Player>(p: Player) p:Kik() end",
    "return function(p: Player | Model) p:Kik() end",
    "return function(p: Player & Extra) p:Kik() end",
    "type Player = {Kik: () -> ()} return function(p: Player) p.Kik() end",
    "return function(p: Player) (p :: any):Kik() end",
    "return function(p: Player) local q: any = p q:Kik() end",
    "do type Data = {A: number} end type Data = {Name: string} return function(d: Data) return d.Nam end",
    // Something else can be in the table too.
    "type Data = {Price: number, [string]: any} return function(d: Data) return d.Prise end",
    "type Data = {Price: number} & Other return function(d: Data) return d.Prise end",
    "type Data = typeof(setmetatable({}, {})) return function(d: Data) return d.Prise end",
    "type Data = {Price: number} return function(d: Data) return d.Other end",
    // It fits.
    "local function give(n: number?) return n end give(nil) give(5)",
    "local function give(n: number | string) return n end give('5')",
    "local function give(a: 'Buy' | 'Sell') return a end give('Buy')",
    "local function give(p: BasePart) return p end give(Instance.new('Part'))",
    "local function give(p: Instance) return p end give(shared.p :: Part) give(workspace)",
    "local function give(p: Part) return p end give(shared.p :: Instance)",
    "local function give(f: () -> ()) f() end give(print) give(function() end)",
    "local function give(t: {number}) return t end give({1, 2}) give({})",
    "local function give(k: Enum.KeyCode) return k end give(Enum.KeyCode.E)",
    "local function give(v: Vector3) return v end give(Vector3.new() * 2)",
    "local function give(...: number) return ... end give('a')",
    "local x: number print(x)",
    // The type says what it is before the check, and the check says more.
    "return function(p: Player?) if p == nil then return end p:Kick() end",
    "return function(f: () -> ()) if type(f) == 'table' then print(f.x) end end",
    "return function(p: Part) if typeof(p) == 'table' then p._real() end end",
    "return function(f: () -> ()) if typeof(f) == 'Instance' then f:Destroy() end end",
    "local function get(): Player local p = (Instance.new('Folder') :: any) :: Player return p end get()",
    // A type that goes round in a circle.
    "type A = B type B = A return function(a: A) return a.x end",
    "type Node = {Next: Node?} return function(n: Node) return n.Next.Next.Next end",
];

#[test]
fn a_type_gives_hints() {
    let mut wrong = Vec::new();
    for (rule, source, part) in FINDS {
        let found = check(source.as_bytes());
        let fits = found.iter().any(|one| one.rule == *rule && one.message.contains(part));
        let only_warns = found.iter().all(|one| one.severity == Severity::Warning);
        if !fits || !only_warns {
            wrong.push(format!("{source}\n    {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), FINDS.len(), wrong.join("\n"));
}

#[test]
fn a_type_gives_no_wrong_hints() {
    let mut wrong = Vec::new();
    for source in SILENT {
        let found = check(source.as_bytes());
        // Other rules have tests of their own.
        let about = |rule| ["Syntax", "TypeMismatch", "UnknownMember", "ReadOnlyMember", "MethodCall"].contains(&rule);
        if found.iter().any(|one| about(one.rule)) {
            wrong.push(format!("{source}\n    {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), SILENT.len(), wrong.join("\n"));
}

/// The plugin shows what certainly fails, and a type is no proof of that.
#[test]
fn a_type_is_no_proof() {
    for (_, source, _) in FINDS {
        let parsed = parse(source.as_bytes());
        assert_eq!(errors_in(source.as_bytes(), &parsed), [], "{source}");
        let parsed = parse(source.as_bytes());
        assert_eq!(mistakes_in(source.as_bytes(), &parsed), [], "{source}");
    }
}

/// It says where the type is written.
#[test]
fn a_hint_shows_the_type() {
    let found = check(b"local M = {}\nfunction M.kick(player: Player)\n\tplayer:Kik()\nend\nreturn M");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].message, "Player has no method 'Kik'; did you mean 'Kick'? (According to the type on line 2)");
}

/// Both looks go past the same places. What the second one has nothing to say about stays as the first one left it.
#[test]
fn the_second_look_leaves_the_first_one_alone() {
    let code = "return function(n, m: number)\n\tlocal a = 1\n\tif n > 5 and n < 3 then print(n) end\n\tlocal b\n\tprint(m == 'x', a + b)\nend";
    let found = check(code.as_bytes());
    let rules: Vec<_> = found.iter().map(|one| (one.rule, one.because.len())).collect();
    let plain = check(code.replace(": number", "").as_bytes());
    let mut expected: Vec<_> = plain.iter().map(|one| (one.rule, one.because.len())).collect();
    let hint = found.iter().position(|one| one.message.contains("According to the type")).expect("a hint");
    expected.insert(hint, ("TypeMismatch", 0));
    assert_eq!(rules, expected);
    assert!(plain.iter().any(|one| one.rule == "ImpossibleCondition"));
}
