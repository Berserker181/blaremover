//! Files that hold what the checks say now. A change fails until somebody looked at it and saved it on purpose:
//!
//!     CRC_SAVE=1 cargo test --release --test accuracy

use std::collections::BTreeMap;

/// Compares text with the saved file, line by line. With CRC_SAVE it saves the text instead.
pub fn compare(name: &str, head: &str, lines: &[String]) {
    let path = super::lab::folder().join(name);
    let text: String =
        head.lines().map(|line| format!("# {line}\n")).chain(lines.iter().map(|l| format!("{l}\n"))).collect();
    if std::env::var_os("CRC_SAVE").is_some() {
        std::fs::write(&path, text).expect("the file can be written");
        return;
    }
    let old = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    let changes = changes(old.lines().filter(|line| !line.starts_with('#')), lines.iter().map(String::as_str));
    assert!(
        changes.is_empty(),
        "tests/accuracy/{name} is different now. Look at each line. If all of this is right, save it with CRC_SAVE=1:\n{}",
        changes.join("\n")
    );
}

/// Lines that are gone (-) or new (+). The same line twice counts as two.
fn changes<'a>(old: impl Iterator<Item = &'a str>, new: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut count: BTreeMap<&str, i32> = BTreeMap::new();
    old.for_each(|line| *count.entry(line).or_default() -= 1);
    new.for_each(|line| *count.entry(line).or_default() += 1);
    let mark = |(line, count): (&str, i32)| {
        let text = format!("{} {line}", if count < 0 { '-' } else { '+' });
        std::iter::repeat_n(text, count.unsigned_abs() as usize)
    };
    count.into_iter().flat_map(mark).collect()
}

#[test]
fn a_change_is_shown_line_by_line() {
    assert_eq!(changes(["a", "b", "b"].into_iter(), ["b", "c"].into_iter()), ["- a", "- b", "+ c"]);
    assert!(changes(["a", "b"].into_iter(), ["b", "a"].into_iter()).is_empty());
}
