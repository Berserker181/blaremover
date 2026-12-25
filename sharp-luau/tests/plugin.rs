//! Runs the finished Studio plugin in a stand-in for Studio, against the real checker.
//! Build the plugin first: `node build.mjs` in the folder above.
//! `CRC_ONLY="undo"` runs only the tests whose name has that text.

mod support;

const MODULES: &str = "local P = { Cleaner = CleanerModule, Paths = PathsModule, Fixes = FixesModule, Program = ProgramModule, \
    Settings = SettingsModule, Report = ReportModule, Objects = ObjectsModule, Scanner = ScannerModule, \
    Playtest = PlaytestModule, session = session }";

/// A script that has a stand-in for Studio, and a function that starts the plugin in it.
fn with_plugin(plugin: &str, modules: &str, rest: &[&str]) -> String {
    let studio = include_str!("../../tests/fake-studio.luau");
    let globals = "game workspace Enum task os Instance Vector3 CFrame Color3 UDim UDim2 Font DockWidgetPluginGuiInfo version settings plugin";
    let names: Vec<_> = globals.split(' ').collect();
    let values: Vec<_> = names.iter().map(|name| format!("g.{name}")).collect();
    format!(
        "{studio}\nlocal function startPlugin(studio: any): any\nlocal g = studio.globals\n\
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
    let source = with_plugin(
        script(include_str!("../../dist/ChatRuleChecker.rbxmx")),
        MODULES,
        &[
            include_str!("../../tests/runner.luau"),
            "local sharedStudio = newStudio()\nlocal P = startPlugin(sharedStudio)\nlocal Instance = sharedStudio.globals.Instance",
            include_str!("../../tests/shared-tests.luau"),
            include_str!("../../tests/plugin-tests.luau"),
            &format!("assert(runTests('', {only}) == 0, 'some tests failed')"),
        ],
    );
    support::run("plugin", &source);
}

/// Measures how long the plugin takes. Run it with `node tests/benchmark.mjs`.
#[test]
#[ignore = "this measures, and proves nothing"]
fn benchmark() {
    let plugin = script(include_str!("../../dist/ChatRuleChecker.rbxmx"));
    support::run("benchmark", &with_plugin(plugin, "local P = {}", &[include_str!("../../tests/benchmark.luau")]));
}
