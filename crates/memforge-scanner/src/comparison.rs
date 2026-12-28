//! Scan conditions and their evaluation against raw memory.

use std::fmt;

use memforge_core::{Error, Result};

use crate::pattern::Pattern;
use crate::scalar::Scalar;
use memforge_core::{MemoryDataType, Value};

/// The condition a value has to meet.
///
/// Floating-point values are compared exactly. Use [`Between`](Self::Between)
/// to allow for rounding.
#[derive(Debug, Clone, PartialEq)]
pub enum Comparison {
    Exact(Value),
    /// Like `Exact` for byte arrays, but with wildcards.
    Matches(Pattern),
    GreaterThan(Value),
    LessThan(Value),
    AtLeast(Value),
    AtMost(Value),
    /// Both bounds are included.
    Between(Value, Value),
    /// Accepts everything, to be narrowed down by later scans.
    Unknown,
    Increased,
    Decreased,
    Changed,
    Unchanged,
}

impl Comparison {
    /// Parses user input for values of type `data_type`.
    ///
    /// A value alone or after `=` stands for [`Exact`](Self::Exact). `>`, `>=`,
    /// `<` and `<=` compare with a value, and `1..10` includes both ends. The
    /// other conditions are written as their names, such as `unchanged`. Byte
    /// arrays take a [`Pattern`].
    pub fn parse(data_type: MemoryDataType, text: &str) -> Result<Self> {
        let text = text.trim();
        let by_name = match text.to_ascii_lowercase().as_str() {
            "unknown" => Some(Self::Unknown),
            "increased" => Some(Self::Increased),
            "decreased" => Some(Self::Decreased),
            "changed" => Some(Self::Changed),
            "unchanged" => Some(Self::Unchanged),
            _ => None,
        };
        if let Some(comparison) = by_name {
            return Ok(comparison);
        }
        if data_type == MemoryDataType::Bytes {
            let pattern = text.strip_prefix('=').unwrap_or(text);
            return pattern.parse().map(Self::Matches);
        }
        let value = |text| Value::parse(data_type, text);
        // The longer operators come first, because `>` is the start of `>=`.
        for operator in [">=", "<=", "==", ">", "<", "="] {
            let Some(rest) = text.strip_prefix(operator) else {
                continue;
            };
            let value = value(rest)?;
            return Ok(match operator {
                ">=" => Self::AtLeast(value),
                "<=" => Self::AtMost(value),
                ">" => Self::GreaterThan(value),
                "<" => Self::LessThan(value),
                _ => Self::Exact(value),
            });
        }
        if let Some((low, high)) = text.split_once("..") {
            return Ok(Self::Between(value(low)?, value(high)?));
        }
        value(text).map(Self::Exact)
    }

    /// Whether the condition needs a value from an earlier scan.
    pub fn needs_previous(&self) -> bool {
        matches!(
            self,
            Self::Increased | Self::Decreased | Self::Changed | Self::Unchanged
        )
    }
}

impl fmt::Display for Comparison {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exact(value) => write!(f, "= {value}"),
            Self::Matches(pattern) => write!(f, "= {pattern}"),
            Self::GreaterThan(value) => write!(f, "> {value}"),
            Self::LessThan(value) => write!(f, "< {value}"),
            Self::AtLeast(value) => write!(f, ">= {value}"),
            Self::AtMost(value) => write!(f, "<= {value}"),
            Self::Between(low, high) => write!(f, "{low}..{high}"),
            Self::Unknown => f.write_str("unknown"),
            Self::Increased => f.write_str("increased"),
            Self::Decreased => f.write_str("decreased"),
            Self::Changed => f.write_str("changed"),
            Self::Unchanged => f.write_str("unchanged"),
        }
    }
}

/// Which offsets of a buffer to test: `first`, `first + step` and so on, as
/// long as they are below `limit`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Offsets {
    pub first: usize,
    pub limit: usize,
    pub step: usize,
}

/// A comparison compiled for one data type.
pub(crate) trait Matcher: Send + Sync {
    /// Size of a value in bytes.
    fn width(&self) -> usize;

    /// Tests one value. Both slices are exactly `width` bytes long.
    fn test(&self, current: &[u8], previous: Option<&[u8]>) -> bool;

    /// Appends the offsets of matching values that lie completely in
    /// `current`. `previous`, if given, is as long as `current`.
    fn find(
        &self,
        current: &[u8],
        previous: Option<&[u8]>,
        offsets: Offsets,
        found: &mut Vec<usize>,
    );
}

#[derive(Clone, Copy)]
enum Condition<T> {
    Exact(T),
    GreaterThan(T),
    LessThan(T),
    AtLeast(T),
    AtMost(T),
    Between(T, T),
    Unknown,
    Increased,
    Decreased,
    Changed,
    Unchanged,
}

impl<T: Scalar> Matcher for Condition<T> {
    fn width(&self) -> usize {
        T::WIDTH
    }

    #[inline]
    fn test(&self, current: &[u8], previous: Option<&[u8]>) -> bool {
        let Some(value) = T::load(current) else {
            return false;
        };
        let before = || previous.and_then(T::load);
        match *self {
            Self::Exact(expected) => value == expected,
            Self::GreaterThan(bound) => value > bound,
            Self::LessThan(bound) => value < bound,
            Self::AtLeast(bound) => value >= bound,
            Self::AtMost(bound) => value <= bound,
            Self::Between(low, high) => value >= low && value <= high,
            Self::Unknown => true,
            Self::Increased => before().is_some_and(|before| value > before),
            Self::Decreased => before().is_some_and(|before| value < before),
            // Compared as bytes so that an untouched NaN counts as unchanged.
            Self::Changed => previous.is_some_and(|before| before != current),
            Self::Unchanged => previous.is_some_and(|before| before == current),
        }
    }

    fn find(
        &self,
        current: &[u8],
        previous: Option<&[u8]>,
        offsets: Offsets,
        found: &mut Vec<usize>,
    ) {
        let condition = *self;
        for offset in (offsets.first..offsets.limit).step_by(offsets.step) {
            let range = offset..offset + T::WIDTH;
            let Some(value) = current.get(range.clone()) else {
                break;
            };
            if condition.test(value, previous.map(|data| &data[range])) {
                found.push(offset);
            }
        }
    }
}

enum ByteCondition {
    Pattern(Pattern),
    Changed(usize),
    Unchanged(usize),
}

impl Matcher for ByteCondition {
    fn width(&self) -> usize {
        match self {
            Self::Pattern(pattern) => pattern.len(),
            Self::Changed(width) | Self::Unchanged(width) => *width,
        }
    }

    fn test(&self, current: &[u8], previous: Option<&[u8]>) -> bool {
        match self {
            Self::Pattern(pattern) => pattern.matches(current),
            Self::Changed(_) => previous.is_some_and(|before| before != current),
            Self::Unchanged(_) => previous.is_some_and(|before| before == current),
        }
    }

    fn find(
        &self,
        current: &[u8],
        previous: Option<&[u8]>,
        offsets: Offsets,
        found: &mut Vec<usize>,
    ) {
        let Offsets { first, limit, step } = offsets;
        if let Self::Pattern(pattern) = self {
            pattern.find_in(current, |offset| {
                if offset < limit && offset >= first && (offset - first).is_multiple_of(step) {
                    found.push(offset);
                }
            });
            return;
        }
        let width = self.width();
        found.extend(
            (first..limit)
                .step_by(step)
                .take_while(|offset| offset + width <= current.len())
                .filter(|offset| {
                    let range = *offset..offset + width;
                    self.test(&current[range.clone()], previous.map(|data| &data[range]))
                }),
        );
    }
}

/// Compiles a comparison for values of type `data_type`.
///
/// `width` is the value size established by an earlier scan, if there was one.
pub(crate) fn compile(
    data_type: MemoryDataType,
    comparison: &Comparison,
    width: Option<usize>,
) -> Result<Box<dyn Matcher>> {
    match data_type {
        MemoryDataType::I8 => scalar::<i8>(data_type, comparison),
        MemoryDataType::U8 => scalar::<u8>(data_type, comparison),
        MemoryDataType::I16 => scalar::<i16>(data_type, comparison),
        MemoryDataType::U16 => scalar::<u16>(data_type, comparison),
        MemoryDataType::I32 => scalar::<i32>(data_type, comparison),
        MemoryDataType::U32 => scalar::<u32>(data_type, comparison),
        MemoryDataType::I64 => scalar::<i64>(data_type, comparison),
        MemoryDataType::U64 => scalar::<u64>(data_type, comparison),
        MemoryDataType::F32 => scalar::<f32>(data_type, comparison),
        MemoryDataType::F64 => scalar::<f64>(data_type, comparison),
        MemoryDataType::Bytes => bytes(comparison, width),
    }
}

fn scalar<T: Scalar>(
    data_type: MemoryDataType,
    comparison: &Comparison,
) -> Result<Box<dyn Matcher>> {
    let load = |value: &Value| {
        T::from_value(value).ok_or_else(|| {
            Error::InvalidInput(format!(
                "cannot compare {data_type} with a value of type {}",
                value.data_type()
            ))
        })
    };
    Ok(Box::new(match comparison {
        Comparison::Exact(value) => Condition::Exact(load(value)?),
        Comparison::Matches(_) => {
            return Err(Error::InvalidInput(format!(
                "a byte pattern cannot be compared with {data_type}"
            )));
        }
        Comparison::GreaterThan(value) => Condition::GreaterThan(load(value)?),
        Comparison::LessThan(value) => Condition::LessThan(load(value)?),
        Comparison::AtLeast(value) => Condition::AtLeast(load(value)?),
        Comparison::AtMost(value) => Condition::AtMost(load(value)?),
        Comparison::Between(low, high) => {
            let (low, high) = (load(low)?, load(high)?);
            if low > high {
                return Err(Error::InvalidInput(
                    "the lower bound is greater than the upper bound".into(),
                ));
            }
            Condition::Between(low, high)
        }
        Comparison::Unknown => Condition::Unknown,
        Comparison::Increased => Condition::Increased,
        Comparison::Decreased => Condition::Decreased,
        Comparison::Changed => Condition::Changed,
        Comparison::Unchanged => Condition::Unchanged,
    }))
}

fn bytes(comparison: &Comparison, width: Option<usize>) -> Result<Box<dyn Matcher>> {
    let pattern = |pattern: Pattern| {
        if width.is_some_and(|width| width != pattern.len()) {
            return Err(Error::InvalidInput(
                "the bytes must be as many as in the first scan".into(),
            ));
        }
        Ok(ByteCondition::Pattern(pattern))
    };
    Ok(Box::new(match (comparison, width) {
        (Comparison::Exact(Value::Bytes(bytes)), _) => pattern(Pattern::exact(bytes)?)?,
        (Comparison::Matches(expected), _) => pattern(expected.clone())?,
        (Comparison::Changed, Some(width)) => ByteCondition::Changed(width),
        (Comparison::Unchanged, Some(width)) => ByteCondition::Unchanged(width),
        _ => {
            return Err(Error::InvalidInput(format!(
                "`{comparison}` does not work for byte arrays; \
                 use bytes, a pattern, changed or unchanged"
            )));
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_i32(comparison: Comparison, current: i32, previous: Option<i32>) -> bool {
        let previous = previous.map(i32::to_ne_bytes);
        compile(MemoryDataType::I32, &comparison, None)
            .unwrap()
            .test(
                &current.to_ne_bytes(),
                previous.as_ref().map(|bytes| bytes.as_slice()),
            )
    }

    #[test]
    fn value_conditions() {
        let five = || Value::I32(5);
        assert!(test_i32(Comparison::Exact(five()), 5, None));
        assert!(!test_i32(Comparison::Exact(five()), 6, None));
        assert!(test_i32(Comparison::GreaterThan(five()), 6, None));
        assert!(!test_i32(Comparison::GreaterThan(five()), 5, None));
        assert!(test_i32(Comparison::LessThan(five()), -5, None));
        assert!(!test_i32(Comparison::LessThan(five()), 5, None));
        assert!(test_i32(Comparison::AtLeast(five()), 5, None));
        assert!(test_i32(Comparison::AtMost(five()), 5, None));
        let between = Comparison::Between(Value::I32(-1), Value::I32(1));
        assert!(test_i32(between.clone(), -1, None));
        assert!(test_i32(between.clone(), 1, None));
        assert!(!test_i32(between, 2, None));
    }

    #[test]
    fn relative_conditions() {
        assert!(test_i32(Comparison::Increased, 1, Some(-1)));
        assert!(!test_i32(Comparison::Increased, 1, Some(1)));
        assert!(test_i32(Comparison::Decreased, -2, Some(-1)));
        assert!(test_i32(Comparison::Changed, 2, Some(1)));
        assert!(test_i32(Comparison::Unchanged, 2, Some(2)));
        assert!(!test_i32(Comparison::Unchanged, 2, None));
    }

    #[test]
    fn floating_point_special_values() {
        let test = |comparison, current: f32, previous: f32| {
            compile(MemoryDataType::F32, &comparison, None)
                .unwrap()
                .test(&current.to_ne_bytes(), Some(&previous.to_ne_bytes()))
        };
        let nan = f32::NAN;
        assert!(test(Comparison::Unchanged, nan, nan));
        assert!(!test(Comparison::Changed, nan, nan));
        assert!(!test(Comparison::Increased, nan, 1.0));
        assert!(!test(Comparison::Exact(Value::F32(nan)), nan, nan));
        // The two zeros are equal as numbers but differ as bytes.
        assert!(test(Comparison::Exact(Value::F32(0.0)), -0.0, 0.0));
        assert!(test(Comparison::Changed, -0.0, 0.0));
    }

    #[test]
    fn conditions_are_parsed_and_printed() {
        let five = || Value::I32(5);
        for (text, expected) in [
            ("5", Comparison::Exact(five())),
            ("==5", Comparison::Exact(five())),
            ("> 5", Comparison::GreaterThan(five())),
            (">=5", Comparison::AtLeast(five())),
            ("< 5", Comparison::LessThan(five())),
            ("<= 0x5", Comparison::AtMost(five())),
            ("-5..5", Comparison::Between(Value::I32(-5), five())),
            ("Unknown", Comparison::Unknown),
            ("unchanged", Comparison::Unchanged),
        ] {
            let parsed = Comparison::parse(MemoryDataType::I32, text).unwrap();
            assert_eq!(parsed, expected, "{text}");
            let printed = parsed.to_string();
            let again = Comparison::parse(MemoryDataType::I32, &printed).unwrap();
            assert_eq!(again, expected, "{printed}");
        }
        for text in ["", ">", "5..", "=> 5", "1.5", "bigger"] {
            let parsed = Comparison::parse(MemoryDataType::I32, text);
            assert!(parsed.is_err(), "{text:?}");
        }
        assert_eq!(
            Comparison::parse(MemoryDataType::F32, "1.5..2.5").unwrap(),
            Comparison::Between(Value::F32(1.5), Value::F32(2.5))
        );
        assert_eq!(
            Comparison::parse(MemoryDataType::Bytes, "01 ?? 03").unwrap(),
            Comparison::Matches("01??03".parse().unwrap())
        );
    }

    #[test]
    fn invalid_combinations_are_rejected() {
        let compile = |data_type, comparison, width| compile(data_type, &comparison, width);
        let pattern = || Comparison::Matches("01 ?? 03".parse().unwrap());
        for (data_type, comparison, width) in [
            (MemoryDataType::I32, Comparison::Exact(Value::U8(1)), None),
            (
                MemoryDataType::I32,
                Comparison::Between(Value::I32(2), Value::I32(1)),
                None,
            ),
            (MemoryDataType::I32, pattern(), None),
            (MemoryDataType::Bytes, Comparison::Unknown, None),
            (MemoryDataType::Bytes, Comparison::Changed, None),
            (MemoryDataType::Bytes, Comparison::Increased, Some(2)),
            (MemoryDataType::Bytes, pattern(), Some(2)),
        ] {
            assert!(
                compile(data_type, comparison.clone(), width).is_err(),
                "{data_type} accepted {comparison}"
            );
        }
        assert!(compile(MemoryDataType::Bytes, pattern(), Some(3)).is_ok());
    }
}
