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
