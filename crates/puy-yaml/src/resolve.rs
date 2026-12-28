//! From the text of a scalar to its value: the core schema of YAML 1.2, the words of YAML 1.1,
//! and the standard tags.

use std::rc::Rc;

use crate::{Value, Version};

/// The standard tags (`tag:yaml.org,2002:…`), and the `!` that only turns the types off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tag {
    NonSpecific,
    Str,
    Null,
    Bool,
    Int,
    Float,
    Seq,
    Map,
}

impl Tag {
    /// The tag of the full name `name`, if it is one of the standard ones.
    pub(crate) fn standard(name: &str) -> Option<Tag> {
        Some(match name.strip_prefix("tag:yaml.org,2002:")? {
            "str" => Tag::Str,
            "null" => Tag::Null,
            "bool" => Tag::Bool,
            "int" => Tag::Int,
            "float" => Tag::Float,
            "seq" => Tag::Seq,
            "map" => Tag::Map,
            _ => return None,
        })
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Tag::NonSpecific => "!",
            Tag::Str => "!!str",
            Tag::Null => "!!null",
            Tag::Bool => "!!bool",
            Tag::Int => "!!int",
            Tag::Float => "!!float",
            Tag::Seq => "!!seq",
            Tag::Map => "!!map",
        }
    }
}

/// The value of a scalar; `plain` when it has no quotes and is not a block scalar.
pub(crate) fn scalar(
    text: &Rc<str>,
    plain: bool,
    tag: Option<Tag>,
    version: Version,
) -> Result<Value, String> {
    let mismatch = |tag: Tag| Err(format!("`{}` does not fit the tag `{}`", text, tag.name()));
    match tag {
        None if plain => Ok(match implicit(text, version)? {
            Some(value) => value,
            None => Value::String(text.clone()),
        }),
        None | Some(Tag::Str | Tag::NonSpecific) => Ok(Value::String(text.clone())),
        // Whole numbers too, whatever their size
        Some(Tag::Float) if is_decimal(text) => decimal(text),
        Some(tag) => match (tag, implicit(text, version)?) {
            (Tag::Null, Some(value @ Value::Null))
            | (Tag::Bool, Some(value @ Value::Boolean(_)))
            | (Tag::Int, Some(value @ Value::Integer(_)))
            | (Tag::Float, Some(value @ Value::Float(_))) => Ok(value),
            (Tag::Float, Some(Value::Integer(i))) => Ok(Value::Float(i as f64)),
            _ => mismatch(tag),
        },
    }
}

/// The value of a plain scalar that is not a string. A number no `i64` or `f64` holds is an error.
fn implicit(text: &str, version: Version) -> Result<Option<Value>, String> {
    Ok(Some(match text {
        "" | "~" | "null" | "Null" | "NULL" => Value::Null,
        "true" | "True" | "TRUE" => Value::Boolean(true),
        "false" | "False" | "FALSE" => Value::Boolean(false),
        "yes" | "Yes" | "YES" | "on" | "On" | "ON" if version == Version::V1_1 => {
            Value::Boolean(true)
        }
        "no" | "No" | "NO" | "off" | "Off" | "OFF" if version == Version::V1_1 => {
            Value::Boolean(false)
        }
        ".nan" | ".NaN" | ".NAN" => Value::Float(f64::NAN),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => Value::Float(f64::INFINITY),
        "-.inf" | "-.Inf" | "-.INF" => Value::Float(f64::NEG_INFINITY),
        _ => return number(text),
    }))
}

fn number(text: &str) -> Result<Option<Value>, String> {
    let all =
        |digits: &str, is: fn(&u8) -> bool| !digits.is_empty() && digits.bytes().all(|b| is(&b));
    let radix = if let Some(digits) = text.strip_prefix("0x") {
        all(digits, u8::is_ascii_hexdigit).then_some((digits, 16))
    } else if let Some(digits) = text.strip_prefix("0o") {
        all(digits, |b| matches!(b, b'0'..=b'7')).then_some((digits, 8))
    } else {
        let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
        all(digits, u8::is_ascii_digit).then_some((text, 10))
    };
    if let Some((digits, radix)) = radix {
        return match i64::from_str_radix(digits, radix) {
            Ok(i) => Ok(Some(Value::Integer(i))),
            Err(_) => Err(format!("integer `{text}` is out of range")),
        };
    }
    if !is_decimal(text) {
        return Ok(None);
    }
    decimal(text).map(Some)
}

fn decimal(text: &str) -> Result<Value, String> {
    match text.parse::<f64>() {
        Ok(f) if f.is_finite() => Ok(Value::Float(f)),
        _ => Err(format!("float `{text}` is out of range")),
    }
}

/// Digits, with or without a point and an exponent: `1.5`, `.5`, `5.`, `1e3`, `-1.5E-3`, `15`.
fn is_decimal(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(i) => (&unsigned[..i], Some(&unsigned[i + 1..])),
        None => (unsigned, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    digits(whole)
        && digits(fraction)
        && !(whole.is_empty() && fraction.is_empty())
        && exponent.is_none_or(|e| {
            let e = e.strip_prefix(['+', '-']).unwrap_or(e);
            !e.is_empty() && digits(e)
        })
}
