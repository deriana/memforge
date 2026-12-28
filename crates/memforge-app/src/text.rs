//! Text as the user reads and writes it.

use memforge_core::{AddressRange, Error, MemoryAddress, MemoryRegion, Result};

/// Replaces characters that could change what the terminal shows.
///
/// Process names, paths and texts in snapshot files are chosen by others. They
/// must not be able to send escape sequences or reverse the reading direction.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|character| {
            let reorders = matches!(character,
                '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            let breaks = matches!(character, '\u{2028}' | '\u{2029}');
            if character.is_control() || reorders || breaks {
                char::REPLACEMENT_CHARACTER
            } else {
                character
            }
        })
        .collect()
}

/// The permissions of a region, followed by what else touching it does.
pub fn format_protection(region: &MemoryRegion) -> String {
    let mut text = region.permissions.to_string();
    if region.guarded {
        text += " guard";
    }
    if region.copy_on_write == Some(true) {
        text += " cow";
    }
    text
}

/// A size in the largest unit that keeps it at 1 or more.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    // 1023.95 would be shown as 1024.0.
    while value >= 1023.95 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// Parses a size such as `4096`, `64K` or `1.5GiB`.
pub fn parse_size(text: &str) -> Result<u64> {
    let invalid = || {
        Error::InvalidInput(format!(
            "`{text}` is not a size; use bytes or a unit such as 64K, 16M or 1G"
        ))
    };
    let lower = text.trim().to_ascii_lowercase();
    let number = lower.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let factor: u64 = match lower[number.len()..].trim() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => 1 << 10,
        "m" | "mb" | "mib" => 1 << 20,
        "g" | "gb" | "gib" => 1 << 30,
        _ => return Err(invalid()),
    };
    let number = number.trim();
    if let Ok(whole) = number.parse::<u64>() {
        return whole.checked_mul(factor).ok_or_else(invalid);
    }
    let value: f64 = number.parse().map_err(|_| invalid())?;
    let bytes = value * factor as f64;
    if !(0.0..9e18).contains(&bytes) {
        return Err(invalid());
    }
    Ok(bytes as u64)
}

/// Parses `START..END`, where the end is not included, or `START+SIZE`.
pub fn parse_range(text: &str) -> Result<AddressRange> {
    let invalid = || {
        Error::InvalidInput(format!(
            "`{text}` is not an address range; use START..END or START+SIZE"
        ))
    };
    if let Some((start, end)) = text.split_once("..") {
        let start: MemoryAddress = start.trim().parse()?;
        let end: MemoryAddress = end.trim().parse()?;
        return AddressRange::new(start, end.offset_from(start).ok_or_else(invalid)?);
    }
    let (start, size) = text.split_once('+').ok_or_else(invalid)?;
    let size = size.trim();
    // Sizes are often copied as hexadecimal numbers.
    let size = match size.parse::<MemoryAddress>() {
        Ok(number) => number.get(),
        Err(_) => parse_size(size)?,
    };
    AddressRange::new(start.trim().parse()?, size)
}

/// Formats seconds since 1970 as a date and time in UTC.
pub fn format_timestamp(seconds: u64) -> String {
    let days = seconds / 86_400;
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    // Counting years from March puts the leap day at the end. An era is the
    // 400 years after which the calendar repeats.
    let shifted = days + 719_468;
    let (era, day_of_era) = (shifted / 146_097, shifted % 146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// Up to 16 bytes as numbers and as text, with `?` for the unreadable ones.
pub fn hex_line(address: MemoryAddress, bytes: &[Option<u8>]) -> String {
    let (mut numbers, mut text) = (String::new(), String::new());
    for byte in bytes {
        match byte {
            Some(byte) => {
                numbers += &format!("{byte:02x} ");
                let visible = byte.is_ascii_graphic() || *byte == b' ';
                text.push(if visible { char::from(*byte) } else { '.' });
            }
            None => {
                numbers += "?? ";
                text.push('?');
            }
        }
    }
    // 80 columns with an address of 48 bits.
    format!("{address}  {numbers:<48}{text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_bytes_are_marked() {
        let line = hex_line(MemoryAddress::new(0x10), &[Some(b'A'), Some(0), None]);
        assert_eq!(line, format!("0x000000000010  {:<48}A.?", "41 00 ?? "));
    }

    #[test]
    fn dangerous_characters_are_replaced() {
        assert_eq!(
            printable("a\u{1b}[31m\n\u{202e}\u{61c}\u{2028}b é"),
            "a\u{fffd}[31m\u{fffd}\u{fffd}\u{fffd}\u{fffd}b é"
        );
    }

    #[test]
    fn sizes() {
        for (bytes, text) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1536, "1.5 KiB"),
            ((1 << 20) - 1, "1.0 MiB"),
            (u64::MAX, "16.0 EiB"),
        ] {
            assert_eq!(format_size(bytes), text);
        }
        for (text, bytes) in [
            ("4096", 4096),
            ("64K", 65_536),
            ("1.5 GiB", 3 << 29),
            ("2mb", 2 << 20),
        ] {
            assert_eq!(parse_size(text).unwrap(), bytes);
        }
        for text in ["", "K", "-1", "1X", "nan", "inf", "99999999999G"] {
            assert!(parse_size(text).is_err(), "{text}");
        }
    }

    #[test]
    fn ranges() {
        let expected = AddressRange::new(MemoryAddress::new(0x1000), 0x100).unwrap();
        for text in ["0x1000..0x1100", "0x1000+0x100", "4096 + 256"] {
            assert_eq!(parse_range(text).unwrap(), expected);
        }
        assert_eq!(parse_range("0+1K").unwrap().size(), 1024);
        for text in [
            "0x1000",
            "2..1",
            "1..1",
            "1+0",
            "0xffffffffffffffff+2",
            "a..b",
        ] {
            assert!(parse_range(text).is_err(), "{text}");
        }
    }

    #[test]
    fn timestamps() {
        for (seconds, text) in [
            (0, "1970-01-01 00:00:00 UTC"),
            (951_782_400, "2000-02-29 00:00:00 UTC"),
            (1_709_251_199, "2024-02-29 23:59:59 UTC"),
            (4_107_542_400, "2100-03-01 00:00:00 UTC"),
        ] {
            assert_eq!(format_timestamp(seconds), text);
        }
        // Damaged files can hold anything.
        format_timestamp(u64::MAX);
    }
}
