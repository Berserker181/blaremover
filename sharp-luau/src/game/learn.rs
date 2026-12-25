//! Learns what every script does before any of them is checked, because a check in one script may depend on
//! all the others.

use std::sync::Arc;

use super::facts::{
    self, At, Bits, Checks, Dispatch, Does, End, File, FileId, Game, Given, Harm, Id, Key, Listener, Need, Pass,
    Reader, Store, Text, HAS_OWNER, OWN,
};
use super::follow::World;
use super::parse::{is_store_call, Parsed};
use super::trace::{each_param, trace, Harmed};
use super::util::{self, is_player_name, Set};
use super::work;

/// Fills in what each function does with its parameters, so other functions can ask.
pub fn record_flows<'a>(p: &Parsed<'a>, file: &mut File<'a>, game: Option<&Game<'a>>, is_early: bool) {
    // Middleware of a store: function(nextDispatch) return function(action) ... end end
    let is_middleware = p.functions.iter().any(|func| {
        let first = func.param(1).to_ascii_lowercase();
        first.starts_with("next") || first.starts_with("_next") || first == "dispatch"
    });
    for number in 0..p.functions.len() {
        record_flow(p, file, number, game, is_early, is_middleware);
        // A filter that can hand back the raw text can't be trusted.
        let record = &mut file.records[number];
        if record.leak_line.is_some() && number != p.main() {
            record.own &= !facts::FILTERS;
        }
    }
}

fn record_flow<'a>(
    p: &Parsed<'a>,
    file: &mut File<'a>,
    number: usize,
    game: Option<&Game<'a>>,
    is_early: bool,
    is_middleware: bool,
) {
    work::count(|work| work.functions += 1);
    let found = trace(p, file, number, 0, game, is_early);
    if let (true, Some(cleaned)) = (is_middleware, &found.cleaned) {
        for (part, how) in cleaned.iter() {
            file.cleans.retain(|(other, _)| other != part);
            file.cleans.push((part, how.clone()));
        }
    }
    let (record, readers) = (&mut file.records[number], &mut file.readers);
    for sink in &found.shows {
        let (known, line) = (&sink.known, p.line(sink.index));
        for param in each_param(known.params) {
            record.ends.push(End {
                harm: Harm::Text,
                param,
                need: Need::Text,
                line,
                keyed: false,
                through: known.through.clone(),
                maybe: sink.maybe,
                fields: known.fields.clone(),
            });
        }
        for key in &known.stored {
            let does = Does::Harm { harm: Harm::Text, need: Need::Text, record: None };
            readers.entry(key).push(Arc::new(Reader { line, through: known.after.clone(), does }));
        }
    }
    for sink in &found.amounts {
        let (known, line, need) = (&sink.known, p.line(sink.index), sink.need);
        for param in each_param(if known.counts { known.params } else { 0 }) {
            record.ends.push(End {
                harm: Harm::Amount,
                param,
                need,
                line,
                keyed: sink.keyed,
                through: known.through.clone(),
                maybe: false,
                fields: known.fields.clone(),
            });
        }
        for key in known.stored.iter().filter(|_| !sink.keyed) {
            let does = Does::Harm { harm: Harm::Amount, need, record: None };
            readers.entry(key).push(Arc::new(Reader { line, through: known.after.clone(), does }));
        }
    }
    for (harm, list) in [
        (Harm::Hit, &found.hits),
        (Harm::Kick, &found.kicks),
        (Harm::Item, &found.items),
        (Harm::Delete, &found.deletes),
        (Harm::Value, &found.values),
    ] {
        let need = if harm == Harm::Delete { Need::Owner } else { Need::Proof };
        for Harmed { index, params, key } in list {
            let line = p.line(*index);
            for param in each_param(*params) {
                record.ends.push(End {
                    harm,
                    param,
                    need,
                    line,
                    keyed: false,
                    through: Vec::new(),
                    maybe: false,
                    fields: Vec::new(),
                });
            }
            let Some(key) = key else { continue };
            // One place may be named by many marks: "&Doomed&Broken".
            let marks = key.split('&').skip(1).filter(|mark| !mark.is_empty());
            let mut keys: Vec<Key> = marks.map(|mark| format!("&{mark}").into()).collect();
            if keys.is_empty() {
                keys.push((**key).into());
            }
            for key in keys {
                let does = Does::Harm { harm, need, record: Some(number) };
                readers.entry(&key).push(Arc::new(Reader { line, through: Vec::new(), does }));
            }
        }
    }
    for keep in &found.keeps {
        for param in each_param(keep.params) {
            record.stores.push(Store { param, line: p.line(keep.index), ..kept(&keep.key, keep.is_owned) });
        }
    }
    for pass in &found.passes {
        let (known, line) = (&pass.known, p.line(pass.index));
        for key in &known.stored {
            let does = Does::Pass {
                call: pass.call.clone(),
                argument: pass.argument,
                text: known.text != Text::No,
                certain: known.text == Text::Yes,
                amount: known.amount,
                checks: pass.checks.clone(),
            };
            readers.entry(key).push(Arc::new(Reader { line, through: known.after.clone(), does }));
        }
        for param in each_param(known.params) {
            for harm in [Harm::Text, Harm::Amount] {
                let is_text = harm == Harm::Text;
                if if is_text { known.given != Text::No } else { known.counts } {
                    record.passes.push(Pass {
                        call: pass.call.clone(),
                        argument: pass.argument,
                        param,
                        harm,
                        line,
                        checks: pass.checks.clone(),
                        through: known.through.clone(),
                        certain: is_text && known.given == Text::Yes,
                        fields: known.fields.clone(),
                        cleaned: known.cleaned.clone(),
                    });
                }
            }
        }
    }
    for pick in &found.picks {
        for param in each_param(pick.params) {
            record.passes.push(Pass {
                call: pick.call.clone(),
                argument: pick.argument,
                param,
                harm: Harm::Pick,
                line: p.line(pick.index),
                checks: pick.checks.clone(),
                through: Vec::new(),
                certain: false,
                fields: Vec::new(),
                cleaned: None,
            });
        }
    }
    for store in &found.stores {
        let known = &store.known;
        let key_param = store.place.param;
        // "blurb = Tidy.clean(raw)" is text if it turns out that Tidy.clean works on text.
        let unsure = key_param.is_none()
            && known.text == Text::Maybe
            && known.through.iter().any(|call| call.argument.is_some());
        for param in each_param(known.params) {
            for harm in [Harm::Text, Harm::Amount] {
                let counts = if harm == Harm::Text {
                    known.text == Text::Yes || known.text != Text::No && key_param.is_some() || unsure
                } else {
                    known.counts
                };
                if counts {
                    record.stores.push(Store {
                        key: store.place.key.clone(),
                        key_param,
                        param,
                        harm,
                        line: p.line(store.index),
                        checks: store.checks.clone(),
                        through: known.through.clone(),
                        unsure: unsure && harm == Harm::Text,
                        fields: known.fields.clone(),
                    });
                }
            }
        }
    }
}

/// Something that the player picked was put away.
pub fn kept<'a>(key: &Key, is_owned: bool) -> Store<'a> {
    let bits: Bits = if is_owned { HAS_OWNER } else { 0 };
    stored(key, Harm::Pick, Checks { bits, open: None })
}
pub fn stored<'a>(key: &Key, harm: Harm, checks: Checks<'a>) -> Store<'a> {
    Store {
        key: key.clone(),
        key_param: None,
        param: 0,
        harm,
        line: 0,
        checks,
        through: Vec::new(),
        unsure: false,
        fields: Vec::new(),
    }
}

/// The functions whose errors are caught, because something runs them inside pcall.
#[derive(Default)]
pub struct Guards<'a> {
    pub functions: Set<usize>,
    pub names: Set<&'a str>,
}

impl<'a> Guards<'a> {
    pub fn find(p: &Parsed<'a>, world: World<'_, 'a>) -> Self {
        let mut all = Self::default();
        for index in 1..=p.size() {
            if !p.is_name(index) || p.code(index + 1) != "(" || p.code(index - 1) == "function" {
                continue;
            }
            let name = p.code(index);
            let is_pcall = matches!(name, "pcall" | "xpcall");
            let is_promise = matches!(name, "try" | "new") && p.code(index - 2) == "Promise";
            let last = if is_pcall || is_promise { index + 2 } else { p.end_of(index + 1).min(index + 10) };
            if !is_pcall && !(index + 2..=last).any(|inner| p.function_at(inner).is_some()) {
                continue;
            }
            if !is_pcall && !is_promise {
                // A helper such as retry(3, function() ... end), here or in another script.
                let found = world.candidates(&p.call_at(index), OWN);
                let guards = |id: &Id| world.record(*id).own & facts::GUARDS != 0;
                if !found.exact || !found.first().is_some_and(guards) {
                    continue;
                }
            }
            for range in p.arguments(index + 1) {
                if let Some(func) = p.function_at(range.first) {
                    all.guard(p, world.own, func);
                } else if is_pcall && p.is_name(range.last) {
                    let given = p.code(range.last);
                    all.names.insert(given);
                    if let Some(func) = p.function_named(given) {
                        all.guard(p, world.own, func);
                    }
                }
            }
        }
        all
    }
    fn guard(&mut self, p: &Parsed<'a>, file: &File<'a>, func: usize) {
        if self.functions.insert(func) {
            for call in &file.records[func].calls {
                self.names.insert(call.name);
                if let Some(func) = p.function_named(call.name) {
                    self.guard(p, file, func);
                }
            }
        }
    }
}

/// What one script tells about the game, apart from its functions.
#[derive(Default)]
pub struct Learned<'a> {
    pub file: File<'a>,
    protected: Set<&'a str>,
    handed: Vec<Given<'a>>,
    before: Vec<(&'a str, Given<'a>)>,
    dispatch: Dispatch<'a>,
    closes: bool,
    leaves: bool,
    links: super::links::Learned<'a>,
}

/// Learns one script. This can happen for many scripts at the same time.
pub fn learn<'a>(p: &Parsed<'a>, mut file: File<'a>) -> Learned<'a> {
    let id = file.script as FileId;
    record_flows(p, &mut file, None, true);
    let guards = Guards::find(p, World { own: &file, game: None });
    let mut all = Learned { protected: guards.names, ..Learned::default() };
    let mentions = |name: &str| p.mentions.contains(name);
    for (number, func) in p.real_functions().iter().enumerate() {
        // Functions that change a store: function(state, action).
        let first = func.param(1);
        if func.params.len() >= 2 && (first.eq_ignore_ascii_case("state") || first.eq_ignore_ascii_case("_state")) {
            file.records[number].slice = mentions("createProducer") && p.in_table(func.start);
            file.reduces = true;
        }
    }
    file.watches = [
        "Subscribe",
        "subscribe",
        "changed",
        "Changed",
        "GetState",
        "getState",
        "useSelector",
        "useRootSelector",
        "observe",
    ]
    .into_iter()
    .any(mentions);
    note_saves(p, &mut file);
    // Lines that use a DataStore without catching errors on the spot.
    if mentions("GetDataStore") || mentions("GetOrderedDataStore") {
        for index in 1..=p.size() {
            if is_store_call(p.code(index)) && p.code(index - 1) == ":" && p.code(index + 1) == "(" {
                let inner = p.real_functions().iter().rposition(|func| func.holds(index));
                if let Some(number) = inner.filter(|number| p.functions[*number].name.is_some()) {
                    file.records[number].raw_line = Some(p.line(index));
                }
            }
        }
    }
    for given in p.handed() {
        let call = p.call_at(given.index);
        let what = match given.func {
            Some(func) => Listener::Here(func),
            None => Listener::There(p.call_at(given.range.last)),
        };
        let catches = matches!(call.name, "pcall" | "xpcall");
        if catches || call.module.is_some() || call.receiver.is_none() {
            let to = if catches { None } else { Some(call.clone()) };
            all.handed.push(Given { file: id, to, what: what.clone() });
        }
        // Router.use(function(player) ... end) runs before every handler of that router.
        let lower = call.name.to_ascii_lowercase();
        let is_before =
            given.count == 1 || lower.starts_with("use") || lower.contains("middleware") || lower.starts_with("before");
        if let (Some(module), Some(_), true) = (call.module, call.receiver, is_before) {
            all.before.push((module, Given { file: id, to: None, what }));
        }
    }
    if p.loads_in_loop {
        learn_dispatch(p, &file, &mut all.dispatch);
    }
    for index in 1..=p.size() {
        match p.code(index) {
            "BindToClose" => all.closes |= p.code(index + 1) == "(",
            "PlayerRemoving" => all.leaves |= p.code(index + 1) == ":",
            _ => {}
        }
    }
    all.links = super::links::learn(p, &file, id);
    all.file = file;
    all
}

/// Remembers which functions save something, also inside a function that they hand to pcall.
pub fn note_saves(p: &Parsed, file: &mut File) {
    let stores = ["GetDataStore", "GetOrderedDataStore", "GetGlobalDataStore"];
    if !stores.iter().any(|name| p.mentions.contains(name)) {
        return;
    }
    for index in 1..=p.size() {
        if matches!(p.code(index), "SetAsync" | "UpdateAsync" | "IncrementAsync") && p.is_part(index) {
            for (number, func) in p.real_functions().iter().enumerate() {
                if func.holds(index) {
                    file.records[number].save_line.get_or_insert(p.line(index));
                }
            }
        }
    }
}

/// "commands[name].run(player, ...)": which functions this runs in the scripts it loaded.
fn learn_dispatch<'a>(p: &Parsed<'a>, file: &File<'a>, all: &mut Dispatch<'a>) {
    all.limited = file.limited && file.hears_players;
    // "if command.Permission and not isAllowed(player, command.Permission)": commands without it are open to all.
    let learn_gate = |number: usize, command: &str, all: &mut Dispatch<'a>| {
        let func = &p.functions[number];
        let is_gate = |index: &At| {
            p.code(*index) == command
                && p.code(index + 1) == "."
                && p.is_name(index + 2)
                && p.has(index + 2, util::ADMIN)
        };
        let field = (func.first..=func.last).rev().find(is_gate).map(|index| p.code(index + 2));
        all.field = field.or(all.field);
        all.checked |= field.is_none() && file.records[number].own & facts::ADMIN != 0;
    };
    for (number, func) in p.real_functions().iter().enumerate() {
        let player = func.param(1);
        let lower = player.to_ascii_lowercase();
        let is_player = !player.is_empty()
            && (file.hears_players
                || matches!(lower.as_str(), "executor" | "speaker" | "caller" | "invoker" | "admin")
                || is_player_name(&lower));
        for index in if is_player { func.first..func.last + 1 } else { 0..0 } {
            if p.code(index + 1) != player {
                continue;
            }
            let is_path = p.code(index - 2) == ".";
            if p.code(index) == ","
                && is_path
                && p.code(index - 4) == "("
                && matches!(p.code(index - 5), "pcall" | "xpcall")
            {
                all.names.insert(p.code(index - 1)); // pcall(command.Run, player, ...)
                learn_gate(number, p.code(index - 3), all);
            } else if p.code(index) == "("
                && (file.hears_players
                    || is_path && p.code(index - 3) != "self" && !p.aliases.contains_key(p.code(index - 3)))
            {
                if is_path {
                    learn_gate(number, p.code(index - 3), all);
                }
                let callee = p.code(index - 1);
                let is_direct = callee == "]"
                    || p.is_name(index - 1) && !p.is_part(index - 1) && p.function_named(callee).is_none();
                if is_direct {
                    all.any = true;
                } else {
                    all.names.insert(callee);
                }
            }
        }
    }
}

impl<'a> Game<'a> {
    /// Puts together what was learned about every script. They must be in order.
    pub fn new(scripts: Vec<Learned<'a>>, numbers: Set<&'a str>) -> Self {
        let mut game = Self { numbers, ..Self::default() };
        for script in scripts {
            game.add(script);
        }
        game.safe = super::follow::find_safe(&game);
        game
    }

    fn add(&mut self, script: Learned<'a>) {
        let file = script.file;
        let (id, module) = (self.files.len() as FileId, file.module);
        for (index, record) in file.records.iter().enumerate() {
            let is_main = index + 1 == file.records.len();
            let id = Id { file: id, index };
            let first = record.params.first().map_or("", |first| *first);
            if record.params.len() >= 2 && (first.eq_ignore_ascii_case("state") || first.eq_ignore_ascii_case("_state"))
            {
                self.reducers.push(id);
            }
            let Some(name) = record.name.filter(|_| !is_main) else { continue };
            self.by_name.entry(name).or_default().push(id);
            if matches!(record.owner, Some("_G" | "shared")) {
                self.by_module.entry("_G").or_default().entry(&name).push(id);
            }
            if let Some(module) = module {
                self.by_module.entry(module).or_default().entry(&name).push(id);
            }
            if !record.registers.is_empty() {
                self.registrars.insert(name);
            }
        }
        if let Some(module) = module {
            self.modules.entry(module).or_default().push(id);
            if self.by_module.contains_key(module) {
                self.lower_names.insert(module.to_ascii_lowercase(), module);
            }
        }
        for (key, listeners) in &file.listeners.items {
            let list = self.listeners.entry(key.clone()).or_default();
            list.extend(listeners.iter().map(|listener| (id, listener.clone())));
        }
        for (key, readers) in &file.readers.items {
            let list = self.readers.entry(key.clone()).or_default();
            list.extend(readers.iter().map(|reader| (id, reader.clone())));
        }
        self.required.extend(&file.requires);
        for (part, how) in &file.cleans {
            self.cleaned.insert(part, (id, how.clone()));
        }
        for base in &file.extends {
            self.children.entry(base).or_default().push(id);
        }
        self.protected.extend(script.protected);
        self.handed.extend(script.handed);
        for (module, given) in script.before {
            self.before.entry(module).or_default().push(given);
        }
        let (all, new) = (&mut self.dispatch, script.dispatch);
        all.names.extend(new.names);
        all.any |= new.any;
        all.limited |= new.limited;
        all.checked |= new.checked;
        all.field = new.field.or(all.field);
        self.closes |= script.closes;
        self.leaves |= script.leaves;
        self.links.add(script.links, module, id);
        self.files.push(file);
    }
}
