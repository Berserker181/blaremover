//! What the plugin and the program promise each other: src/server.rs says it in words. These tests ask the program
//! directly. tests/server.rs does it over a real connection, and tests/plugin.rs with the real plugin.

use std::time::{Duration, Instant};

use sharp_luau::json::{map, Json};
use sharp_luau::server::{written, Server};

/// Reads JSON that a test wrote with ' instead of ", because that is easier to read here.
fn json(text: &str) -> Json {
    Json::parse(&text.replace('\'', "\"")).unwrap_or_else(|why| panic!("{why}: {text}"))
}

fn post(server: &Server, path: &str, body: &Json) -> (u16, Json) {
    written(server.answer(path, &body.to_string(), |_| ()))
}

/// One check in one window.
struct Window<'a> {
    server: &'a Server,
    check: Json,
}

impl<'a> Window<'a> {
    fn new(server: &'a Server, name: &str) -> Self {
        let body = json(&format!("{{'protocol':4,'oldest':4,'window':'{name}'}}"));
        let (status, answer) = post(server, "/start", &body);
        assert_eq!(status, 200, "{answer}");
        Self { server, check: answer.get("check").expect("a name").clone() }
    }

    fn post(&self, path: &str, body: &str) -> (u16, Json) {
        let Json::Map(mut entries) = json(body) else { panic!("a map") };
        entries.push(("check".into(), self.check.clone()));
        post(self.server, path, &Json::Map(entries))
    }

    fn ask(&self, path: &str, body: &str) -> Json {
        let (status, answer) = self.post(path, body);
        assert_eq!(status, 200, "{path} {body}: {answer}");
        answer
    }

    fn check(&self, revision: usize) -> Json {
        self.ask("/check", &format!("{{'revision':{revision},'numbers':[],'items':[]}}"))
    }

    /// Each finding as its rule, script, version of the text, place and line.
    fn findings(&self, revision: usize) -> Vec<String> {
        let answer = self.check(revision);
        assert_eq!(answer.get("check"), Some(&self.check), "the answer says which check it is about");
        assert_eq!(answer.get("revision").and_then(Json::index), Some(revision));
        let show = |finding: &Json| {
            let part = |name: &str| finding.get(name).map(Json::to_string).unwrap_or_default().replace('"', "");
            ["rule", "script", "text", "where", "line"].map(part).join(" ")
        };
        answer.get("findings").and_then(Json::list).expect("a list").iter().map(show).collect()
    }
}

const FOLDERS: &str = "{'id':10,'name':'ServerScriptService','class':'ServerScriptService'},
    {'id':11,'name':'Shops','class':'Folder','parent':10}";
const LOOP: &str = "while true do end";

fn script(id: usize, name: &str, version: usize, source: &str) -> String {
    format!("{{'id':{id},'name':'{name}','class':'Script','parent':11,'run':'Legacy','enabled':true,'text':{version},'source':'{source}'}}")
}

#[test]
fn both_sides_agree_on_a_protocol_or_say_who_is_too_old() {
    let server = Server::default();
    let start = |body: &str| post(&server, "/start", &json(body));
    let chosen = |body: &str| start(body).1.get("protocol").and_then(Json::index);
    assert_eq!(chosen("{'protocol':4,'oldest':4}"), Some(4));
    assert_eq!(chosen("{'protocol':3}"), Some(3), "a plugin from before still works");
    assert_eq!(chosen("{'protocol':9,'oldest':4}"), Some(4), "a newer plugin that still knows an old way");
    let refused = |body: &str| {
        let (status, answer) = start(body);
        assert_eq!(status, 400, "{body}");
        // This is how a plugin knows which side is old, whatever the words are.
        assert_eq!(answer.get("oldest").and_then(Json::index), Some(3));
        assert_eq!(answer.get("newest").and_then(Json::index), Some(4));
        answer.get("error").and_then(Json::text).expect("words").to_owned()
    };
    assert!(refused("{'protocol':9,'oldest':8}").starts_with("The checker program is older"));
    assert!(refused("{'protocol':2}").starts_with("This plugin is older"));
    for wrong in ["{}", "{'protocol':null}", "{'protocol':'4'}", "{'protocol':-1}"] {
        refused(wrong);
    }
}

#[test]
fn two_scripts_with_one_name_stay_two() {
    let server = Server::default();
    let window = Window::new(&server, "A");
    let (first, second) = (script(1, "Main", 1, "print(1)"), script(2, "Main", 1, LOOP));
    window.ask("/scripts", &format!("{{'revision':1,'scripts':[{first},{second}],'objects':[{FOLDERS}]}}"));
    let place = "ServerScriptService.Shops.Main 1";
    assert_eq!(window.findings(1), [format!("freezing-loop 2 1 {place}")]);
    // They swap their texts.
    let (first, second) = (script(1, "Main", 2, LOOP), script(2, "Main", 2, "print(1)"));
    window.ask("/scripts", &format!("{{'revision':2,'scripts':[{first},{second}]}}"));
    assert_eq!(window.findings(2), [format!("freezing-loop 1 2 {place}")]);
    // One goes, the other stays.
    window.ask("/scripts", "{'revision':3,'scripts':[],'remove':[2]}");
    assert_eq!(window.findings(3), [format!("freezing-loop 1 2 {place}")]);
}

#[test]
fn a_renamed_folder_changes_every_path_without_the_texts() {
    let server = Server::default();
    let window = Window::new(&server, "A");
    let scripts = [script(1, "One", 1, LOOP), script(2, "Two", 1, LOOP)].join(",");
    window.ask("/scripts", &format!("{{'revision':1,'scripts':[{scripts}],'objects':[{FOLDERS}]}}"));
    let renamed = "{'id':11,'name':' \\t','class':'Folder','parent':10}";
    window.ask("/scripts", &format!("{{'revision':2,'scripts':[],'objects':[{renamed}]}}"));
    let place = "ServerScriptService.(blank name)";
    let wanted = [format!("freezing-loop 1 1 {place}.One 1"), format!("freezing-loop 2 1 {place}.Two 1")];
    assert_eq!(window.findings(2), wanted);
    // A script can move and get another name without its text too. Only the number of the text says that it is the same.
    let moved = "{'id':1,'name':'Uno','class':'Script','parent':10,'text':1}";
    window.ask("/scripts", &format!("{{'revision':3,'scripts':[{moved}]}}"));
    assert_eq!(window.findings(3)[0], "freezing-loop 1 1 ServerScriptService.Uno 1");
}

#[test]
fn late_and_lost_messages_are_refused() {
    let server = Server::default();
    let window = Window::new(&server, "A");
    let send = |revision: usize, scripts: &str, objects: &str| {
        window.post("/scripts", &format!("{{'revision':{revision},'scripts':[{scripts}],'objects':[{objects}]}}")).0
    };
    assert_eq!(send(5, &script(1, "Main", 2, LOOP), FOLDERS), 200);
    // An older message comes after a newer one.
    assert_eq!(send(4, &script(1, "Main", 1, "print(1)"), ""), 409);
    assert_eq!(window.findings(5), ["freezing-loop 1 2 ServerScriptService.Shops.Main 1"]);
    // The plugin thinks the program knows a text that it never got, or an older one.
    assert_eq!(send(6, "{'id':1,'name':'Main','class':'Script','parent':11,'text':3}", ""), 409);
    assert_eq!(send(6, "{'id':7,'name':'New','class':'Script','parent':11,'text':1}", ""), 409);
    // Nothing of a refused message counts.
    assert_eq!(window.findings(5).len(), 1);
    // A check, or a fix, for another state of the game.
    let status =
        |path: &str, rest: &str| window.post(path, &format!("{{'numbers':[],'items':[],'findings':[1],{rest}}}")).0;
    assert_eq!(status("/check", "'revision':4"), 409);
    assert_eq!(status("/check", "'revision':5,'count':2"), 409);
    assert_eq!(status("/check", "'revision':5,'count':1"), 200);
    assert_eq!(status("/fix", "'revision':6"), 409);
    assert_eq!(status("/fix", "'revision':5"), 200);
}

#[test]
fn a_tree_that_cannot_be_is_refused() {
    let server = Server::default();
    for objects in [
        "",                                                  // The parent never came.
        "{'id':11,'name':'A','class':'Folder','parent':11}", // Inside itself.
        "{'id':11,'name':'A','class':'Folder','parent':12},{'id':12,'name':'B','class':'Folder','parent':11}",
    ] {
        let window = Window::new(&server, "A");
        let script = script(1, "Main", 1, LOOP);
        window.ask("/scripts", &format!("{{'revision':1,'scripts':[{script}],'objects':[{objects}]}}"));
        assert_eq!(window.post("/check", "{'numbers':[],'items':[]}").0, 409, "{objects}");
        window.ask("/snapshot", "{}");
    }
}

#[test]
fn refuses_things_that_make_no_sense() {
    let server = Server::default();
    let window = Window::new(&server, "A");
    let good = "'id':1,'name':'Main','class':'Script','text':1,'source':''";
    let scripts = [
        "'name':'Main','class':'Script','source':''".to_owned(),
        "'id':1,'class':'Script','source':''".to_owned(),
        "'id':1,'name':'Main','source':''".to_owned(),
        format!("{good},'parent':'Workspace'"),
        format!("{good},'enabled':1"),
        format!("{good},'run':false"),
        format!("{good},'tags':[1]"),
        format!("{good},'attributes':[1]"),
        format!("{good},'attributes':{{'a':[]}}"),
        "'id':1,'name':'Main','class':'Script','text':1.5,'source':''".to_owned(),
    ];
    for script in scripts {
        assert_eq!(window.post("/scripts", &format!("{{'scripts':[{{{script}}}]}}")).0, 400, "{script}");
    }
    let twice = format!("{{'scripts':[{{{good}}},{{{good}}}]}}");
    assert_eq!(window.post("/scripts", &twice).0, 400);
    for rest in ["'objects':1", "'remove':['1']", "'revision':'1'"] {
        assert_eq!(window.post("/scripts", &format!("{{'scripts':[],{rest}}}")).0, 400, "{rest}");
    }
    assert_eq!(window.findings(0), Vec::<String>::new());
}

#[test]
fn keeps_everything_that_the_plugin_says_about_a_thing() {
    let server = Server::default();
    let window = Window::new(&server, "A");
    let main = "{'id':1,'name':'Main','class':'Script','parent':10,'text':3,'run':'Client','enabled':false,'source':'print(1)',\
        'tags':['Shop','Lava'],'attributes':{'Price':5,'Name':'x','Open':true}}";
    let objects = "{'id':10,'name':'Workspace','class':'Workspace'},
        {'id':12,'name':'Target','class':'ObjectValue','parent':1,'value':10,'attributes':[]}";
    window.ask("/scripts", &format!("{{'revision':8,'scripts':[{main}],'objects':[{objects}]}}"));
    let wanted = "{'revision':8,'scripts':[{'id':1,'name':'Main','class':'Script','parent':10,'tags':['Shop','Lava'],\
        'attributes':{'Price':5,'Name':'x','Open':true},'text':3,'run':'Client','enabled':false,'path':'Workspace.Main'}],\
        'objects':[{'id':10,'name':'Workspace','class':'Workspace'},{'id':12,'name':'Target','class':'ObjectValue','parent':1,'value':10}]}";
    assert_eq!(window.ask("/snapshot", "{}"), json(wanted));
}

#[test]
fn the_kind_of_script_and_its_service_count() {
    let server = Server::default();
    let window = Window::new(&server, "A");
    let source =
        "script.Buy.OnServerEvent:Connect(function(player, amount) player.leaderstats.Cash.Value += amount end)";
    let one = |id: usize, class: &str, parent: usize, rest: &str| {
        format!("{{'id':{id},'name':'S','class':'{class}','parent':{parent},'text':1,'source':'{source}'{rest}}}")
    };
    let scripts = [
        one(1, "Script", 10, ",'run':'Legacy'"),
        one(2, "Script", 11, ",'run':'Client'"),
        one(3, "LocalScript", 11, ""),
        one(4, "ModuleScript", 10, ""),
    ]
    .join(",");
    // A service with another name is still that service.
    let objects =
        "{'id':10,'name':'My scripts','class':'ServerScriptService'},{'id':11,'name':'Workspace','class':'Workspace'}";
    window.ask("/scripts", &format!("{{'revision':1,'scripts':[{scripts}],'objects':[{objects}]}}"));
    let rules: Vec<_> =
        window.findings(1).iter().map(|it| it.split(' ').take(2).collect::<Vec<_>>().join(" ")).collect();
    assert_eq!(rules, ["client-amount 1", "client-stats 2", "client-stats 3", "client-amount 4"]);
}

#[test]
fn a_busy_window_does_not_push_out_the_others() {
    let server = Server::default();
    let quiet = Window::new(&server, "quiet");
    quiet
        .ask("/scripts", &format!("{{'revision':1,'scripts':[{}],'objects':[{FOLDERS}]}}", script(1, "Main", 1, LOOP)));
    let old = Window::new(&server, "busy");
    for _ in 0..20 {
        Window::new(&server, "busy");
    }
    assert_eq!(old.post("/snapshot", "{}").0, 410, "a window has room for a few checks only");
    assert_eq!(quiet.findings(1).len(), 1);
    // Many windows at once have a limit too. The one that was used longest ago goes.
    let windows: Vec<_> = (0..32).map(|number| Window::new(&server, &number.to_string())).collect();
    assert_eq!(quiet.post("/snapshot", "{}").0, 410);
    windows[0].ask("/snapshot", "{}");
}

#[test]
fn large_games_make_room_for_each_other() {
    let server = Server::with_room(25_000);
    let fill = |window: &Window| {
        let source = format!("--{}", "x".repeat(10_000));
        window.ask("/scripts", &format!("{{'revision':1,'scripts':[{}]}}", script(1, "Big", 1, &source)));
    };
    let windows = ["A", "B", "C"].map(|name| Window::new(&server, name));
    windows.iter().for_each(fill);
    let known = windows.each_ref().map(|window| window.post("/snapshot", "{}").0);
    assert_eq!(known, [410, 200, 200]);
}

// Playtests ---------------------------------------------------------------------------------------------------

// Checks that remember --------------------------------------------------------------------------

/// The parts of the work that don't depend on the computer.
fn work(answer: &Json) -> [usize; 5] {
    let work = answer.get("work").expect("what was done");
    ["changed", "parsed", "checked", "invalidated", "reused"]
        .map(|name| work.get(name).and_then(Json::index).expect(name))
}

#[test]
fn only_what_changed_is_checked_again() {
    let server = Server::default();
    let window = Window::new(&server, "one");
    let scripts: Vec<String> = (1..=9).map(|id| script(id, &format!("S{id}"), 1, "print(1)")).collect();
    window.ask("/scripts", &format!("{{'revision':1,'scripts':[{}],'objects':[{FOLDERS}]}}", scripts.join(",")));
    assert_eq!(work(&window.check(1)), [9, 9, 9, 0, 0]);
    window.ask("/scripts", &format!("{{'revision':2,'scripts':[{}]}}", script(4, "S4", 2, LOOP)));
    let answer = window.check(2);
    assert_eq!(work(&answer), [1, 1, 1, 0, 8]);
    assert_eq!(answer.get("work").and_then(|work| work.get("complete")), Some(&Json::Bool(false)));
    // The finding is about the newest text, also when nothing was checked for it.
    let wanted = ["freezing-loop 4 2 ServerScriptService.Shops.S4 1"];
    assert_eq!(window.findings(2), wanted);
    assert_eq!(work(&window.check(2)), [0, 0, 0, 0, 9]);
    // A folder with a new name changes what is shown, and nothing is read for that.
    window.ask(
        "/scripts",
        "{'revision':3,'scripts':[],'objects':[{'id':11,'name':'Market','class':'Folder','parent':10}]}",
    );
    assert_eq!(window.findings(3), ["freezing-loop 4 2 ServerScriptService.Market.S4 1"]);
    window.ask("/scripts", "{'revision':4,'scripts':[],'remove':[4]}");
    assert_eq!(window.findings(4), Vec::<String>::new());
}

/// Thousands of connected functions, which take seconds.
fn long_script(id: usize, version: usize) -> String {
    let line = |n| format!("r{n}.OnServerEvent:Connect(function(p, a) first.send(p, a) t[a](p) end)\\n");
    script(id, "Long", version, &(0..4000).map(line).collect::<String>())
}

#[test]
fn a_newer_request_stops_the_check_that_runs() {
    let server = Server::default();
    let window = Window::new(&server, "one");
    // Each line needs what all lines before it say. Many such scripts, so that the check goes on for much longer than
    // this test waits.
    let lines = "a = mix(a) .. a\\n".repeat(1000);
    let source = format!("local function mix(a) return a end\\nlocal function on(p, a)\\n{lines}print(a)\\nend\\nscript.R.OnServerEvent:Connect(on)");
    let scripts: Vec<_> = (101..301).chain([1]).map(|id| script(id, "Long", 1, &source)).collect();
    window.ask("/scripts", &format!("{{'revision':5,'scripts':[{}],'objects':[{FOLDERS}]}}", scripts.join(",")));
    let other = Window::new(&server, "two");
    let gone: Vec<_> = (101..301).map(|id| id.to_string()).collect();
    let newer = format!("{{'revision':6,'scripts':[{}],'remove':[{}]}}", script(1, "Long", 2, LOOP), gone.join(","));
    std::thread::scope(|scope| {
        let running = scope.spawn(|| window.post("/check", "{'revision':5,'numbers':[],'items':[]}"));
        std::thread::sleep(Duration::from_millis(300));
        // One that is late, and one of another window, don't stop it.
        let late = scope.spawn(|| window.post("/scripts", "{'revision':4,'scripts':[]}").0);
        let others = scope.spawn(|| other.post("/finish", "{}").0);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!running.is_finished());
        let sent = Instant::now();
        assert_eq!(window.post("/scripts", &newer).0, 200);
        let took = sent.elapsed();
        assert_eq!(running.join().expect("an answer").0, 409);
        assert!(took < Duration::from_millis(500), "it had to wait for {took:?}");
        assert_eq!((late.join().expect("an answer"), others.join().expect("an answer")), (409, 200));
    });
    assert_eq!(window.findings(6), ["freezing-loop 1 2 ServerScriptService.Shops.Long 1"]);
}

#[test]
fn a_script_that_takes_too_long_is_told_and_the_rest_is_checked() {
    let server = Server::default().with_steps(100_000);
    let window = Window::new(&server, "one");
    let scripts = [long_script(1, 1), script(2, "Short", 1, LOOP)].join(",");
    window.ask("/scripts", &format!("{{'revision':1,'scripts':[{scripts}],'objects':[{FOLDERS}]}}"));
    assert_eq!(
        window.findings(1),
        ["freezing-loop 2 1 ServerScriptService.Shops.Short 1", "unread-script 1 1 ServerScriptService.Shops.Long "]
    );
    // The rest of the work goes on without it.
    window.ask("/scripts", &format!("{{'revision':2,'scripts':[{}]}}", script(2, "Short", 2, "print(1)")));
    let answer = window.check(2);
    assert_eq!(work(&answer), [1, 1, 1, 0, 1]);
    assert_eq!(answer.get("findings").and_then(Json::list).map(<[Json]>::len), Some(1));
}

fn process(start: f64, clock: f64) -> String {
    format!("'process':{{'start':{start},'clock':{clock}}}")
}

fn report(server: &Server, process: &str, notes: &[&str]) {
    let events: Vec<_> = notes.iter().map(|note| map([("note", (*note).into())])).collect();
    let body = json(&format!("{{{process},'events':{}}}", Json::List(events)));
    assert_eq!(post(server, "/report", &body).0, 200);
}

/// The notes that a window gets, and how many are unclear.
fn reports(server: &Server, window: &str, process: &str) -> (String, usize) {
    let (status, answer) = post(server, "/reports", &json(&format!("{{'window':'{window}',{process}}}")));
    assert_eq!(status, 200);
    let events = answer.get("events").and_then(Json::list).expect("a list");
    let notes: Vec<_> = events.iter().map(|event| event.get("note").and_then(Json::text).expect("a note")).collect();
    (notes.join(" "), answer.get("unclear").and_then(Json::index).expect("a number"))
}

#[test]
fn news_of_a_playtest_goes_to_its_own_window() {
    let server = Server::default();
    // As measured in the real Studio: two windows that were opened together, and what their playtests saw.
    let start = 1_798_212_716_000.0;
    report(&server, &process(start + 20.0, -2837.0), &["B1"]);
    report(&server, &process(start + 2.0, -2104.0), &["A1"]);
    report(&server, &process(start, -2107.0), &["A2"]);
    let (a, b) = (process(start, -2106.0), process(start + 18.0, -2839.0));
    assert_eq!(reports(&server, "A", &a), ("A1 A2".into(), 0));
    assert_eq!(reports(&server, "A", &a), (String::new(), 0), "each one once");
    assert_eq!(reports(&server, "B", &b), ("B1".into(), 0));
    // A playtest with several players runs in processes of its own, and leads back to nobody.
    report(&server, &process(start + 60_000.0, -2100.0), &["other"]);
    assert_eq!(reports(&server, "A", &a), (String::new(), 0));
}

#[test]
fn news_that_could_be_from_two_windows_goes_to_nobody() {
    let server = Server::default();
    let (a, b) = (process(1e12, 100.0), process(1e12 + 100.0, 104.0));
    assert_eq!(reports(&server, "A", &a), (String::new(), 0));
    assert_eq!(reports(&server, "B", &b), (String::new(), 0));
    // Many others don't make the program forget the ones that it heard last, whatever they are called.
    for number in 0..100 {
        reports(&server, &format!("{number}"), &process(1e12, 5000.0 + 10.0 * f64::from(number)));
    }
    assert_eq!(reports(&server, "A", &a), (String::new(), 0));
    assert_eq!(reports(&server, "B", &b), (String::new(), 0));
    report(&server, &process(1e12, 102.0), &["one", "two"]);
    assert_eq!(reports(&server, "A", &a), (String::new(), 2));
    assert_eq!(reports(&server, "B", &b), (String::new(), 0));
}

#[test]
fn one_playtest_cannot_push_out_the_news_of_another() {
    let server = Server::default();
    let (a, b) = (process(1e12, 100.0), process(1e12, 900.0));
    report(&server, &a, &["quiet"]);
    report(&server, &b, &["loud"; 2000]);
    let (loud, _) = reports(&server, "B", &b);
    assert_eq!(loud.split(' ').count(), 500);
    assert_eq!(reports(&server, "A", &a).0, "quiet");
    for wrong in ["{}", "{'process':1}", "{'process':{'start':1}}", "{'process':{'start':'1','clock':1}}"] {
        assert_eq!(post(&server, "/reports", &json(wrong)).0, 400, "{wrong}");
    }
}

/// The example from the plan, step by step: a constant of a module, edits, and the switch.
#[test]
fn how_much_is_worked_out_can_be_chosen_and_follows_the_edits() {
    let server = Server::default();
    let window = Window::new(&server, "one");
    let module = |text: usize, source: &str| {
        script(20, "Config", text, source).replace("'class':'Script'", "'class':'ModuleScript'")
    };
    let main = script(21, "Main", 2, "local Config = require(script.Parent.Config) print(Config.Speed.X.Y)");
    let config = module(1, "return { Speed = 16 }");
    window.ask("/scripts", &format!("{{'revision':1,'objects':[{FOLDERS}],'scripts':[{config},{main}]}}"));
    let check = |revision: usize, more: &str| {
        let answer = window.ask("/check", &format!("{{'revision':{revision},'numbers':[],'items':[]{more}}}"));
        let list = answer.get("findings").and_then(Json::list).expect("a list");
        let notes: Vec<String> =
            list.iter().filter_map(|one| one.get("note").and_then(Json::text)).map(str::to_owned).collect();
        let work = answer.get("work").expect("it says what it did");
        (notes, work.get("interpreter").and_then(Json::text).expect("a name").to_owned())
    };
    let wrong = vec!["This is a number, so getting 'X' from it fails".to_owned()];
    assert_eq!(check(1, ""), (wrong.clone(), "balanced".into()));
    assert_eq!(check(1, ",'interpreter':'off'"), (vec![], "off".into()));
    assert_eq!(check(1, ",'interpreter':'fast'"), (vec![], "fast".into()));
    assert_eq!(check(1, ",'interpreter':'deep'"), (wrong.clone(), "deep".into()));
    // Corrected in the other script, and wrong again.
    window.ask(
        "/scripts",
        &format!("{{'revision':2,'scripts':[{}]}}", module(3, "return { Speed = { X = { Y = 1 } } }")),
    );
    assert_eq!(check(2, ",'interpreter':'balanced'").0, Vec::<String>::new());
    window.ask("/scripts", &format!("{{'revision':3,'scripts':[{}]}}", module(4, "return { Speed = 4 * 4 }")));
    assert_eq!(check(3, "").0, wrong);
    assert_eq!(window.post("/check", "{'revision':3,'numbers':[],'items':[],'interpreter':'all'}").0, 400);
}
