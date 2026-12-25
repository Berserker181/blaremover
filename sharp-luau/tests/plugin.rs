//! Runs the finished Studio plugin in a stand-in for Studio, against the real checker.
//! Build the plugin first: `node build.mjs` in the folder above.

mod support;

#[test]
fn the_plugin_works_from_start_to_finish() {
    let plugin = include_str!("../../dist/ChatRuleChecker.rbxmx");
    let start = plugin.find("<![CDATA[").expect("the script") + "<![CDATA[".len();
    let plugin = &plugin[start..plugin.find("]]>").expect("its end")];
    let studio = include_str!("../../tests/fake-studio.luau");
    let check = include_str!("../../tests/plugin-check.luau");
    support::run("plugin", &format!("{studio}\n{plugin}\n{check}"));
}
