//! Typed values as they appear in memory.
//!
//! Multi-byte values use the byte order of the machine MemForge runs on,
//! which is also the byte order of every process it can attach to.

use std::fmt;
use std::str::FromStr;

use crate::address::PointerWidth;
use crate::error::{Error, Result};
use crate::process::ProcessInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryDataType {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
    Bytes,
}

impl MemoryDataType {
    pub const ALL: [Self; 11] = [
        Self::I8,
        Self::U8,
        Self::I16,
        Self::U16,
        Self::I32,
        Self::U32,
        Self::I64,
        Self::U64,
        Self::F32,
        Self::F64,
        Self::Bytes,
    ];

    /// Size in bytes, or `None` for byte arrays, whose length varies.
    pub const fn width(self) -> Option<usize> {
        match self {
            Self::I8 | Self::U8 => Some(1),
            Self::I16 | Self::U16 => Some(2),
            Self::I32 | Self::U32 | Self::F32 => Some(4),
            Self::I64 | Self::U64 | Self::F64 => Some(8),
            Self::Bytes => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::I8 => "i8",
            Self::U8 => "u8",
            Self::I16 => "i16",
            Self::U16 => "u16",
            Self::I32 => "i32",
            Self::U32 => "u32",
            Self::I64 => "i64",
            Self::U64 => "u64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Bytes => "bytes",
        }
    }
}

impl fmt::Display for MemoryDataType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.name())
    }
}

impl FromStr for MemoryDataType {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        Ok(match text.to_ascii_lowercase().as_str() {
            "i8" | "int8" => Self::I8,
            "u8" | "uint8" => Self::U8,
            "i16" | "int16" => Self::I16,
            "u16" | "uint16" => Self::U16,
            "i32" | "int32" => Self::I32,
            "u32" | "uint32" => Self::U32,
            "i64" | "int64" => Self::I64,
            "u64" | "uint64" => Self::U64,
            "f32" | "float32" => Self::F32,
            "f64" | "float64" => Self::F64,
            "bytes" => Self::Bytes,
            _ => {
                let known = Self::ALL.map(Self::name).join(", ");
                return Err(Error::InvalidInput(format!(
                    "unknown data type `{text}`, expected one of {known}"
                )));
            }
        })
    }
}

/// A type as a user names it, which may depend on the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeName {
    Fixed(MemoryDataType),
    /// An unsigned integer as large as a pointer of the process.
    PointerSized,
}

impl TypeName {
    /// The type that is meant for values of `process`.
    pub fn resolve(self, process: &ProcessInfo) -> Result<MemoryDataType> {
        match self {
            Self::Fixed(data_type) => Ok(data_type),
            Self::PointerSized => Ok(match process.pointer_width()? {
                PointerWidth::Bits32 => MemoryDataType::U32,
                PointerWidth::Bits64 => MemoryDataType::U64,
            }),
        }
    }
}

impl FromStr for TypeName {
    type Err = Error;

    /// `ptr`, or the name of a [`MemoryDataType`].
    fn from_str(text: &str) -> Result<Self> {
        if text.eq_ignore_ascii_case("ptr") {
            return Ok(Self::PointerSized);
        }
        text.parse().map(Self::Fixed)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    I8(i8),
    U8(u8),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F32(f32),
    F64(f64),
    Bytes(Vec<u8>),
}

impl Value {
    /// Parses user input. Integers may be decimal or `0x` hexadecimal, and
    /// byte arrays are pairs of hexadecimal digits such as `48 8B 05`.
    pub fn parse(data_type: MemoryDataType, text: &str) -> Result<Self> {
        let text = text.trim();
        Ok(match data_type {
            MemoryDataType::I8 => Self::I8(parse_int(data_type, text)?),
            MemoryDataType::U8 => Self::U8(parse_int(data_type, text)?),
            MemoryDataType::I16 => Self::I16(parse_int(data_type, text)?),
            MemoryDataType::U16 => Self::U16(parse_int(data_type, text)?),
            MemoryDataType::I32 => Self::I32(parse_int(data_type, text)?),
            MemoryDataType::U32 => Self::U32(parse_int(data_type, text)?),
            MemoryDataType::I64 => Self::I64(parse_int(data_type, text)?),
            MemoryDataType::U64 => Self::U64(parse_int(data_type, text)?),
            MemoryDataType::F32 => Self::F32(parse_float(data_type, text)?),
            MemoryDataType::F64 => Self::F64(parse_float(data_type, text)?),
            MemoryDataType::Bytes => Self::Bytes(parse_bytes(text)?),
        })
    }

    /// Reads a value from the start of `data`, or `None` if it is too short.
    /// For byte arrays the whole slice is the value.
    pub fn decode(data_type: MemoryDataType, data: &[u8]) -> Option<Self> {
        Some(match data_type {
            MemoryDataType::I8 => Self::I8(i8::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::U8 => Self::U8(u8::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::I16 => Self::I16(i16::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::U16 => Self::U16(u16::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::I32 => Self::I32(i32::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::U32 => Self::U32(u32::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::I64 => Self::I64(i64::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::U64 => Self::U64(u64::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::F32 => Self::F32(f32::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::F64 => Self::F64(f64::from_ne_bytes(*data.first_chunk()?)),
            MemoryDataType::Bytes => Self::Bytes(data.to_vec()),
        })
    }

    /// The value as it is stored in memory.
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::I8(value) => value.to_ne_bytes().to_vec(),
            Self::U8(value) => value.to_ne_bytes().to_vec(),
            Self::I16(value) => value.to_ne_bytes().to_vec(),
            Self::U16(value) => value.to_ne_bytes().to_vec(),
            Self::I32(value) => value.to_ne_bytes().to_vec(),
            Self::U32(value) => value.to_ne_bytes().to_vec(),
            Self::I64(value) => value.to_ne_bytes().to_vec(),
            Self::U64(value) => value.to_ne_bytes().to_vec(),
            Self::F32(value) => value.to_ne_bytes().to_vec(),
            Self::F64(value) => value.to_ne_bytes().to_vec(),
            Self::Bytes(bytes) => bytes.clone(),
        }
    }

    pub fn data_type(&self) -> MemoryDataType {
        match self {
            Self::I8(_) => MemoryDataType::I8,
            Self::U8(_) => MemoryDataType::U8,
            Self::I16(_) => MemoryDataType::I16,
            Self::U16(_) => MemoryDataType::U16,
            Self::I32(_) => MemoryDataType::I32,
            Self::U32(_) => MemoryDataType::U32,
            Self::I64(_) => MemoryDataType::I64,
            Self::U64(_) => MemoryDataType::U64,
            Self::F32(_) => MemoryDataType::F32,
            Self::F64(_) => MemoryDataType::F64,
            Self::Bytes(_) => MemoryDataType::Bytes,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::I8(value) => value.fmt(f),
            Self::U8(value) => value.fmt(f),
            Self::I16(value) => value.fmt(f),
            Self::U16(value) => value.fmt(f),
            Self::I32(value) => value.fmt(f),
            Self::U32(value) => value.fmt(f),
            Self::I64(value) => value.fmt(f),
            Self::U64(value) => value.fmt(f),
            Self::F32(value) => value.fmt(f),
            Self::F64(value) => value.fmt(f),
            Self::Bytes(bytes) => {
                let pairs: Vec<String> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
                f.pad(&pairs.join(" "))
            }
        }
    }
}

fn parse_int<T: TryFrom<i128>>(data_type: MemoryDataType, text: &str) -> Result<T> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let hex = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"));
    let (digits, radix) = hex.map_or((digits, 10), |hex| (hex, 16));
    // The standard parser would accept a sign here, as in `--1` or `0x+1`.
    let magnitude = digits
        .starts_with(|first: char| first.is_ascii_hexdigit())
        .then(|| u64::from_str_radix(digits, radix).ok())
        .flatten()
        .ok_or_else(|| Error::InvalidInput(format!("`{text}` is not a valid {data_type}")))?;
    let value = i128::from(magnitude) * if negative { -1 } else { 1 };
    T::try_from(value)
        .map_err(|_| Error::InvalidInput(format!("`{text}` does not fit in {data_type}")))
}

fn parse_float<T: FromStr>(data_type: MemoryDataType, text: &str) -> Result<T> {
    text.parse()
        .map_err(|_| Error::InvalidInput(format!("`{text}` is not a valid {data_type}")))
}

fn parse_bytes(text: &str) -> Result<Vec<u8>> {
    let digits: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes: Option<Vec<u8>> = digits
        .chunks(2)
        .map(|pair| match pair {
            [high, low] => u8::try_from(high.to_digit(16)? * 16 + low.to_digit(16)?).ok(),
            _ => None,
        })
        .collect();
    bytes.filter(|bytes| !bytes.is_empty()).ok_or_else(|| {
        Error::InvalidInput(format!(
            "`{text}` is not a byte array; use two hexadecimal digits per byte"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_decimal_and_hex_integers() {
        let parse = |data_type, text| Value::parse(data_type, text).unwrap();
        assert_eq!(parse(MemoryDataType::I32, " -12 "), Value::I32(-12));
        assert_eq!(parse(MemoryDataType::U16, "0xFFff"), Value::U16(0xffff));
        assert_eq!(
            parse(MemoryDataType::U64, "18446744073709551615"),
            Value::U64(u64::MAX)
        );
        assert_eq!(
            parse(MemoryDataType::I64, "-9223372036854775808"),
            Value::I64(i64::MIN)
        );
    }

    #[test]
    fn parses_byte_arrays() {
        let expected = Value::Bytes(vec![0x48, 0x8b, 0x05]);
        for text in ["48 8b 05", "488B05"] {
            assert_eq!(Value::parse(MemoryDataType::Bytes, text).unwrap(), expected);
        }
        assert_eq!(expected.to_string(), "48 8B 05");
    }

    #[test]
    fn rejects_out_of_range_and_malformed_input() {
        for (data_type, text) in [
            (MemoryDataType::U8, "256"),
            (MemoryDataType::U8, "-1"),
            (MemoryDataType::I8, "128"),
            (MemoryDataType::I32, "1.5"),
            (MemoryDataType::I32, "ff"),
            (MemoryDataType::I32, ""),
            (MemoryDataType::I32, "--1"),
            (MemoryDataType::I32, "0x+1"),
            (MemoryDataType::F32, "abc"),
            (MemoryDataType::Bytes, ""),
            (MemoryDataType::Bytes, "488"),
            (MemoryDataType::Bytes, "4é"),
        ] {
            assert!(
                Value::parse(data_type, text).is_err(),
                "{data_type} accepted {text:?}"
            );
        }
    }

    #[test]
    fn decodes_native_byte_order() {
        let data = 1234.5f64.to_ne_bytes();
        assert_eq!(
            Value::decode(MemoryDataType::F64, &data),
            Some(Value::F64(1234.5))
        );
        assert_eq!(Value::decode(MemoryDataType::F64, &data[..7]), None);
    }

    #[test]
    fn stored_values_decode_to_themselves() {
        for data_type in MemoryDataType::ALL {
            let value = Value::parse(data_type, "42").unwrap();
            let bytes = value.to_bytes();
            assert_eq!(data_type.width().unwrap_or(1), bytes.len());
            assert_eq!(Value::decode(data_type, &bytes), Some(value));
        }
    }

    #[test]
    fn the_process_decides_on_the_size_of_a_pointer() {
        use crate::process::{ProcessArchitecture, ProcessId};

        let mut process = ProcessInfo::new(ProcessId::new(1), "a");
        let pointer: TypeName = "PTR".parse().unwrap();
        assert!(pointer.resolve(&process).is_err());
        let fixed: TypeName = "f32".parse().unwrap();
        assert_eq!(fixed.resolve(&process).unwrap(), MemoryDataType::F32);
        for (architecture, expected) in [
            (ProcessArchitecture::X86, MemoryDataType::U32),
            (ProcessArchitecture::Arm64, MemoryDataType::U64),
        ] {
            process.architecture = Some(architecture);
            assert_eq!(pointer.resolve(&process).unwrap(), expected);
        }
        assert!("pointer to something".parse::<TypeName>().is_err());
    }

    #[test]
    fn type_names_parse_back() {
        for data_type in MemoryDataType::ALL {
            assert_eq!(
                data_type.name().parse::<MemoryDataType>().unwrap(),
                data_type
            );
        }
        assert_eq!(
            "Float32".parse::<MemoryDataType>().unwrap(),
            MemoryDataType::F32
        );
        assert!("string".parse::<MemoryDataType>().is_err());
    }
}
