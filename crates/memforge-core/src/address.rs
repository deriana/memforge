//! Addresses and address ranges in a target process.
//!
//! These describe memory in *another* process, which may use narrower pointers
//! than MemForge itself. They are therefore plain numbers, never pointers, and
//! all arithmetic on them is checked.

use std::fmt;
use std::str::FromStr;

use crate::error::{Error, Result};

/// Size of a pointer in the target process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerWidth {
    Bits32,
    Bits64,
}

impl PointerWidth {
    pub const fn bytes(self) -> usize {
        match self {
            Self::Bits32 => 4,
            Self::Bits64 => 8,
        }
    }

    /// The highest address a pointer of this width can hold.
    pub const fn max_address(self) -> MemoryAddress {
        match self {
            Self::Bits32 => MemoryAddress(u32::MAX as u64),
            Self::Bits64 => MemoryAddress(u64::MAX),
        }
    }
}

/// An address in the target process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct MemoryAddress(u64);

impl MemoryAddress {
    pub const fn new(address: u64) -> Self {
        Self(address)
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub fn checked_add(self, bytes: u64) -> Option<Self> {
        self.0.checked_add(bytes).map(Self)
    }

    /// Distance from `base` up to this address, or `None` if `base` is higher.
    pub fn offset_from(self, base: Self) -> Option<u64> {
        self.0.checked_sub(base.0)
    }

    pub fn is_aligned_to(self, alignment: u64) -> bool {
        alignment != 0 && self.0.is_multiple_of(alignment)
    }

    /// The nearest address at or above this one divisible by `alignment`.
    /// `None` if there is none or `alignment` is zero.
    pub fn align_up(self, alignment: u64) -> Option<Self> {
        self.0.checked_next_multiple_of(alignment).map(Self)
    }

    /// Whether a pointer of the given width can hold this address.
    pub fn fits(self, width: PointerWidth) -> bool {
        self <= width.max_address()
    }
}

impl fmt::Display for MemoryAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#014x}", self.0)
    }
}

impl FromStr for MemoryAddress {
    type Err = Error;

    /// Parses hexadecimal with a `0x` prefix, or decimal without one.
    fn from_str(text: &str) -> Result<Self> {
        let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
        let (digits, radix) = digits.map_or((text, 10), |hex| (hex, 16));
        // `from_str_radix` would also accept a leading plus sign.
        if digits.starts_with('+') {
            return Err(invalid_address(text));
        }
        u64::from_str_radix(digits, radix)
            .map(Self)
            .map_err(|_| invalid_address(text))
    }
}

fn invalid_address(text: &str) -> Error {
    Error::InvalidInput(format!(
        "`{text}` is not an address; use decimal or 0x-prefixed hexadecimal"
    ))
}

/// A non-empty half-open range of addresses.
///
/// Construction fails if the range would leave the address space, so a value
/// of this type is always safe to iterate over and subtract within.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AddressRange {
    start: MemoryAddress,
    end: MemoryAddress,
}

impl AddressRange {
    pub fn new(start: MemoryAddress, size: u64) -> Result<Self> {
        if size == 0 {
            return Err(Error::InvalidInput(format!(
                "the address range at {start} is empty"
            )));
        }
        let end = start.checked_add(size).ok_or_else(|| {
            Error::InvalidInput(format!(
                "{size} bytes at {start} exceed the 64-bit address space"
            ))
        })?;
        Ok(Self { start, end })
    }

    pub const fn start(self) -> MemoryAddress {
        self.start
    }

    /// First address past the range.
    pub const fn end(self) -> MemoryAddress {
        self.end
    }

    /// Length in bytes, which is never zero.
    pub const fn size(self) -> u64 {
        self.end.0 - self.start.0
    }

    pub fn contains(self, address: MemoryAddress) -> bool {
        self.start <= address && address < self.end
    }

    pub fn contains_range(self, other: Self) -> bool {
        self.start <= other.start && other.end <= self.end
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let start = self.start.max(other.start);
        let end = self.end.min(other.end);
        (start < end).then_some(Self { start, end })
    }

    /// Whether every address in the range fits a pointer of the given width.
    pub fn fits(self, width: PointerWidth) -> bool {
        MemoryAddress(self.end.0 - 1).fits(width)
    }
}

impl fmt::Display for AddressRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}", self.start, self.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(start: u64, size: u64) -> AddressRange {
        AddressRange::new(MemoryAddress::new(start), size).unwrap()
    }

    #[test]
    fn arithmetic_reports_overflow() {
        let top = MemoryAddress::new(u64::MAX);
        assert_eq!(top.checked_add(1), None);
        assert_eq!(top.checked_add(0), Some(top));
        assert_eq!(top.align_up(0x1000), None);
        assert_eq!(MemoryAddress::new(1).offset_from(top), None);
        assert_eq!(top.offset_from(MemoryAddress::new(u64::MAX - 5)), Some(5));
    }

    #[test]
    fn alignment() {
        let address = MemoryAddress::new(0x1001);
        assert_eq!(address.align_up(4), Some(MemoryAddress::new(0x1004)));
        assert_eq!(address.align_up(1), Some(address));
        assert_eq!(address.align_up(0), None);
        assert!(!address.is_aligned_to(4));
        assert!(!address.is_aligned_to(0));
        assert!(MemoryAddress::new(0x1004).is_aligned_to(4));
    }

    #[test]
    fn parses_hex_and_decimal() {
        assert_eq!("0x7fFF".parse::<MemoryAddress>().unwrap().get(), 0x7fff);
        assert_eq!("4096".parse::<MemoryAddress>().unwrap().get(), 4096);
        for text in ["", "0x", "7fff", "-1", "+1", "0x+1", "0x10000000000000000"] {
            assert!(text.parse::<MemoryAddress>().is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn displayed_addresses_parse_back() {
        let address = MemoryAddress::new(0x7ff6_1234_5678);
        assert_eq!(address.to_string(), "0x7ff612345678");
        assert_eq!(
            address.to_string().parse::<MemoryAddress>().unwrap(),
            address
        );
        assert_eq!(MemoryAddress::new(0x10).to_string(), "0x000000000010");
    }

    #[test]
    fn invalid_ranges_cannot_be_built() {
        assert!(AddressRange::new(MemoryAddress::new(0x1000), 0).is_err());
        assert!(AddressRange::new(MemoryAddress::new(u64::MAX), 1).is_err());
        assert!(AddressRange::new(MemoryAddress::new(u64::MAX - 1), 1).is_ok());
    }

    #[test]
    fn ranges_are_half_open() {
        let range = range(0x1000, 0x1000);
        assert!(range.contains(MemoryAddress::new(0x1000)));
        assert!(range.contains(MemoryAddress::new(0x1fff)));
        assert!(!range.contains(MemoryAddress::new(0x2000)));
    }

    #[test]
    fn intersection_and_containment() {
        let outer = range(0x1000, 0x1000);
        assert_eq!(
            outer.intersection(range(0x1800, 0x1000)),
            Some(range(0x1800, 0x800))
        );
        assert_eq!(outer.intersection(range(0x2000, 0x10)), None);
        assert!(outer.contains_range(range(0x1ff0, 0x10)));
        assert!(!outer.contains_range(range(0x1ff0, 0x11)));
    }

    #[test]
    fn pointer_width_limits_addresses() {
        assert!(range(0xffff_f000, 0x1000).fits(PointerWidth::Bits32));
        assert!(!range(0xffff_f000, 0x1001).fits(PointerWidth::Bits32));
        assert!(range(0xffff_f000, 0x1001).fits(PointerWidth::Bits64));
        assert!(!MemoryAddress::new(1 << 32).fits(PointerWidth::Bits32));
    }
}
