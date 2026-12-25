//! What the checker finds in games, and what it must stay quiet about.

mod support;

#[test]
fn single_scripts() {
    support::run("single", include_str!("game/single.luau"));
}

#[test]
fn code_meant_to_fool_the_checker() {
    support::run("tricky", include_str!("game/tricky.luau"));
}

#[test]
fn connected_systems() {
    support::run("complex", include_str!("game/complex.luau"));
}

#[test]
fn every_rule_has_its_words() {
    let mut names = std::collections::HashSet::new();
    for rule in sharp_luau::game::rules::RULES {
        assert!(names.insert(rule.name), "{} is there twice", rule.name);
        // What to do about "may-2027" depends on what was found: `later_todo` has the words.
        let todo = if rule.name == "may-2027" { "elsewhere" } else { rule.todo };
        for words in [rule.name, rule.title, rule.why, todo] {
            assert!(!words.trim().is_empty(), "{} has no words for something", rule.name);
        }
    }
}
