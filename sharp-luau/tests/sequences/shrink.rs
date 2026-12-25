//! Makes a sequence that goes wrong as short as possible, and keeps it in a file that can be played again.

use std::time::{Duration, Instant};

use sharp_luau::json::{map, Json};

use super::play::{play, Sequence};
use super::world::{Op, Start};

/// Leaves out parts of a list for as long as `is_bad` still holds: first large ones, then smaller ones.
fn shorten<T: Clone>(all: &mut Vec<T>, least: usize, until: Instant, mut is_bad: impl FnMut(&[T]) -> bool) -> bool {
    let before = all.len();
    let mut size = all.len();
    while size > 0 {
        let mut at = 0;
        while at < all.len() && Instant::now() < until {
            let end = (at + size).min(all.len());
            let rest: Vec<T> = [&all[..at], &all[end..]].concat();
            if rest.len() >= least && is_bad(&rest) {
                *all = rest;
            } else {
                at = end;
            }
        }
        size /= 2;
    }
    all.len() < before
}

/// The shortest sequence that could be found in this time and still goes wrong, and what it says then.
pub fn shrink(sequence: &Sequence, time: Duration) -> (Sequence, String) {
    let until = Instant::now() + time;
    let mut best = sequence.clone();
    let mut is_better = true;
    while is_better && Instant::now() < until {
        let mut ops = best.ops.clone();
        is_better = shorten(&mut ops, 0, until, |ops| play(&Sequence { ops: ops.to_vec(), ..best.clone() }).is_err());
        best.ops = ops;
        for window in 0..best.windows.len() {
            let with = |best: &Sequence, scripts: &[Start]| {
                let mut other = best.clone();
                other.windows[window] = scripts.to_vec();
                other
            };
            let mut scripts = best.windows[window].clone();
            is_better |= shorten(&mut scripts, 1, until, |scripts| play(&with(&best, scripts)).is_err());
            best.windows[window].clone_from(&scripts);
            for at in 0..scripts.len() {
                let mut lines: Vec<String> = scripts[at].2.lines().map(str::to_owned).collect();
                is_better |= shorten(&mut lines, 0, until, |lines| {
                    let mut scripts = scripts.clone();
                    scripts[at].2 = lines.join("\n");
                    play(&with(&best, &scripts)).is_err()
                });
                scripts[at].2 = lines.join("\n");
                best.windows[window].clone_from(&scripts);
            }
        }
    }
    // Something that depends on the moment doesn't go wrong every time.
    let why = (0..5).find_map(|_| play(&best).err()).unwrap_or_else(|| "it doesn't go wrong every time".into());
    (best, why)
}

pub fn write(sequence: &Sequence, about: &str) -> String {
    let script = |(path, class, source): &Start| {
        map([("path", (&**path).into()), ("class", (&**class).into()), ("source", (&**source).into())])
    };
    let windows = sequence.windows.iter().map(|scripts| Json::List(scripts.iter().map(script).collect()));
    let ops = sequence.ops.iter().map(|op| Json::from(&*op.to_string()));
    let entries =
        [("about", about.into()), ("windows", Json::List(windows.collect())), ("steps", Json::List(ops.collect()))];
    // One line for each, so that changes are easy to read in Git.
    let lines = entries.map(|(name, value): (&str, Json)| format!("\"{name}\": {value}"));
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

/// The words about it, and the sequence.
pub fn read(text: &str) -> Option<(String, Sequence)> {
    let file = Json::parse(text).ok()?;
    let text = |value: &Json, name: &str| Some(value.get(name)?.text()?.to_owned());
    let script = |it: &Json| Some((text(it, "path")?, text(it, "class")?, text(it, "source")?));
    let window = |scripts: &Json| scripts.list()?.iter().map(script).collect::<Option<Vec<_>>>();
    let windows = file.get("windows")?.list()?.iter().map(window).collect::<Option<Vec<_>>>()?;
    let ops = file.get("steps")?.list()?.iter().map(|op| Op::parse(op.text()?)).collect::<Option<Vec<_>>>()?;
    Some((text(&file, "about")?, Sequence { windows, ops }))
}
