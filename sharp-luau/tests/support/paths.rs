//! Reads the paths through a script, and checks that they hold together: every path has an end.
#![allow(dead_code)]

use sharp_luau::paths::{Paths, ENDS, FAILS};

/// The names that are called in a piece of text, outside the functions in it.
fn calls(source: &str, paths: &Paths, function: u32, first: u32, last: u32) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut found = Vec::new();
    for at in first..last {
        let is_letter = |at: u32| bytes[at as usize].is_ascii_alphabetic();
        if !is_letter(at) || at > 0 && is_letter(at - 1) || paths.function_at(at) != function {
            continue;
        }
        let end = (at..source.len() as u32).find(|at| !is_letter(*at)).unwrap_or(source.len() as u32);
        let name = &source[at as usize..end as usize];
        let is_call = bytes.get(end as usize) == Some(&b'(');
        if is_call
            && !matches!(name, "assert" | "function" | "f")
            && (name != "error" || source.contains("local error"))
        {
            found.push(name.to_owned());
        }
    }
    found
}

/// Every way through one function. "~" is where it goes back to the beginning of a loop, which isn't shown again.
pub fn all_ways(source: &str, paths: &Paths, function: u32) -> Vec<String> {
    let route = &paths.functions[function as usize];
    let mut found = Vec::new();
    let mut open: Vec<(u32, Vec<String>)> = vec![(route.first, Vec::new())];
    while let Some((spot, mut told)) = open.pop() {
        told.extend(calls(source, paths, function, paths.spots[spot as usize].at, paths.end_of(spot, function)));
        for way in paths.ways_of(function).iter().filter(|way| way.from == spot && !way.is_past()) {
            let mut told = told.clone();
            if let Some((test, holds)) = way.when() {
                let test = &paths.tests[test];
                told.push(format!(
                    "{}{}",
                    &source[test.start as usize..test.end as usize],
                    if holds { "+" } else { "-" }
                ));
            }
            match way.to {
                ENDS => found.push(told.join(" ") + if told.is_empty() { "." } else { " ." }),
                FAILS => found.push(told.join(" ") + " !"),
                _ if way.is_back() => found.push(told.join(" ") + " ~"),
                to => open.push((to, told)),
            }
        }
    }
    found.sort();
    found
}

/// Every place has a function, every way leads somewhere, and from every place that is reached a way goes on.
pub fn paths_hold(size: usize, paths: &Paths) -> Result<(), String> {
    let ensure = |holds: bool, what: &dyn Fn() -> String| if holds { Ok(()) } else { Err(what()) };
    for (number, route) in paths.functions.iter().enumerate() {
        let function = number as u32;
        ensure(route.start <= route.end && route.end as usize <= size, &|| format!("function {number} is outside"))?;
        ensure(route.first < route.last, &|| format!("function {number} has no beginning"))?;
        let spots = &paths.spots[route.first as usize..route.last as usize];
        ensure(spots.windows(2).all(|pair| pair[0].at <= pair[1].at), &|| format!("function {number} jumps back"))?;
        let ways = paths.ways_of(function);
        for way in ways {
            ensure((route.first..route.last).contains(&way.from), &|| format!("{way:?} comes from elsewhere"))?;
            ensure(way.to >= FAILS || (route.first..route.last).contains(&way.to), &|| format!("{way:?} goes away"))?;
            ensure(way.when().is_none_or(|(test, _)| test < paths.tests.len()), &|| format!("{way:?} asks nothing"))?;
        }
        // For each spot: how many ways go on, and how many of them after a yes and after a no.
        let mut on = vec![[0; 3]; spots.len()];
        for way in ways.iter().filter(|way| !way.is_past()) {
            let count = &mut on[(way.from - route.first) as usize];
            count[0] += 1;
            if let Some((_, holds)) = way.when() {
                count[1 + usize::from(holds)] += 1;
            }
        }
        for (spot, [all, no, yes]) in on.into_iter().enumerate() {
            ensure(all > 0 || !paths.reached[route.first as usize + spot], &|| {
                format!("the path at {spot} of function {number} has no end")
            })?;
            ensure(yes == no, &|| format!("the question at {spot} of function {number} has only one answer"))?;
        }
    }
    Ok(())
}
