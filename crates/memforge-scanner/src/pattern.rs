//! Byte patterns with wildcards.

use std::fmt;
use std::str::FromStr;

use memforge_core::{Error, Result};

/// One position of a pattern. A byte matches if it equals `value` in the bits
/// that `mask` selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Element {
    value: u8,
    mask: u8,
}

impl Element {
    const ANY: Self = Self { value: 0, mask: 0 };

    const fn exact(value: u8) -> Self {
        Self { value, mask: 0xff }
    }

    const fn matches(self, byte: u8) -> bool {
        byte & self.mask == self.value
    }
}

/// A byte sequence in which positions may be wholly or partly unknown.
///
/// Parsed from hexadecimal such as `48 8B ?? 05`, with or without spaces. A `?`
/// can also stand for a single digit, as in `4?`, and a lone `?` for a byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    elements: Vec<Element>,
    /// A fully known byte and its position, used to find candidates quickly.
    anchor: Option<(usize, u8)>,
}

impl Pattern {
    /// Longest supported pattern in bytes.
    pub const MAX_LEN: usize = 4096;

    /// A pattern without wildcards.
    pub fn exact(bytes: &[u8]) -> Result<Self> {
        Self::new(bytes.iter().copied().map(Element::exact).collect())
    }

    fn new(elements: Vec<Element>) -> Result<Self> {
        if elements.iter().all(|element| element.mask == 0) {
            return Err(Error::InvalidInput(
                "a byte pattern needs at least one known digit".into(),
            ));
        }
        if elements.len() > Self::MAX_LEN {
            return Err(Error::InvalidInput(format!(
                "a byte pattern can have at most {} bytes",
                Self::MAX_LEN
            )));
        }
        let known = || {
            elements
                .iter()
                .enumerate()
                .filter(|(_, element)| element.mask == 0xff)
                .map(|(index, element)| (index, element.value))
        };
        // Zero is by far the most common byte in memory, so prefer any other.
        let anchor = known()
            .find(|(_, value)| *value != 0)
            .or_else(|| known().next());
        Ok(Self { elements, anchor })
    }

    #[allow(clippy::len_without_is_empty)] // a pattern is never empty
    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// Whether `data` starts with the pattern.
    pub fn matches(&self, data: &[u8]) -> bool {
        data.len() >= self.len()
            && self
                .elements
                .iter()
                .zip(data)
                .all(|(element, byte)| element.matches(*byte))
    }

    /// Calls `found` with the offset of every match in ascending order,
    /// including overlapping ones.
    pub fn find_in(&self, data: &[u8], mut found: impl FnMut(usize)) {
        if data.len() < self.len() {
            return;
        }
        let starts = data.len() - self.len() + 1;
        match self.anchor {
            Some((index, byte)) => {
                memchr::memchr_iter(byte, &data[index..index + starts])
                    .filter(|start| self.matches(&data[*start..]))
                    .for_each(found);
            }
            None => (0..starts)
                .filter(|start| self.matches(&data[*start..]))
                .for_each(&mut found),
        }
    }
}

impl FromStr for Pattern {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let invalid = |token: &str| {
            Error::InvalidInput(format!(
                "`{token}` in a byte pattern is not made of pairs of hexadecimal digits or `?`"
            ))
        };
        let mut elements = Vec::new();
        for token in text.split_whitespace() {
            if token == "?" {
                elements.push(Element::ANY);
                continue;
            }
            let digits: Vec<char> = token.strip_prefix("0x").unwrap_or(token).chars().collect();
            if digits.is_empty() || !digits.len().is_multiple_of(2) {
                return Err(invalid(token));
            }
            for pair in digits.chunks(2) {
                let (high, low) = (digit(pair[0]), digit(pair[1]));
                let (Some(high), Some(low)) = (high, low) else {
                    return Err(invalid(token));
                };
                elements.push(Element {
                    value: high.value << 4 | low.value,
                    mask: high.mask << 4 | low.mask,
                });
            }
        }
        Self::new(elements)
    }
}

/// Value and mask of a single digit.
fn digit(text: char) -> Option<Element> {
    if text == '?' {
        return Some(Element::ANY);
    }
    let value = u8::try_from(text.to_digit(16)?).ok()?;
    Some(Element { value, mask: 0xf })
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, element) in self.elements.iter().enumerate() {
            if index > 0 {
                f.write_str(" ")?;
            }
            for shift in [4, 0] {
                if element.mask >> shift & 0xf == 0 {
                    f.write_str("?")?;
                } else {
                    write!(f, "{:X}", element.value >> shift & 0xf)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn pattern(text: &str) -> Pattern {
        text.parse().unwrap()
    }

    fn find(pattern: &Pattern, data: &[u8]) -> Vec<usize> {
        let mut found = Vec::new();
        pattern.find_in(data, |offset| found.push(offset));
        found
    }

    #[test]
    fn parses_spaced_and_packed_forms() {
        assert_eq!(pattern("48 8b ? 05"), pattern("488B??05"));
        assert_eq!(pattern("0x48 8B"), pattern("48 8B"));
        assert_eq!(pattern("48 ?b 0? ??").to_string(), "48 ?B 0? ??");
    }

    #[test]
    fn rejects_malformed_patterns() {
        for text in ["", "??", "? ?", "4", "4G", "48 8", "é1", "+1", "0x"] {
            assert!(text.parse::<Pattern>().is_err(), "{text:?} was accepted");
        }
        assert!(Pattern::exact(&[1; Pattern::MAX_LEN]).is_ok());
        assert!(Pattern::exact(&[1; Pattern::MAX_LEN + 1]).is_err());
    }

    #[test]
    fn finds_overlapping_matches() {
        assert_eq!(
            find(&pattern("AA AA"), &[0xAA, 0xAA, 0xAA, 0, 0xAA]),
            [0, 1]
        );
        assert_eq!(find(&pattern("00 00"), &[0, 0, 0]), [0, 1]);
    }

    #[test]
    fn honours_whole_and_partial_wildcards() {
        let data = [0x01, 0x42, 0x13, 0x09, 0x42, 0x24];
        assert_eq!(find(&pattern("?? 42"), &data), [0, 3]);
        assert_eq!(find(&pattern("42 1?"), &data), [1]);
        assert_eq!(find(&pattern("4? ?4"), &data), [4]);
        assert_eq!(find(&pattern("42 ?? 09"), &data), [1]);
    }

    #[test]
    fn does_not_match_past_the_end() {
        assert_eq!(find(&pattern("01 02"), &[0, 1]), []);
        assert_eq!(find(&pattern("01 ??"), &[0, 1]), []);
        assert_eq!(find(&pattern("?? ?? 01"), &[1]), []);
    }

    proptest! {
        /// Few distinct bytes, so that matches and near misses are common.
        #[test]
        fn search_agrees_with_testing_every_offset(
            data in prop::collection::vec(0u8..3, 0..200),
            elements in prop::collection::vec(
                (0u8..3, prop::sample::select(vec![0u8, 0x0f, 0xf0, 0xff])),
                1..5,
            ),
        ) {
            let elements = elements
                .into_iter()
                .map(|(value, mask)| Element { value: value & mask, mask })
                .collect();
            let Ok(pattern) = Pattern::new(elements) else { return Ok(()) };
            let expected: Vec<usize> = (0..data.len())
                .filter(|offset| pattern.matches(&data[*offset..]))
                .collect();
            prop_assert_eq!(find(&pattern, &data), expected);
            prop_assert_eq!(pattern.to_string().parse::<Pattern>().unwrap(), pattern);
        }
    }
}
