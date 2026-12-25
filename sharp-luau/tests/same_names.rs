//! Different variables with the same name. The checks used to go by the word alone; now each one knows which variable a
//! name stands for. Both ways run next to each other here, so that every difference between them is written down.

use sharp_luau::game::{check, check_by_words, Finding, Script};

/// Each case has a title, what the two ways find, and the scripts of the game.
const CASES: &str = include_str!("game/same_names.txt");

fn scripts<'a>(parts: &'a [(&'a str, &'a str)]) -> Vec<Script<'a>> {
    let script = |(path, source): &(&'a str, &'a str)| Script {
        name: path.rsplit('.').next(),
        path: Some(path),
        source,
        ..Script::default()
    };
    parts.iter().map(script).collect()
}

fn told(parts: &[(&str, &str)], found: &[Finding]) -> String {
    let show = |found: &Finding| format!("{} {}:{}", found.rule.name, parts[found.place.script].0, found.place.line);
    if found.is_empty() {
        "nothing".to_owned()
    } else {
        found.iter().map(show).collect::<Vec<_>>().join(", ")
    }
}

#[test]
fn each_name_stands_for_its_own_variable() {
    let mut wrong = String::new();
    let cases: Vec<&str> = CASES.split("=== ").skip(1).collect();
    assert_eq!(cases.len(), 19);
    for case in cases {
        let (head, body) = case.split_once("--- ").expect("a script");
        let lines: Vec<&str> = head.lines().collect();
        let [title, by_word, by_meaning] = lines[..] else { panic!("not a case: {head}") };
        let parts: Vec<(&str, &str)> = body.split("--- ").filter_map(|part| part.split_once('\n')).collect();
        let game = scripts(&parts);
        let found = format!(
            "by word: {}\nby meaning: {}",
            told(&parts, &check_by_words(&game, &[])),
            told(&parts, &check(&game, &[]))
        );
        let wanted = format!("{by_word}\n{by_meaning}");
        if found != wanted {
            wrong += &format!("\n{title}\nwanted\n{wanted}\nfound\n{found}\n");
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// Luau can't run a script with a mistake, so nothing says for sure which variable a name stands for. The rest of the
/// script is still checked, by word.
#[test]
fn a_script_with_a_mistake_is_checked_by_word() {
    let parts = [("Main", "script.Buy.OnServerEvent:Connect(function(player, amount)\n\tplayer.leaderstats.Coins.Value += amount\nend)\nlocal = 5")];
    let found = told(&parts, &check(&scripts(&parts), &[]));
    assert_eq!(found, "client-amount Main:2, broken-script Main:4");
}
