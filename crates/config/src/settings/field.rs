//! How one setting is read from JSON and written back.

use crate::jsonc::describe;
use serde_json::Value;
use std::collections::BTreeMap;

/// A type a setting can have.
pub(super) trait Field: Sized {
    /// The value, or what is wrong with it, to go after the setting's name: "must be true or false,
    /// but it is null".
    fn read(value: &Value) -> Result<Self, String>;
    fn write(&self) -> Value;
}

/// The wording for a value of the wrong kind.
pub(super) fn wrong(want: &str, value: &Value) -> String {
    format!("must be {want}, but it is {}", describe(value))
}

impl Field for bool {
    fn read(value: &Value) -> Result<bool, String> {
        value.as_bool().ok_or_else(|| wrong("true or false", value))
    }
    fn write(&self) -> Value {
        Value::Bool(*self)
    }
}

impl Field for String {
    fn read(value: &Value) -> Result<String, String> {
        value.as_str().map(str::to_owned).ok_or_else(|| wrong("text in double quotes", value))
    }
    fn write(&self) -> Value {
        Value::String(self.clone())
    }
}

impl Field for f32 {
    fn read(value: &Value) -> Result<f32, String> {
        value.as_f64().map(|n| n as f32).filter(|n| n.is_finite()).ok_or_else(|| wrong("a number", value))
    }
    fn write(&self) -> Value {
        // Through the shortest decimal text, so that 13.1 is written back as 13.1.
        self.to_string().parse::<f64>().ok().and_then(serde_json::Number::from_f64).map_or(Value::Null, Value::Number)
    }
}

/// A whole number of 0 or more; `4.0` counts as 4.
fn whole(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_f64().filter(|n| *n >= 0.0 && n.fract() == 0.0 && *n < 9.0e15).map(|n| n as u64))
}

macro_rules! whole_numbers {
    ($($ty:ty),*) => {$(
        impl Field for $ty {
            fn read(value: &Value) -> Result<$ty, String> {
                whole(value).and_then(|n| <$ty>::try_from(n).ok()).ok_or_else(|| wrong("a whole number, 0 or more", value))
            }
            fn write(&self) -> Value {
                Value::from(*self)
            }
        }
    )*};
}
whole_numbers!(u32, u64, usize);

impl Field for BTreeMap<String, String> {
    fn read(value: &Value) -> Result<Self, String> {
        let want = "a group of texts such as {\"tpl\": \"html\"}";
        let entries = value.as_object().ok_or_else(|| wrong(want, value))?;
        entries.iter().map(|(k, v)| Ok((k.clone(), v.as_str().ok_or_else(|| wrong(want, v))?.to_owned()))).collect()
    }
    fn write(&self) -> Value {
        Value::Object(self.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect())
    }
}

impl<T: Field> Field for Vec<T> {
    fn read(value: &Value) -> Result<Vec<T>, String> {
        let items = value.as_array().ok_or_else(|| wrong("a list in [ ]", value))?;
        let one = |(i, item): (usize, &Value)| T::read(item).map_err(|why| format!("has a wrong entry: number {} {why}", i + 1));
        items.iter().enumerate().map(one).collect()
    }
    fn write(&self) -> Value {
        Value::Array(self.iter().map(Field::write).collect())
    }
}

/// Keeps a number inside the range it makes sense in; says so when it had to change it.
pub(super) fn limit<T: PartialOrd + Copy + std::fmt::Display>(name: &str, value: &mut T, low: T, high: T) -> Option<String> {
    let kept = if *value < low {
        low
    } else if *value > high {
        high
    } else {
        return None;
    };
    let problem = format!("\"{name}\" is {value}, but it must be from {low} to {high}; {kept} is used");
    *value = kept;
    Some(problem)
}

/// The known name closest to a misspelt one, when one is close enough to suggest.
pub(super) fn closest(wrong: &str, known: &[&'static str]) -> Option<&'static str> {
    if wrong.len() > 64 {
        return None;
    }
    let wrong = wrong.to_lowercase().replace([' ', '-', '.'], "_");
    known
        .iter()
        .map(|name| (distance(&wrong, name), *name))
        .min_by_key(|(d, _)| *d)
        .filter(|(d, name)| *d <= name.len().div_ceil(4).min(3))
        .map(|(_, name)| name)
}

/// How many letters have to be added, removed or changed to turn one name into the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut next = Vec::with_capacity(row.len());
        next.push(i + 1);
        for (j, y) in b.iter().enumerate() {
            let change = row.get(j).copied().unwrap_or(0) + usize::from(x != *y);
            let add = next.get(j).copied().unwrap_or(0) + 1;
            let remove = row.get(j + 1).copied().unwrap_or(0) + 1;
            next.push(change.min(add).min(remove));
        }
        row = next;
    }
    row.last().copied().unwrap_or(0)
}
