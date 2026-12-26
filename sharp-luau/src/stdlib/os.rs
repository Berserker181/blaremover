//! Clocks and dates. Local time is UTC: reading the time zone would need the
//! system's C library, and Roblox servers run on UTC as well.

use std::time::{SystemTime, UNIX_EPOCH};

use super::library;
use crate::table::Table;
use crate::value::*;
use crate::vm::{Args, Res, Vm};

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub(super) fn install(vm: &mut Vm) {
    library(vm, "os", &[("clock", clock), ("date", date), ("difftime", difftime), ("time", time)]);
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn clock(vm: &mut Vm, _: Args) -> Res<()> {
    vm.ret_number(vm.started.map_or(0.0, |started| started.elapsed().as_secs_f64()));
    Ok(())
}

fn difftime(vm: &mut Vm, args: Args) -> Res<()> {
    let (end, start) = (vm.check_number(args, 0)?, vm.opt_number(args, 1, 0.0)?);
    vm.ret_number(end.trunc() - start.trunc());
    Ok(())
}

/// Days from 1970-01-01 to the first day of a month, which counts from 0.
fn days_to_month(year: i64, month: i64) -> i64 {
    let year = year + month.div_euclid(12);
    let month = month.rem_euclid(12);
    // Counts years from March, which puts the leap day at the end.
    let (year, month) = if month < 2 { (year - 1, month + 10) } else { (year, month - 2) };
    let leap_days = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    year * 365 + leap_days + (month * 153 + 2) / 5 - 719_468
}

struct Date {
    year: i64,
    /// From 0 to 11.
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    /// From 0, a Sunday, to 6.
    weekday: i64,
    /// From 0 to 365.
    yearday: i64,
}

impl Date {
    fn new(time: i64) -> Self {
        let days = time.div_euclid(86_400);
        let seconds = time.rem_euclid(86_400);
        // A first guess that is never too late and at most a year too early.
        let mut year = 1970 + (days as f64 / 365.2425).floor() as i64 - 1;
        while days_to_month(year + 1, 0) <= days {
            year += 1;
        }
        let month = (0..12).rev().find(|m| days_to_month(year, *m) <= days).unwrap_or(0);
        Date {
            year,
            month,
            day: days - days_to_month(year, month) + 1,
            hour: seconds / 3600,
            minute: seconds / 60 % 60,
            second: seconds % 60,
            weekday: (days + 4).rem_euclid(7),
            yearday: days - days_to_month(year, 0),
        }
    }

    /// Formats one `strftime` conversion in the "C" locale.
    fn format(&self, conversion: u8) -> Option<String> {
        let hour12 = (self.hour + 11) % 12 + 1;
        Some(match conversion {
            b'a' => DAYS[self.weekday as usize][..3].into(),
            b'A' => DAYS[self.weekday as usize].into(),
            b'b' => MONTHS[self.month as usize][..3].into(),
            b'B' => MONTHS[self.month as usize].into(),
            b'c' => format!(
                "{} {} {:2} {:02}:{:02}:{:02} {}",
                &DAYS[self.weekday as usize][..3],
                &MONTHS[self.month as usize][..3],
                self.day,
                self.hour,
                self.minute,
                self.second,
                self.year
            ),
            b'd' => format!("{:02}", self.day),
            b'H' => format!("{:02}", self.hour),
            b'I' => format!("{hour12:02}"),
            b'j' => format!("{:03}", self.yearday + 1),
            b'm' => format!("{:02}", self.month + 1),
            b'M' => format!("{:02}", self.minute),
            b'p' => if self.hour < 12 { "AM" } else { "PM" }.into(),
            b'S' => format!("{:02}", self.second),
            b'U' => format!("{:02}", (self.yearday + 7 - self.weekday) / 7),
            b'w' => self.weekday.to_string(),
            b'W' => format!("{:02}", (self.yearday + 7 - (self.weekday + 6) % 7) / 7),
            b'x' => format!("{:02}/{:02}/{:02}", self.month + 1, self.day, self.year.rem_euclid(100)),
            b'X' => format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second),
            b'y' => format!("{:02}", self.year.rem_euclid(100)),
            b'Y' => self.year.to_string(),
            b'z' => "+0000".into(),
            b'Z' => "UTC".into(),
            b'%' => "%".into(),
            _ => return None,
        })
    }
}

fn date(vm: &mut Vm, args: Args) -> Res<()> {
    let format = match vm.opt_str(args, 0)? {
        Some(id) => vm.heap.bytes(id).to_vec(),
        None => b"%c".to_vec(),
    };
    let time = vm.opt_number(args, 1, now() as f64)?;
    let (format, utc) = match format.strip_prefix(b"!") {
        Some(rest) => (rest, true),
        None => (format.as_slice(), false),
    };
    // Years past 9999 or so are of no use and could overflow.
    if (time < 0.0 && !utc) || time.is_nan() || time.abs() > 1e15 {
        vm.ret(Value::Nil);
        return Ok(());
    }
    let date = Date::new(time as i64);
    if format == b"*t" {
        let table = vm.heap.table(Table::with_capacity(0, 9));
        let fields = [
            ("sec", date.second),
            ("min", date.minute),
            ("hour", date.hour),
            ("day", date.day),
            ("month", date.month + 1),
            ("year", date.year),
            ("wday", date.weekday + 1),
            ("yday", date.yearday + 1),
        ];
        for (name, value) in fields {
            super::set(vm, table, name, Value::Number(value as f64));
        }
        super::set(vm, table, "isdst", Value::Bool(false));
        vm.ret(Value::Table(table));
        return Ok(());
    }
    let mut out = Vec::new();
    let mut bytes = format.iter();
    while let Some(byte) = bytes.next() {
        match (byte, bytes.as_slice().first()) {
            (b'%', Some(conversion)) => {
                bytes.next();
                match date.format(*conversion) {
                    Some(text) => out.extend(text.into_bytes()),
                    None => return Err(vm.arg_error(0, "invalid conversion specifier")),
                }
            }
            _ => out.push(*byte),
        }
    }
    vm.ret_str(&out);
    Ok(())
}

fn field(vm: &mut Vm, table: TableId, name: &str, default: Option<i64>) -> Res<i64> {
    let key = Value::Str(vm.heap.string(name.as_bytes()));
    match (vm.to_number(vm.raw_get(table, key)), default) {
        (Some(n), _) => Ok(i64::from(n as i32)),
        (None, Some(default)) => Ok(default),
        (None, None) => Err(vm.error(format!("field '{name}' missing in date table"))),
    }
}

fn time(vm: &mut Vm, args: Args) -> Res<()> {
    if vm.arg(args, 0).is_nil() {
        vm.ret_number(now() as f64);
        return Ok(());
    }
    let table = vm.check_table(args, 0)?;
    let second = field(vm, table, "sec", Some(0))?;
    let minute = field(vm, table, "min", Some(0))?;
    let hour = field(vm, table, "hour", Some(12))?;
    let day = field(vm, table, "day", None)?;
    let month = field(vm, table, "month", None)?;
    let year = field(vm, table, "year", None)?;
    let days = days_to_month(year, month - 1) + day - 1;
    let time = days * 86_400 + hour * 3600 + minute * 60 + second;
    vm.ret(if time < 0 { Value::Nil } else { Value::Number(time as f64) });
    Ok(())
}
