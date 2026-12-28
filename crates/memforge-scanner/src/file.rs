//! Results of a scan as text, so that a later run can go on with them.
//!
//! ```text
//! memforge scan results 1
//! process 1234 133790211 game.exe
//! type i32
//! scans 3
//! complete yes
//! results 2
//! 0x00007ff61a2b3c40 100
//! 0x00007ff61a2b3c80 100
//! ```
//!
//! The file may be damaged or hostile, so nothing in it is used for an
//! allocation or as an address before it was checked.

use std::io::{BufRead, Read, Write};

use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryDataType, ProcessId, ProcessIdentity, Result, Value,
};

use crate::engine::Collection;
use crate::pattern::Pattern;
use crate::results::Sparse;
use crate::session::ScanSession;

const HEADER: &str = "memforge scan results 1";

/// Most results in a file.
const MAX_RESULTS: u64 = 10_000_000;

/// Most memory for the values of a file.
const MAX_BYTES: usize = 1 << 30;

/// Enough for a value of the longest pattern.
const MAX_LINE: u64 = 64 * 1024;

/// Writes the results of `session` for [`read_results`].
pub fn write_results(session: &ScanSession, out: &mut dyn Write) -> Result<()> {
    let count = session.count();
    if count > MAX_RESULTS {
        return Err(Error::LimitExceeded(format!(
            "{count} results are too many to save, the limit is {MAX_RESULTS}; \
             narrow them down first"
        )));
    }
    let failed = |error| Error::os("write the results", error);
    let process = session.process();
    let start_time = process
        .start_time
        .map_or_else(|| "-".into(), |time| time.to_string());
    // The process chose its name, which must not add lines of its own.
    let name = process.name.replace(char::is_control, "?");
    let data_type = match session.data_type() {
        MemoryDataType::Bytes => format!("bytes {}", session.width()),
        other => other.name().into(),
    };
    let complete = if session.is_truncated() { "no" } else { "yes" };
    write!(
        out,
        "{HEADER}\nprocess {} {start_time} {name}\ntype {data_type}\nscans {}\n\
         complete {complete}\nresults {count}\n",
        process.pid,
        session.stage()
    )
    .map_err(failed)?;
    for result in session.results() {
        let address = result.address;
        match result.value {
            // The usual text of these does not tell them apart.
            Value::F32(value) if value.is_nan() => {
                writeln!(out, "{address} nan {:#x}", value.to_bits())
            }
            Value::F64(value) if value.is_nan() => {
                writeln!(out, "{address} nan {:#x}", value.to_bits())
            }
            value => writeln!(out, "{address} {value}"),
        }
        .map_err(failed)?;
    }
    Ok(())
}

/// Reads what [`write_results`] has written.
///
/// The results belong to one run of a process. Use
/// [`ScanSession::check_process`] to find out whether it is still the same.
pub fn read_results(input: impl BufRead) -> Result<ScanSession> {
    let mut lines = Lines {
        input,
        line: Vec::new(),
    };
    if lines.next()? != HEADER {
        return Err(invalid("it is not a list of scan results"));
    }
    let process = process(lines.field("process")?)?;
    let (data_type, width) = data_type(lines.field("type")?)?;
    let stage = number(lines.field("scans")?)?;
    let truncated = match lines.field("complete")? {
        "yes" => false,
        "no" => true,
        _ => return Err(invalid("it does not say whether the results are complete")),
    };
    let count: u64 = number(lines.field("results")?)?;
    if count > MAX_RESULTS || count.saturating_mul(width as u64) > MAX_BYTES as u64 {
        return Err(Error::LimitExceeded("the file has too many results".into()));
    }
    let mut results = Sparse::new(width);
    let mut end = 0;
    for _ in 0..count {
        let line = lines.next()?;
        let (address, text) = line
            .split_once(' ')
            .ok_or_else(|| invalid("a result has no value"))?;
        let address: MemoryAddress = address
            .parse()
            .map_err(|_| invalid("a result has no valid address"))?;
        let value = value(data_type, text)?;
        if value.len() != width {
            return Err(invalid("a value has the wrong size"));
        }
        if AddressRange::new(address, width as u64).is_err() {
            return Err(invalid("a result is outside the address space"));
        }
        if results.count() > 0 && address.get() <= end {
            return Err(invalid("the results are not in order"));
        }
        end = address.get();
        results.push(address, &value);
    }
    if !lines.is_at_end()? {
        return Err(invalid("it has more results than it says"));
    }
    Ok(ScanSession::from_parts(
        process, data_type, stage, truncated, results,
    ))
}

fn invalid(reason: &str) -> Error {
    Error::InvalidFile(reason.into())
}

fn number<T: std::str::FromStr>(text: &str) -> Result<T> {
    text.parse()
        .map_err(|_| invalid("it has something else where a number should be"))
}

fn process(text: &str) -> Result<ProcessIdentity> {
    let mut parts = text.splitn(3, ' ');
    let mut part = || {
        parts
            .next()
            .ok_or_else(|| invalid("the process is incomplete"))
    };
    let pid = ProcessId::new(number(part()?)?);
    let start_time = match part()? {
        "-" => None,
        time => Some(number(time)?),
    };
    Ok(ProcessIdentity {
        pid,
        name: part()?.into(),
        start_time,
    })
}

/// The type and the size of its values.
fn data_type(text: &str) -> Result<(MemoryDataType, usize)> {
    if let Some(width) = text.strip_prefix("bytes ") {
        let width = number(width)?;
        if width == 0 || width > Pattern::MAX_LEN {
            return Err(invalid("the byte arrays have an impossible size"));
        }
        return Ok((MemoryDataType::Bytes, width));
    }
    let data_type: MemoryDataType = text.parse().map_err(|_| invalid("the type is unknown"))?;
    let width = data_type
        .width()
        .ok_or_else(|| invalid("the size of the byte arrays is missing"))?;
    Ok((data_type, width))
}

fn value(data_type: MemoryDataType, text: &str) -> Result<Vec<u8>> {
    let wrong = || invalid("a result has no valid value");
    let bytes = match (data_type, text.strip_prefix("nan 0x")) {
        (MemoryDataType::F32, Some(bits)) => {
            let bits = u32::from_str_radix(bits, 16).map_err(|_| wrong())?;
            bits.to_ne_bytes().to_vec()
        }
        (MemoryDataType::F64, Some(bits)) => {
            let bits = u64::from_str_radix(bits, 16).map_err(|_| wrong())?;
            bits.to_ne_bytes().to_vec()
        }
        _ => Value::parse(data_type, text)
            .map_err(|_| wrong())?
            .to_bytes(),
    };
    Ok(bytes)
}

struct Lines<R> {
    input: R,
    line: Vec<u8>,
}

impl<R: BufRead> Lines<R> {
    /// The next line. The end of the file is an error.
    fn next(&mut self) -> Result<&str> {
        self.line.clear();
        // A file without line ends must not fill the memory.
        (&mut self.input)
            .take(MAX_LINE)
            .read_until(b'\n', &mut self.line)
            .map_err(|error| Error::os("read the results", error))?;
        let line = self
            .line
            .strip_suffix(b"\n")
            .ok_or_else(|| invalid("it ends too early or has a line that is too long"))?;
        // An editor on Windows may have changed the line ends.
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        std::str::from_utf8(line).map_err(|_| invalid("it is not a text file"))
    }

    fn field(&mut self, name: &str) -> Result<&str> {
        self.next()?
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix(' '))
            .ok_or_else(|| Error::InvalidFile(format!("the line `{name}` is missing")))
    }

    fn is_at_end(&mut self) -> Result<bool> {
        self.input
            .fill_buf()
            .map(<[u8]>::is_empty)
            .map_err(|error| Error::os("read the results", error))
    }
}
