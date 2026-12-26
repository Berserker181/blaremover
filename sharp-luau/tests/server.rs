//! The program as the Studio plugin meets it: over a real connection.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};

use sharp_luau::game::{self, Script};
use sharp_luau::json::{map, Json};
use sharp_luau::server::{listen, take_over, Server};

/// Starts a server on any free port, for as long as the tests run.
fn start() -> SocketAddr {
    let listeners = listen(0).expect("a free port");
    assert!(listeners.iter().all(|listener| listener.local_addr().expect("an address").ip().is_loopback()));
    let address = listeners[0].local_addr().expect("an address");
    std::thread::spawn(move || Server::default().run(&listeners, |_| ()));
    address
}

/// Sends exactly this, and gives back the status and the body.
fn send(address: SocketAddr, request: &[u8]) -> (u16, String) {
    let mut stream = TcpStream::connect(address).expect("it listens");
    stream.write_all(request).expect("it reads");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("it answers");
    let answer = answer.strip_prefix("HTTP/1.1 100 Continue\r\n\r\n").unwrap_or(&answer);
    let (head, body) = answer.split_once("\r\n\r\n").expect("a head and a body");
    let status = head.split(' ').nth(1).and_then(|status| status.parse().ok()).expect("a status");
    assert!(head.contains(&format!("Content-Length: {}", body.len())), "{head}");
    (status, body.into())
}

fn post(address: SocketAddr, path: &str, body: &Json) -> (u16, Json) {
    let body = body.to_string();
    let head = format!("POST {path} HTTP/1.1\r\nHost: {address}\r\nX-Sharp-Luau: 1\r\nContent-Length: {}", body.len());
    let (status, answer) = send(address, format!("{head}\r\n\r\n{body}").as_bytes());
    (status, Json::parse(&answer).expect("JSON"))
}

fn ask(address: SocketAddr, path: &str, body: &Json) -> Json {
    let (status, answer) = post(address, path, body);
    assert_eq!(status, 200, "{path}: {answer}");
    answer
}

fn script(id: usize, name: &str, source: &str) -> Json {
    let path = format!("ServerScriptService.{name}");
    map([("id", id.into()), ("name", name.into()), ("path", path.as_str().into()), ("source", source.into())])
}

fn begin(address: SocketAddr) -> Json {
    ask(address, "/start", &map([("protocol", 3.into())])).get("check").expect("a name").clone()
}

fn add(address: SocketAddr, check: &Json, scripts: Vec<Json>) {
    ask(address, "/scripts", &map([("check", check.clone()), ("scripts", Json::List(scripts))]));
}

fn check(address: SocketAddr, check: &Json, items: Vec<Json>) -> Vec<Json> {
    let body = map([("check", check.clone()), ("numbers", Json::List(Vec::new())), ("items", Json::List(items))]);
    ask(address, "/check", &body).get("findings").and_then(Json::list).expect("a list").to_vec()
}

fn text<'a>(value: &'a Json, name: &str) -> &'a str {
    value.get(name).and_then(Json::text).unwrap_or_else(|| panic!("no {name} in {value}"))
}

/// Checks one script and shows each finding as its rule and line.
fn rules(source: &str) -> String {
    let address = start();
    let name = begin(address);
    add(address, &name, vec![script(1, "Main", source)]);
    let found = check(address, &name, Vec::new());
    let show = |finding: &Json| format!("{}@{}", text(finding, "rule"), finding.get("line").expect("a line"));
    found.iter().map(show).collect::<Vec<_>>().join(" ")
}

#[test]
fn checks_a_game_and_fixes_it() {
    let address = start();
    let name = begin(address);
    let shop = "local Bank = require(script.Parent.Bank)\nscript.Buy.OnServerEvent:Connect(function(player, amount)\n\tBank.give(player, amount)\nend)";
    let bank = "local Bank = {}\nfunction Bank.give(player, n)\n\tplayer.leaderstats.Cash.Value += n\nend\nreturn Bank";
    // In two requests, with gaps in the numbers.
    add(address, &name, vec![script(7, "Shop", shop)]);
    add(address, &name, vec![script(3, "Bank", bank), script(9, "Spinner", "while true do\n\tprint('é')\nend")]);
    let item = map([("rule", "text-box".into()), ("where", "StarterGui.Name".into())]);
    let found = check(address, &name, vec![item]);
    let shown: Vec<_> =
        found.iter().map(|finding| format!("{} {}", text(finding, "rule"), text(finding, "where"))).collect();
    let wanted = [
        "client-amount ServerScriptService.Shop",
        "freezing-loop ServerScriptService.Spinner",
        "text-box StarterGui.Name",
    ];
    assert_eq!(shown, wanted);
    let path = found[0].get("path").and_then(Json::list).expect("a path");
    assert_eq!(path[1].get("script").and_then(Json::index), Some(3));
    assert_eq!(text(&path[1], "code"), "player.leaderstats.Cash.Value += n");
    assert!(found[0].get("edits").is_none());
    let edits = found[1].get("edits").and_then(Json::list).expect("a fix");
    let number = |name| edits[0].get(name).and_then(Json::index).expect("a number");
    assert_eq!((edits.len(), number("start"), number("end"), number("line")), (1, 13, 13, 1), "{edits:?}");
    assert_eq!((text(&edits[0], "old"), text(&edits[0], "text")), ("", " task.wait()"));

    let fix = |finding: &Json| {
        let ids = vec![finding.get("id").expect("an id").clone()];
        map([("check", name.clone()), ("findings", Json::List(ids))])
    };
    let answer = |good: bool| map([("good", Json::List(vec![Json::Bool(good)]))]);
    assert_eq!(ask(address, "/fix", &fix(&found[1])), answer(true));
    assert_eq!(ask(address, "/fix", &fix(&found[0])), answer(false), "nothing to fix it with");
    let fixed = "while true do task.wait()\n\tprint('é')\nend";
    // The new text replaces the old one, and the old problem can't be fixed again.
    add(address, &name, vec![script(9, "Spinner", fixed)]);
    assert_eq!(post(address, "/fix", &fix(&found[1])).0, 400);
    assert_eq!(check(address, &name, Vec::new()).len(), 1);
}

#[test]
fn refuses_a_fix_that_breaks_the_script() {
    let source = "while true do\n\tspin()\nend";
    let scripts = [Script { name: Some("Main"), path: Some("Main"), source, ..Script::default() }];
    let good = game::check(&scripts, &[]).remove(0);
    let mut unfinished = good.clone();
    unfinished.edits[0].text = " task.wait(".into();
    let mut older = good.clone();
    older.edits[0].old = "x".into();
    assert_eq!(game::check_fixes(&scripts, &[], &[&good, &unfinished, &older]), [true, false, false]);
}

/// The new line goes behind the type of what the function gives back.
#[test]
fn fixes_a_function_with_types() {
    for returns in ["", ": ()", ": (boolean, { [string]: number }?)"] {
        for (start, end) in [("\n\t", "\nend"), (" ", " end")] {
            let source = format!(
                "script.Say.OnServerEvent:Connect(function(player: Player, words: string){returns}{start}\
                 workspace.Sign.Label.Text = words{end})"
            );
            let scripts = [Script { name: Some("Main"), path: Some("Main"), source: &source, ..Script::default() }];
            let found = game::check(&scripts, &[]);
            assert_eq!(found.len(), 1, "{source}");
            assert_eq!(found[0].rule.name, "unfiltered-text", "{source}");
            assert!(!found[0].edits.is_empty(), "{source}");
            assert_eq!(game::check_fixes(&scripts, &[], &[&found[0]]), [true], "{source}\n{:?}", found[0].edits);
        }
    }
}

#[test]
fn finds_scripts_that_are_broken() {
    assert_eq!(rules("if ready then\n\tprint('hi')"), "broken-script@2");
    // Only the first mistake, because the others often come from it.
    assert_eq!(rules("local = 5\nlocal = 6"), "broken-script@1");
    assert_eq!(rules("print('hi')\nworkspce.Door:Destroy()"), "failing-line@2");
    // What the checks for bugs already explain is not said twice.
    assert_eq!(rules("while true do\n\tlocal x = 1\nend"), "freezing-loop@1");
    // Neither style nor doubts are mistakes.
    assert_eq!(rules("local unused = 1\nif script then print(maybe) end"), "");
}

#[test]
fn keeps_two_games_apart() {
    let address = start();
    let (first, second) = (begin(address), begin(address));
    add(address, &first, vec![script(1, "Loop", "while true do end")]);
    add(address, &second, vec![script(1, "Fine", "print('hi')")]);
    assert_eq!(check(address, &first, Vec::new()).len(), 1);
    assert_eq!(check(address, &second, Vec::new()).len(), 0);
    // The one that was used longest ago makes room.
    for _ in 0..3 {
        begin(address);
    }
    assert_eq!(post(address, "/scripts", &map([("check", first)])).0, 410);
    assert_eq!(post(address, "/scripts", &map([("check", second), ("scripts", Json::List(Vec::new()))])).0, 200);
}

#[test]
fn answers_only_the_plugin() {
    let address = start();
    let port = address.port();
    let body = "{\"protocol\":3}";
    let request = |first: &str, headers: &str| {
        send(
            address,
            format!("{first} HTTP/1.1\r\n{headers}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes(),
        )
        .0
    };
    let good = format!("Host: localhost:{port}\r\nx-sharp-luau: 1");
    assert_eq!(request("POST /start", &good), 200);
    assert_eq!(request("POST /start", &format!("{good}\r\nExpect: 100-continue")), 200);
    // A web page, a page whose address was pointed at this computer, and one without the header.
    assert_eq!(request("POST /start", &format!("{good}\r\nOrigin: https://example.com")), 403);
    assert_eq!(request("POST /start", &format!("Host: example.com:{port}\r\nX-Sharp-Luau: 1")), 403);
    assert_eq!(request("POST /start", &format!("Host: 127.0.0.1:{port}")), 403);
    assert_eq!(request("OPTIONS /start", &good), 405);
    assert_eq!(request("GET /start", &good), 405);
    assert_eq!(request("POST /secrets", &good), 404);
    assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
}

#[test]
fn refuses_requests_it_cannot_read() {
    let address = start();
    let name = begin(address);
    let with = |entry: (&str, Json)| map([("check", name.clone()), entry]);
    assert_eq!(post(address, "/start", &map([("protocol", 99.into())])).0, 400);
    assert_eq!(post(address, "/scripts", &map([])).0, 410);
    assert_eq!(post(address, "/scripts", &with(("scripts", Json::List(vec![Json::Null])))).0, 400);
    assert_eq!(post(address, "/check", &with(("numbers", Json::Null))).0, 400);
    for finding in [Json::Null, 0.into(), 1.into(), Json::Number(-1.0)] {
        assert_eq!(post(address, "/fix", &with(("findings", Json::List(vec![finding])))).0, 400);
    }
    let head = format!("POST /start HTTP/1.1\r\nHost: {address}\r\nX-Sharp-Luau: 1\r\n");
    assert_eq!(send(address, format!("{head}\r\n").as_bytes()).0, 411);
    assert_eq!(send(address, format!("{head}Content-Length: 99999999999\r\n\r\n").as_bytes()).0, 413);
    assert_eq!(send(address, format!("{head}Content-Length: 3\r\n\r\n{{x}}").as_bytes()).0, 400);
    assert_eq!(send(address, &[format!("{head}Content-Length: 2\r\n\r\n").as_bytes(), &[0xff, 0xfe]].concat()).0, 400);
    // After all that it still works.
    begin(address);
}

#[test]
fn survives_code_that_nests_deeply() {
    // It would take for ever to follow, so it is pointed out instead.
    for piece in ["(", "{", "do ", "f(function() "] {
        assert!(rules(&piece.repeat(50_000)).starts_with("unread-script@1"), "{piece}");
    }
    assert_eq!(rules(&("x = 1 ".to_owned() + &"do ".repeat(90) + &"end ".repeat(90))), "");
}

#[test]
fn shows_an_unfinished_script_where_its_code_ends() {
    let unfinished = "if x then\n\tprint(1)";
    for rest in ["", "\n", "\n\n\n", " -- a note", "\n-- a note\n\n", "\n--[[ a longer\nnote ]]"] {
        assert_eq!(rules(&format!("{unfinished}{rest}")), "broken-script@2", "{rest:?}");
    }
}

#[test]
fn makes_room_for_a_newer_version() {
    let listeners = listen(0).expect("a free port");
    let port = listeners[0].local_addr().expect("an address").port();
    let old = std::thread::spawn(move || Server::default().run(&listeners, |_| ()));
    let new = take_over(port).expect("the old one stops");
    old.join().expect("it ended");
    assert_eq!(new[0].local_addr().expect("an address").port(), port);
}

#[test]
fn starts_when_nothing_else_runs() {
    let port = listen(0).expect("a free port")[0].local_addr().expect("an address").port();
    assert!(take_over(port).is_ok());
}

#[test]
fn forgets_scripts_and_checks() {
    let address = start();
    let name = begin(address);
    add(address, &name, vec![script(1, "Loop", "while true do end"), script(2, "Fine", "print('hi')")]);
    assert_eq!(check(address, &name, Vec::new()).len(), 1);
    let remove = |ids: Vec<Json>| {
        map([("check", name.clone()), ("scripts", Json::List(Vec::new())), ("remove", Json::List(ids))])
    };
    // An unknown number is fine: the script may never have been sent.
    let left = ask(address, "/scripts", &remove(vec![1.into(), 77.into()]));
    assert_eq!(left.get("scripts").and_then(Json::index), Some(1));
    assert_eq!(check(address, &name, Vec::new()).len(), 0);
    assert_eq!(post(address, "/scripts", &remove(vec!["one".into()])).0, 400);
    ask(address, "/finish", &map([("check", name.clone())]));
    assert_eq!(post(address, "/finish", &map([("check", name)])).0, 410);
}

#[test]
fn keeps_what_the_plugin_knows_about_an_item() {
    let address = start();
    let name = begin(address);
    let item = map([
        ("rule", "test-error".into()),
        ("where", "ServerScriptService.Shop".into()),
        ("object", 4.into()),
        ("line", 12.into()),
        ("note", "attempt to index nil".into()),
        ("secret", "not passed on".into()),
    ]);
    let found = check(address, &name, vec![item]);
    assert_eq!(found[0].get("line").and_then(Json::index), Some(12));
    assert_eq!(found[0].get("object").and_then(Json::index), Some(4));
    assert_eq!(text(&found[0], "note"), "attempt to index nil");
    assert_eq!(text(&found[0], "label"), "Bug");
    assert!(found[0].get("secret").is_none());
}

#[test]
fn hands_over_what_happened_in_a_playtest() {
    let address = start();
    let events = |game: &str| {
        let answer = ask(address, "/reports", &map([("game", game.into())]));
        answer.get("events").and_then(Json::list).expect("events").len()
    };
    let report = |game: &str, count: usize| {
        let events = vec![map([("kind", "error".into())]); count];
        ask(address, "/report", &map([("game", game.into()), ("events", Json::List(events))]))
    };
    assert_eq!(events("a"), 0);
    report("a", 2);
    report("b", 1);
    report("a", 1);
    assert_eq!((events("a"), events("a"), events("b")), (3, 0, 1), "each event once, and only for its own game");
    report("a", 2000);
    assert_eq!(events("a"), 500, "a flood is cut off");
    assert_eq!(post(address, "/report", &map([("game", "a".into())])).0, 400);
}
