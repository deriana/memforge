//! Pointer paths and their text form.

use std::fmt;
use std::str::FromStr;

use memforge_core::{Error, MemoryAddress, Result};

/// More than a scan finds, but enough to keep a damaged file from being
/// followed forever.
const MAX_OFFSETS: usize = 32;

/// Where a path begins.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Base {
    /// Relative to the start of a module, which is found by its file name.
    Module { name: String, offset: u64 },
    /// Only useful if the program is always loaded at the same place.
    Address(MemoryAddress),
}

/// How to get to a value from a fixed place.
///
/// The pointer at the base is read and the first offset added to it. If there
/// are more offsets, the result is the address of the next pointer. Without any
/// offset, the base itself is the target.
///
/// As text it is the base and the offsets with commas in between, such as
/// `game.exe+0x1a40,0x10,-0x8`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PointerPath {
    pub base: Base,
    pub offsets: Vec<i64>,
}

impl PointerPath {
    /// Number of pointers that have to be read.
    pub fn depth(&self) -> usize {
        self.offsets.len()
    }

    /// The offsets as text, with commas in between.
    pub fn offsets_text(&self) -> String {
        let offsets: Vec<String> = self.offsets.iter().map(|offset| hex(*offset)).collect();
        offsets.join(",")
    }
}

fn hex(offset: i64) -> String {
    let sign = if offset < 0 { "-" } else { "" };
    format!("{sign}{:#x}", offset.unsigned_abs())
}

impl fmt::Display for Base {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Module { name, offset } => write!(f, "{name}+{offset:#x}"),
            Self::Address(address) => address.fmt(f),
        }
    }
}

impl fmt::Display for PointerPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.base.fmt(f)?;
        self.offsets
            .iter()
            .try_for_each(|offset| write!(f, ",{}", hex(*offset)))
    }
}

impl FromStr for PointerPath {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let invalid = || {
            Error::InvalidInput(format!(
                "{text:?} is not a pointer path; write it like game.exe+0x1a40,0x10,-0x8"
            ))
        };
        // Names can contain all of these characters, but numbers cannot.
        let (name, numbers) = match text.rsplit_once('+') {
            Some((name, numbers)) => (Some(name), numbers),
            None => (None, text),
        };
        let mut numbers = numbers.split(',');
        let first = numbers.next().unwrap_or_default().trim();
        let first: MemoryAddress = first.parse().map_err(|_| invalid())?;
        let base = match name {
            Some(name) if is_usable_name(name) => Base::Module {
                name: name.into(),
                offset: first.get(),
            },
            Some(_) => return Err(invalid()),
            None => Base::Address(first),
        };
        let offsets: Option<Vec<i64>> = numbers.map(|number| parse_offset(number.trim())).collect();
        let offsets = offsets.ok_or_else(invalid)?;
        if offsets.len() > MAX_OFFSETS {
            return Err(invalid());
        }
        Ok(Self { base, offsets })
    }
}

fn parse_offset(text: &str) -> Option<i64> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text),
    };
    let size: MemoryAddress = digits.parse().ok()?;
    let size = i64::try_from(size.get()).ok()?;
    Some(if negative { -size } else { size })
}

/// Whether the text form of a path can hold this name.
pub(crate) fn is_usable_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('#') && !name.contains(char::is_control)
}

/// A list of paths as text, one on each line.
pub fn write_paths(paths: &[PointerPath]) -> String {
    let mut text = String::from("# MemForge pointer paths\n");
    for path in paths {
        text += &format!("{path}\n");
    }
    text
}

/// Reads what [`write_paths`] wrote. Empty lines and lines that start with `#`
/// are skipped.
pub fn read_paths(text: &str) -> Result<Vec<PointerPath>> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|(index, line)| {
            line.parse().map_err(|_| {
                Error::InvalidFile(format!("line {} is not a pointer path", index + 1))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_parsed() {
        let path: PointerPath = "libstdc++.so.6,a+0x1a40, 0x10,-0x8,16".parse().unwrap();
        let base = Base::Module {
            name: "libstdc++.so.6,a".into(),
            offset: 0x1a40,
        };
        assert_eq!(path.base, base);
        assert_eq!(path.offsets, [0x10, -8, 16]);
        assert_eq!(path.depth(), 3);
        assert_eq!(path.to_string(), "libstdc++.so.6,a+0x1a40,0x10,-0x8,0x10");

        let path: PointerPath = "0x1000,0".parse().unwrap();
        assert_eq!(path.base, Base::Address(MemoryAddress::new(0x1000)));
        assert_eq!(path.to_string(), "0x000000001000,0x0");
        assert_eq!("a+0".parse::<PointerPath>().unwrap().depth(), 0);
    }

    #[test]
    fn nonsense_is_refused() {
        let long = format!("a+0x1{}", ",0x1".repeat(MAX_OFFSETS + 1));
        for text in [
            "",
            "a",
            "+0x1",
            "a+",
            "a+0x1,",
            "a+0x1,--1",
            "a+-1",
            "a+0x1,0x8000000000000000",
            "#a+0x1",
            "a\u{7}+0x1",
            long.as_str(),
        ] {
            assert!(text.parse::<PointerPath>().is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn lists_survive() {
        let paths: Vec<PointerPath> = ["a b.exe+0x10,0x8", "a b.exe+0x18"]
            .map(|text| text.parse().unwrap())
            .into();
        let text = write_paths(&paths);
        assert_eq!(read_paths(&text).unwrap(), paths);
        assert_eq!(read_paths(&text.replace('\n', "\r\n")).unwrap(), paths);
        let error = read_paths("# list\n\nnonsense\n").unwrap_err();
        assert!(error.to_string().contains("line 3"), "{error}");
    }
}
