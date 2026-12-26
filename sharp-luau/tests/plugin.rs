//! Runs the finished Studio plugin in a stand-in for Studio, against the real checker.
//! Build the plugin first: `node build.mjs` in the folder above.
//! `CRC_ONLY="undo"` runs only the tests whose name has that text. `CRC_SEED` is the first number for random actions.

mod support;

const MODULES: &str =
    "local P = { Cleaner = CleanerModule, Paths = PathsModule, Fixes = FixesModule, Program = ProgramModule, \
    Settings = SettingsModule, Report = ReportModule, Objects = ObjectsModule, Tree = TreeModule, Scanner = ScannerModule, \
    Playtest = PlaytestModule, Look = LookModule, Ways = WaysModule, session = session }";

/// A script that has a stand-in for Studio, and a function that starts the plugin in it.
fn with_plugin(plugin: &str, modules: &str, rest: &[&str]) -> String {
    let studio = include_str!("../../tests/fake-studio.luau");
    let globals = "game workspace Enum task os elapsedTime DateTime Instance Vector3 CFrame Color3 Vector2 TweenInfo UDim UDim2 Font DockWidgetPluginGuiInfo version settings plugin print";
    let names: Vec<_> = globals.split(' ').collect();
    let values: Vec<_> = names.iter().map(|name| format!("g.{name}")).collect();
    format!(
        "{studio}\nlocal function startPlugin(studio: any): any\nstudio.startHistory()\nlocal g = studio.globals\n\
         local {}: any = {}\n{plugin}\n{modules}\nreturn P\nend\n{}",
        names.join(", "),
        values.join(", "),
        rest.join("\n")
    )
}

/// The script inside a plugin file.
fn script(file: &str) -> &str {
    let start = file.find("<![CDATA[").expect("the script") + "<![CDATA[".len();
    &file[start..file.find("]]>").expect("its end")]
}

#[test]
fn the_plugin_passes_its_tests() {
    let only = std::env::var("CRC_ONLY").map_or("nil".into(), |only| format!("{only:?}"));
    let seed = std::env::var("CRC_SEED").map_or(1, |seed| seed.parse::<u32>().expect("CRC_SEED: a number"));
    let source = with_plugin(
        script(include_str!("../../dist/ChatRuleChecker.rbxmx")),
        MODULES,
        &[
            include_str!("../../tests/runner.luau"),
            "local sharedStudio = newStudio()\nlocal P = startPlugin(sharedStudio)\nlocal Instance, Color3 = sharedStudio.globals.Instance, sharedStudio.globals.Color3",
            &format!("local FIRST_SEED = {seed}"),
            include_str!("../../tests/shared-tests.luau"),
            include_str!("../../tests/plugin-tests.luau"),
            &format!("assert(runTests('', {only}) == 0, 'some tests failed')"),
        ],
    );
    support::run("plugin", &source);
}

/// The self-test for the real Studio also has to pass in the stand-in. Where the two differ, the stand-in is wrong.
/// `node tests/run-all.mjs` makes the files and sets `CRC_SELF_TEST` to their folder.
#[test]
#[ignore = "needs the files that tests/studio-test.mjs makes"]
fn the_self_test_passes_in_the_stand_in() {
    let folder = std::env::var("CRC_SELF_TEST").expect("CRC_SELF_TEST: the folder that tests/studio-test.mjs wrote to");
    let read =
        |name: &str| std::fs::read_to_string(format!("{folder}/{name}")).expect("run tests/studio-test.mjs first");
    let place = format!("local PLACE = [==[{}]==]", read("TestGame.rbxlx"));
    let test = read("SelfTest.rbxmx");
    support::run(
        "self-test",
        &with_plugin(script(&test), "", &[&place, include_str!("../../tests/self-test-here.luau")]),
    );
}

/// Measures how long the plugin takes. See docs/testing.md.
#[test]
#[ignore = "this measures, and proves nothing"]
fn benchmark() {
    let plugin = script(include_str!("../../dist/ChatRuleChecker.rbxmx"));
    support::run("benchmark", &with_plugin(plugin, "local P = {}", &[include_str!("../../tests/benchmark.luau")]));
}

/// Writes what the window looks like, for tests/panel-pictures.mjs.
#[test]
#[ignore = "this draws, and proves nothing"]
fn pictures() {
    let plugin = script(include_str!("../../dist/ChatRuleChecker.rbxmx"));
    support::run("pictures", &with_plugin(plugin, "local P = {}", &[include_str!("../../tests/panel-pictures.luau")]));
}
