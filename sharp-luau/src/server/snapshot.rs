//! One game as it was when the plugin last looked: its scripts, and the things around them that matter for a check.
//!
//! The plugin gives every thing a number that stays the same for as long as Studio is open, whatever happens to its
//! name or place. So two things with the same name in the same folder stay two things. The full name of a script is
//! worked out here: a folder with a new name is one small message, and not every script in it once more.

use std::collections::BTreeMap;

use super::{refuse, Refusal, MISSING};
use crate::game::side::Runs;
use crate::game::Script;
use crate::json::{map, Json};

/// What Studio says about a thing, apart from what only scripts have.
#[derive(Default)]
struct Thing {
    name: String,
    class: String,
    /// The thing it is in. Nothing for the outermost ones, such as Workspace.
    parent: Option<usize>,
    /// What an ObjectValue points to.
    value: Option<usize>,
    tags: Vec<String>,
    /// Names and values. Only plain values: texts, numbers, and yes or no.
    attributes: Vec<(String, Json)>,
    script: Option<Text>,
}

/// What only a script has.
#[derive(Default)]
struct Text {
    source: String,
    /// Goes up with each change of the text. A finding names it, so that nobody shows it for a newer text.
    version: usize,
    context: Option<String>,
    enabled: Option<bool>,
    /// From plugins that work out the full name themselves (protocol 3).
    path: Option<String>,
}

/// What a check needs to know about each script, in the order of their numbers.
pub struct Scripts<'a> {
    pub ids: Vec<usize>,
    pub versions: Vec<usize>,
    pub paths: Vec<String>,
    names: Vec<&'a str>,
    sources: Vec<&'a str>,
    runs: Vec<Runs>,
}

impl Scripts<'_> {
    pub fn list(&self) -> Vec<Script<'_>> {
        let script = |index: usize| Script {
            name: Some(self.names[index]),
            path: Some(&self.paths[index]),
            source: self.sources[index],
            runs: self.runs[index],
        };
        (0..self.ids.len()).map(script).collect()
    }
}

/// A change that the program and the plugin would understand differently. The plugin then sends everything again.
fn out_of_step<T>() -> Result<T, Refusal> {
    refuse(409, "The plugin and the checker program lost track of each other. Check your game again.")
}

#[derive(Default)]
pub struct Snapshot {
    things: BTreeMap<usize, Thing>,
    /// Goes up each time the plugin sends what changed.
    revision: usize,
    scripts: usize,
    /// How many bytes all of it takes, roughly.
    size: usize,
}

impl Snapshot {
    pub fn revision(&self) -> usize {
        self.revision
    }

    pub fn scripts(&self) -> usize {
        self.scripts
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// Changes what is known. Either everything in the message counts, or nothing.
    pub fn change(&mut self, body: &Json) -> Result<(), Refusal> {
        // Nobody sends one twice at the same time, but a request can be late.
        let revision = number_or(body, "revision", self.revision)?;
        if revision < self.revision {
            return out_of_step();
        }
        let list = |name| match body.get(name) {
            Some(value) => value.list().ok_or(()),
            None => Ok(&[][..]),
        };
        let (Some(scripts), Ok(objects), Ok(gone)) =
            (body.get("scripts").and_then(Json::list), list("objects"), list("remove"))
        else {
            return refuse(400, MISSING);
        };
        let Some(gone) = gone.iter().map(Json::index).collect::<Option<Vec<_>>>() else { return refuse(400, MISSING) };
        let mut new = Vec::with_capacity(scripts.len() + objects.len());
        for (entry, is_script) in scripts.iter().map(|entry| (entry, true)).chain(objects.iter().map(|e| (e, false))) {
            let Some((id, thing)) = read(entry, is_script) else { return refuse(400, MISSING) };
            let has_source = entry.get("source").is_some();
            if is_script && !has_source {
                // The text is the same as before, if this is about the same text.
                let known = self.things.get(&id).and_then(|old| old.script.as_ref());
                let version = thing.script.as_ref().map(|text| text.version);
                if known.map(|text| text.version) != version || gone.contains(&id) {
                    return out_of_step();
                }
            }
            new.push((id, thing, has_source));
        }
        let mut ids: Vec<_> = new.iter().map(|(id, ..)| *id).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|two| two[0] == two[1]) {
            return refuse(400, MISSING);
        }
        self.revision = revision;
        for id in gone {
            self.take(id);
        }
        for (id, mut thing, has_source) in new {
            let old = self.take(id);
            if let (false, Some(text), Some(old)) = (has_source, &mut thing.script, old.and_then(|old| old.script)) {
                text.source = old.source;
            }
            self.size += size(&thing);
            self.scripts += usize::from(thing.script.is_some());
            self.things.insert(id, thing);
        }
        Ok(())
    }

    fn take(&mut self, id: usize) -> Option<Thing> {
        let old = self.things.remove(&id)?;
        self.size -= size(&old);
        self.scripts -= usize::from(old.script.is_some());
        Some(old)
    }

    /// The scripts, ready for a check. `body` says which state of the game it is about.
    pub fn read(&self, body: &Json) -> Result<Scripts<'_>, Refusal> {
        let is_same = number_or(body, "revision", self.revision)? == self.revision
            && number_or(body, "count", self.scripts)? == self.scripts;
        if !is_same {
            return out_of_step();
        }
        let mut all = Scripts {
            ids: Vec::with_capacity(self.scripts),
            versions: Vec::with_capacity(self.scripts),
            paths: Vec::with_capacity(self.scripts),
            names: Vec::with_capacity(self.scripts),
            sources: Vec::with_capacity(self.scripts),
            runs: Vec::with_capacity(self.scripts),
        };
        for (id, thing) in &self.things {
            let Some(text) = &thing.script else { continue };
            let Some((path, service)) = self.place(thing, text) else { return out_of_step() };
            all.runs.push(Runs::new(&thing.class, text.context.as_deref(), text.enabled, Some(service)));
            all.ids.push(*id);
            all.versions.push(text.version);
            all.paths.push(path);
            all.names.push(&thing.name);
            all.sources.push(&text.source);
        }
        Ok(all)
    }

    /// The full name of a script, and what the outermost thing around it is. Nothing if a part of the way is missing.
    fn place<'a>(&'a self, thing: &'a Thing, text: &'a Text) -> Option<(String, &'a str)> {
        if let Some(path) = &text.path {
            return Some((path.clone(), path.split('.').next().unwrap_or_default()));
        }
        let mut names = vec![shown(&thing.name)];
        let mut at = thing;
        while let Some(parent) = at.parent {
            at = self.things.get(&parent)?;
            names.push(shown(&at.name));
            if names.len() > self.things.len() {
                return None; // It goes round in a circle.
            }
        }
        names.reverse();
        // The class, because a service can have another name.
        Some((names.join("."), &at.class))
    }

    /// Everything that is known, apart from the texts. For tests, and for looking what went wrong.
    pub fn show(&self) -> Json {
        let (mut scripts, mut objects) = (Vec::new(), Vec::new());
        for (id, thing) in &self.things {
            let mut entry: Vec<(String, Json)> = Vec::new();
            let mut add = |name: &str, value: Option<Json>| entry.extend(value.map(|value| (name.to_owned(), value)));
            let tags: Vec<_> = thing.tags.iter().map(|tag| tag.as_str().into()).collect();
            add("id", Some((*id).into()));
            add("name", Some(thing.name.as_str().into()));
            add("class", Some(thing.class.as_str().into()));
            add("parent", thing.parent.map(Json::from));
            add("value", thing.value.map(Json::from));
            add("tags", (!tags.is_empty()).then_some(Json::List(tags)));
            add("attributes", (!thing.attributes.is_empty()).then(|| Json::Map(thing.attributes.clone())));
            if let Some(text) = &thing.script {
                add("text", Some(text.version.into()));
                add("run", text.context.as_deref().map(Json::from));
                add("enabled", text.enabled.map(Json::Bool));
                add("path", self.place(thing, text).map(|(path, _)| path.as_str().into()));
            }
            if thing.script.is_some() { &mut scripts } else { &mut objects }.push(Json::Map(entry));
        }
        let lists = [("scripts", Json::List(scripts)), ("objects", Json::List(objects))];
        let [scripts, objects] = lists;
        map([("revision", self.revision.into()), scripts, objects])
    }
}

/// The same words as in src/Paths.luau, because an ignored problem is kept by its place.
fn shown(name: &str) -> &str {
    let is_blank = name.bytes().all(|byte| byte == b' ' || (b'\t'..=b'\r').contains(&byte));
    if is_blank {
        "(blank name)"
    } else {
        name
    }
}

fn size(thing: &Thing) -> usize {
    let value = |value: &Json| value.text().map_or(8, str::len);
    let texts = thing.script.as_ref().map_or(0, |text| text.source.len() + text.path.as_ref().map_or(0, String::len));
    let attributes = thing.attributes.iter().map(|(name, it)| name.len() + value(it)).sum::<usize>();
    let tags = thing.tags.iter().map(String::len).sum::<usize>();
    size_of::<Thing>() + thing.name.len() + thing.class.len() + texts + attributes + tags
}

/// A number that can be left out.
fn number_or(body: &Json, name: &str, usual: usize) -> Result<usize, Refusal> {
    match body.get(name) {
        Some(value) => value.index().map_or_else(|| refuse(400, MISSING), Ok),
        None => Ok(usual),
    }
}

/// A value that can be left out, but must not be something else. The outer `None` is for a wrong one.
fn maybe<'a, T>(entry: &'a Json, name: &str, read: impl Fn(&'a Json) -> Option<T>) -> Option<Option<T>> {
    match entry.get(name) {
        Some(value) => read(value).map(Some),
        None => Some(None),
    }
}

fn read(entry: &Json, is_script: bool) -> Option<(usize, Thing)> {
    let text = |value: &Json| value.text().map(str::to_owned);
    let plain = |(name, value): &(String, Json)| match value {
        Json::Text(_) | Json::Number(_) | Json::Bool(_) => Some((name.clone(), value.clone())),
        _ => None,
    };
    let path = maybe(entry, "path", text)?;
    let script = if is_script {
        let source = maybe(entry, "source", text)?;
        if source.is_none() && path.is_some() {
            return None; // Protocol 3 always has both.
        }
        Some(Text {
            source: source.unwrap_or_default(),
            version: maybe(entry, "text", Json::index)?.unwrap_or(0),
            context: maybe(entry, "run", text)?,
            enabled: maybe(entry, "enabled", |value| match value {
                Json::Bool(is_on) => Some(*is_on),
                _ => None,
            })?,
            path,
        })
    } else {
        None
    };
    let is_old = script.as_ref().is_some_and(|text| text.path.is_some());
    let class = maybe(entry, "class", text)?;
    if class.is_none() && !is_old {
        return None;
    }
    let tags = maybe(entry, "tags", |tags| tags.list()?.iter().map(text).collect::<Option<Vec<_>>>())?;
    let attributes = maybe(entry, "attributes", |all| match all {
        Json::Map(all) => all.iter().map(plain).collect::<Option<Vec<_>>>(),
        // An empty table in Luau can be either.
        Json::List(all) if all.is_empty() => Some(Vec::new()),
        _ => None,
    })?;
    let thing = Thing {
        name: text(entry.get("name")?)?,
        class: class.unwrap_or_default(),
        parent: maybe(entry, "parent", Json::index)?,
        value: maybe(entry, "value", Json::index)?,
        tags: tags.unwrap_or_default(),
        attributes: attributes.unwrap_or_default(),
        script,
    };
    Some((entry.get("id")?.index()?, thing))
}
