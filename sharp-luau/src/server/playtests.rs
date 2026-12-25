//! News from playtests, on its way to the window where the game is made.
//!
//! A playtest runs in the same process as the window that started it, but neither can see the other, and Studio tells
//! neither who it is: games that aren't published all have the number 0, and saved settings are shared by all windows.
//! What both can see is when their process started, by two clocks. That is what brings them together here.
//! If the news could belong to more than one window, nobody gets it: no news is better than wrong news.

use super::{refuse, Answer, MISSING};
use crate::json::{map, Json};

/// From one playtest, until somebody asks. A script that fails in every frame must not fill the memory.
const MOST_EVENTS: usize = 500;
/// Playtests that nobody asked about. The oldest one makes room.
const MOST_PLAYTESTS: usize = 16;
const MOST_WINDOWS: usize = 64;
/// How far two looks at one process can be apart, in milliseconds. The clock on the wall can be corrected in between.
/// Measured in Studio 0.751: 2 and 3. Two windows that were opened together were 18 and 733 apart.
const START_APART: f64 = 500.0;
const CLOCK_APART: f64 = 6.0;

/// When a process of Studio started, in milliseconds: on the wall, and on the clock that counts since the computer did.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Process {
    start: f64,
    clock: f64,
}

impl Process {
    pub fn read(body: &Json) -> Option<Self> {
        let number = |name| match body.get("process")?.get(name)? {
            Json::Number(number) if number.is_finite() => Some(*number),
            _ => None,
        };
        Some(Self { start: number("start")?, clock: number("clock")? })
    }

    fn is(self, other: Self) -> bool {
        (self.start - other.start).abs() <= START_APART && (self.clock - other.clock).abs() <= CLOCK_APART
    }
}

#[derive(PartialEq)]
enum From {
    Process(Process),
    /// The number of the game, from plugins that don't know their process (protocol 3).
    Game(String),
}

#[derive(Default)]
pub struct Playtests {
    /// The one that was heard last is at the end.
    windows: Vec<(String, Process)>,
    news: Vec<(From, Vec<Json>)>,
}

impl Playtests {
    /// Notes which process a window is in.
    pub fn meet(&mut self, window: &str, process: Process) {
        self.windows.retain(|(name, _)| name != window);
        if self.windows.len() >= MOST_WINDOWS {
            self.windows.remove(0);
        }
        self.windows.push((window.to_owned(), process));
    }

    fn from(body: &Json) -> Option<From> {
        let game = || body.get("game").and_then(Json::text).map(|game| From::Game(game.to_owned()));
        Process::read(body).map(From::Process).or_else(game)
    }

    /// Keeps what a playtest tells.
    pub fn keep(&mut self, body: &Json) -> Answer {
        let (Some(from), Some(events)) = (Self::from(body), body.get("events").and_then(Json::list)) else {
            return refuse(400, MISSING);
        };
        let is_same = |known: &From| match (known, &from) {
            (From::Process(known), From::Process(new)) => known.is(*new),
            (known, new) => known == new,
        };
        let position = self.news.iter().position(|(known, _)| is_same(known)).unwrap_or_else(|| {
            if self.news.len() >= MOST_PLAYTESTS {
                self.news.remove(0);
            }
            self.news.push((from, Vec::new()));
            self.news.len() - 1
        });
        let kept = &mut self.news[position].1;
        kept.extend_from_slice(events);
        kept.drain(..kept.len().saturating_sub(MOST_EVENTS));
        Ok(map([]))
    }

    /// Hands over what happened in the playtests of one window, and forgets it. `unclear` counts what could be from
    /// this window or from another one.
    pub fn give(&mut self, body: &Json) -> Answer {
        let Some(asker) = Self::from(body) else { return refuse(400, MISSING) };
        let window = body.get("window").and_then(Json::text);
        if let (Some(window), From::Process(process)) = (window, &asker) {
            self.meet(window, *process);
        }
        let (mut mine, mut unclear) = (Vec::new(), 0);
        for (from, events) in std::mem::take(&mut self.news) {
            let is_mine = match (&from, &asker) {
                (From::Process(from), From::Process(asker)) => from.is(*asker),
                (from, asker) => from == asker,
            };
            if !is_mine {
                self.news.push((from, events));
                continue;
            }
            let fits_other = |(name, process): &(String, Process)| {
                Some(name.as_str()) != window && matches!(&from, From::Process(from) if from.is(*process))
            };
            if self.windows.iter().any(fits_other) {
                unclear += events.len();
            } else {
                mine.extend(events);
            }
        }
        Ok(map([("events", Json::List(mine)), ("unclear", unclear.into())]))
    }
}
