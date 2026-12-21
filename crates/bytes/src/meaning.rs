//! What bytes are as numbers, characters and dates.

/// One way to read the bytes at a place.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Meaning {
    /// What they are read as.
    pub name: &'static str,
    /// What they are with the low byte first. `None` when too few bytes follow, or they mean nothing.
    pub little: Option<String>,
    /// The same with the high byte first.
    pub big: Option<String>,
    /// Both orders are the same by nature: a single byte, or UTF-8.
    pub same: bool,
}

/// The first `N` bytes.
fn head<const N: usize>(bytes: &[u8]) -> Option<[u8; N]> {
    bytes.first_chunk::<N>().copied()
}

/// Everything the bytes at a place can mean. Eight bytes are enough for all of it.
pub fn meanings(bytes: &[u8]) -> Vec<Meaning> {
    let one = |name, value: Option<String>| Meaning { name, little: value.clone(), big: value, same: true };
    macro_rules! both {
        ($name:literal, $number:ty, $write:expr) => {
            Meaning {
                name: $name,
                little: head(bytes).map(<$number>::from_le_bytes).and_then($write),
                big: head(bytes).map(<$number>::from_be_bytes).and_then($write),
                same: false,
            }
        };
    }
    fn plain(n: impl ToString) -> Option<String> {
        Some(n.to_string())
    }
    let first = bytes.first().copied();
    vec![
        one("Binary", first.map(|b| format!("{:04b} {:04b}", b >> 4, b & 15))),
        one("Signed 8 bits", first.map(|b| b.cast_signed().to_string())),
        one("Unsigned 8 bits", first.map(|b| b.to_string())),
        both!("Signed 16 bits", i16, plain),
        both!("Unsigned 16 bits", u16, plain),
        both!("Signed 32 bits", i32, plain),
        both!("Unsigned 32 bits", u32, plain),
        both!("Signed 64 bits", i64, plain),
        both!("Unsigned 64 bits", u64, plain),
        both!("Float 32 bits", f32, |x: f32| Some(float(f64::from(x), x.to_string(), format!("{x:e}")))),
        both!("Float 64 bits", f64, |x: f64| Some(float(x, x.to_string(), format!("{x:e}")))),
        one("UTF-8", utf8(bytes)),
        Meaning { name: "UTF-16", little: utf16(bytes, u16::from_le_bytes), big: utf16(bytes, u16::from_be_bytes), same: false },
        both!("Date, seconds", u32, |s: u32| date(i64::from(s), 0)),
        both!("Date, milliseconds", i64, |ms: i64| date(ms.div_euclid(1000), ms.rem_euclid(1000))),
    ]
}

/// A number in the shorter of its two ways to write it.
fn float(x: f64, plain: String, short: String) -> String {
    if x == 0.0 || !x.is_finite() || (1e-4..1e9).contains(&x.abs()) { plain } else { short }
}

fn utf8(bytes: &[u8]) -> Option<String> {
    let long = match bytes.first()? {
        0..=0x7F => 1,
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    character(std::str::from_utf8(bytes.get(..long)?).ok()?.chars().next()?)
}

fn utf16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> Option<String> {
    let units = bytes.as_chunks::<2>().0.iter().take(2).copied().map(read);
    character(char::decode_utf16(units).next()?.ok()?)
}

/// A character with its number; those that cannot be seen are only a number.
fn character(c: char) -> Option<String> {
    let number = format!("U+{:04X}", u32::from(c));
    Some(if c.is_control() || c.is_whitespace() { number } else { format!("{c}  {number}") })
}

/// A moment, counted from the start of 1970 in UTC. Only years people write.
fn date(seconds: i64, millis: i64) -> Option<String> {
    let (day, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, day) = civil(day)?;
    let clock = format!("{:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60);
    let millis = if millis == 0 { String::new() } else { format!(".{millis:03}") };
    Some(format!("{year:04}-{month:02}-{day:02} {clock}{millis} UTC"))
}

/// The year, month and day of a day counted from the start of 1970.
fn civil(day: i64) -> Option<(i64, i64, i64)> {
    // Counted from the first of March of year 0, a leap day is the last day of its year, and the
    // calendar repeats after 400 years.
    let day = day.checked_add(719_468)?;
    let (era, day) = (day.div_euclid(146_097), day.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    // The months from March on have 31, 30, 31, 30, 31 days, again and again: 153 in five.
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 { (month + 3, 0) } else { (month - 9, 1) };
    let year = era * 400 + year + next;
    (1..=9999).contains(&year).then_some((year, month, date))
}
