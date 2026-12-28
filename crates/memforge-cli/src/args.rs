//! Command line arguments.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use memforge_app::{parse_location, parse_range, parse_size};
use memforge_core::{
    AddressRange, Error, MemoryAddress, MemoryPermissions, ProcessId, RegionFilter, TypeName,
};
use memforge_pointer::PointerPath;
use memforge_scanner::Pattern;

/// Process memory scanner, inspector and editor.
///
/// Use it only on processes that you own or have permission to examine.
#[derive(Debug, Parser)]
#[command(name = "memforge", version, arg_required_else_help = true)]
pub struct Arguments {
    /// Print JSON for scripts, one document per line
    #[arg(long, global = true)]
    pub json: bool,

    /// Show what happens internally; repeat for more detail
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show what MemForge can do on this system
    Capabilities,
    /// List, inspect and watch processes
    #[command(subcommand)]
    Process(ProcessCommand),
    /// Show or change the memory of a process
    #[command(subcommand)]
    Memory(MemoryCommand),
    /// Search the memory of a process for values or byte patterns
    Scan(ScanArguments),
    /// Find paths of pointers that lead to a value, and follow them later
    #[command(subcommand)]
    Pointer(PointerCommand),
    /// Save memory to a file and compare such files
    #[command(subcommand)]
    Snapshot(SnapshotCommand),
    /// Open the terminal interface
    Tui {
        /// Folder for snapshots [default: the current one]
        #[arg(
            long,
            value_name = "FOLDER",
            default_value = ".",
            hide_default_value = true
        )]
        folder: PathBuf,
    },
    /// Let an AI agent search and change memory through MCP
    ///
    /// The program of the agent starts this command and talks to it over the
    /// standard streams. The agent only reaches the allowed processes.
    Mcp {
        /// Process that the agent may reach, by its full name or its pid; can
        /// be repeated
        #[arg(long, value_name = "NAME|PID", required = true)]
        allow: Vec<String>,
        /// Let the agent change and freeze values without asking you
        #[arg(long)]
        write: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum ProcessCommand {
    /// List running processes
    List {
        /// Only processes whose name or path contains TEXT, or whose pid is TEXT
        #[arg(long, value_name = "TEXT")]
        filter: Option<String>,
        /// Only processes whose owner contains TEXT
        #[arg(long, value_name = "TEXT")]
        owner: Option<String>,
    },
    /// Show the details of a process and whether it can be inspected
    Inspect {
        /// Id of the process
        #[arg(value_parser = parse_pid)]
        pid: ProcessId,
    },
    /// Report when a process exits or its memory layout changes
    Watch {
        /// Id of the process
        #[arg(value_parser = parse_pid)]
        pid: ProcessId,
        /// Time between two checks in milliseconds
        #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(10..))]
        interval: u64,
        /// Wait for the program to start again after it exited
        #[arg(long)]
        follow: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum MemoryCommand {
    /// List the memory regions of a process
    Regions {
        /// Id of the process
        #[arg(value_parser = parse_pid)]
        pid: ProcessId,
        #[command(flatten)]
        filter: RegionArguments,
    },
    /// Show memory as hexadecimal numbers
    Read {
        /// Id of the process
        #[arg(value_parser = parse_pid)]
        pid: ProcessId,
        /// Address, or pointer path such as game.exe+0x1a40,0x10
        #[arg(value_parser = parse_location)]
        address: PointerPath,
        /// Number of bytes, at most 1M
        #[arg(long, default_value = "256", value_parser = parse_size)]
        length: u64,
    },
    /// Change a value in memory
    ///
    /// A wrong change can crash the process or damage its data. Only memory
    /// that the process itself may write can be changed.
    Write(WriteArguments),
    /// Keep a value in memory from changing
    ///
    /// Writes the value again whenever the process has changed it, until you
    /// press Ctrl+C or the process exits.
    Freeze(FreezeArguments),
    /// Report when values in memory change
    ///
    /// Shows the values, and each change until you press Ctrl+C or the process
    /// exits. A change that is undone before the next look is not noticed.
    Watch(WatchArguments),
    /// Change how memory may be used
    ///
    /// The protection is restored when you press Ctrl+C, unless --keep is
    /// given. MemForge neither makes memory executable nor program code
    /// writable. Always affects whole pages, and does not work on Linux.
    Protect(ProtectArguments),
}

#[derive(Debug, Args)]
pub struct WriteArguments {
    #[command(flatten)]
    pub target: ValueArguments,
    /// Change it only if it holds this value now
    #[arg(long, value_name = "VALUE", allow_hyphen_values = true)]
    pub expect: Option<String>,
}

#[derive(Debug, Args)]
pub struct FreezeArguments {
    #[command(flatten)]
    pub target: ValueArguments,
    /// Freeze another value as well; can be repeated
    #[arg(long, value_name = "ADDRESS[:TYPE]=VALUE", value_parser = parse_also)]
    pub also: Vec<Also>,
    /// Time between two looks at a value in milliseconds
    #[arg(long, value_name = "MS", default_value_t = 100)]
    pub interval: u64,
}

/// A further value to freeze.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Also {
    pub address: PointerPath,
    pub data_type: Option<TypeName>,
    pub value: String,
}

#[derive(Debug, Args)]
pub struct WatchArguments {
    /// Id of the process
    #[arg(value_parser = parse_pid)]
    pub pid: ProcessId,
    /// What to watch, such as 0x7ff61a2b3c40, 0x7ff61a2b3c40:f32 or
    /// health=0x7ff61a2b3c40
    ///
    /// The address can also be a pointer path, which is followed once at the
    /// beginning.
    #[arg(required = true, value_name = "[NAME=]ADDRESS[:TYPE]", value_parser = parse_place)]
    pub places: Vec<Place>,
    /// Type of the values without one of their own
    #[arg(short = 't', long = "type", value_name = "TYPE", default_value = "i32", value_parser = parse_type)]
    pub data_type: TypeName,
    /// Number of bytes for the type bytes, at most 256
    #[arg(long, value_name = "N", default_value_t = 16)]
    pub length: usize,
    /// Time between two looks at the values in milliseconds
    #[arg(long, value_name = "MS", default_value_t = 250)]
    pub interval: u64,
}

/// A value to watch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub address: PointerPath,
    pub data_type: Option<TypeName>,
}

#[derive(Debug, Args)]
pub struct ProtectArguments {
    /// Id of the process
    #[arg(value_parser = parse_pid)]
    pub pid: ProcessId,
    /// Address, or pointer path such as game.exe+0x1a40,0x10
    #[arg(value_parser = parse_location)]
    pub address: PointerPath,
    /// The new protection, such as r--, rw- or none
    #[arg(value_parser = parse_permissions, allow_hyphen_values = true)]
    pub protection: MemoryPermissions,
    /// Number of bytes, which is rounded up to whole pages
    #[arg(long, default_value = "1", value_parser = parse_size)]
    pub length: u64,
    /// Leave the memory changed and end at once
    #[arg(long)]
    pub keep: bool,
    /// Also make shared memory writable, which other processes or a file may see
    #[arg(long)]
    pub allow_shared: bool,
    /// Do not ask for confirmation
    #[arg(short, long)]
    pub yes: bool,
}

/// A value and the place to write it to.
#[derive(Debug, Args)]
pub struct ValueArguments {
    /// Id of the process
    #[arg(value_parser = parse_pid)]
    pub pid: ProcessId,
    /// Address, or pointer path such as game.exe+0x1a40,0x10
    #[arg(value_parser = parse_location)]
    pub address: PointerPath,
    /// New value; for bytes hexadecimal digits such as "48 8B 05"
    #[arg(allow_hyphen_values = true)]
    pub value: String,
    /// i8, u8, i16, u16, i32, u32, i64, u64, f32, f64, ptr (an integer as large
    /// as a pointer of the process) or bytes
    #[arg(short = 't', long = "type", value_name = "TYPE", default_value = "i32", value_parser = parse_type)]
    pub data_type: TypeName,
    /// Also change shared memory, which other processes or a file may see
    #[arg(long)]
    pub allow_shared: bool,
    /// Do not ask for confirmation
    #[arg(short, long)]
    pub yes: bool,
}

#[derive(Debug, Args)]
#[command(after_help = "\
Conditions:
  100, = 100      equal                 unknown      keep everything
  > 5, >= 5       greater               increased    greater than before
  < 5, <= 5       less                  decreased    less than before
  1..10           both ends included    changed, unchanged
  100 +- 0.5      with a tolerance      increased by 5, decreased by 5 +- 0.5

Byte arrays (--type bytes) take a pattern such as \"48 8B ?? 0?\".

With --interactive, further conditions are read from the standard input, one
per line. `list` shows the results again and `quit` ends the scan.

With --output, the results are saved at the end. A later scan can go on with
them through --load, as long as the process is still running.

Examples:
  memforge scan 1234 --type i32 100 --writable --interactive
  memforge scan 1234 --type f32 \"100 +- 0.5\" -o health.results.txt
  memforge scan 1234 --load health.results.txt \"decreased by 5\"
  memforge scan 1234 --pattern \"48 8B ?? ?? 89 45\"")]
pub struct ScanArguments {
    /// Id of the process
    #[arg(value_parser = parse_pid)]
    pub pid: ProcessId,
    /// What to look for, see below [default: unknown]
    #[arg(allow_hyphen_values = true)]
    pub condition: Option<String>,
    /// i8, u8, i16, u16, i32, u32, i64, u64, f32, f64, ptr (an integer as large
    /// as a pointer of the process) or bytes
    #[arg(short = 't', long = "type", value_name = "TYPE", default_value = "i32", value_parser = parse_type)]
    pub data_type: TypeName,
    /// Look for a byte pattern; can be repeated
    #[arg(long, value_name = "BYTES", value_parser = parse_pattern,
          conflicts_with_all = ["condition", "data_type", "interactive", "alignment", "load", "output"])]
    pub pattern: Vec<Pattern>,
    /// Narrow the results down with further conditions
    #[arg(short, long)]
    pub interactive: bool,
    /// Only addresses divisible by N [default: size of the type]
    #[arg(long, value_name = "N")]
    pub alignment: Option<u64>,
    /// Go on with results that were saved with --output
    #[arg(long, value_name = "FILE", conflicts_with_all = ["data_type", "alignment"])]
    pub load: Option<PathBuf>,
    /// Save the results to a file
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,
    /// Replace the file if it exists
    #[arg(long, requires = "output")]
    pub force: bool,
    /// Number of results to print
    #[arg(long, default_value_t = 100, value_name = "N")]
    pub limit: usize,
    #[command(flatten)]
    pub filter: RegionArguments,
}

/// Where pointers are followed.
#[derive(Debug, Clone)]
pub enum Source {
    Process(ProcessId),
    Snapshot(PathBuf),
}

#[derive(Debug, Subcommand)]
pub enum PointerCommand {
    /// Find paths from the modules of a program to an address
    ///
    /// The address of a value usually differs each time a program runs, while a
    /// path to it often stays the same.
    Scan(PointerScanArguments),
    /// Follow the paths of a list again
    ///
    /// After a restart of the program, the right paths lead to the new address of
    /// the value. The most common targets are listed. Find out which one is right,
    /// and use --target to keep only its paths.
    Check(PointerCheckArguments),
    /// Show each step of a path
    Resolve {
        /// Id of the process, or a snapshot file
        #[arg(value_name = "PID|SNAPSHOT", value_parser = parse_source)]
        source: Source,
        /// Such as game.exe+0x1a40,0x10,0x8
        #[arg(value_parser = parse_path)]
        path: PointerPath,
    },
}

#[derive(Debug, Args)]
pub struct PointerScanArguments {
    /// Id of the process, or a snapshot file
    #[arg(value_name = "PID|SNAPSHOT", value_parser = parse_source)]
    pub source: Source,
    /// Where the value is now, decimal or hexadecimal with 0x
    #[arg(value_parser = parse_address)]
    pub address: MemoryAddress,
    /// Most pointers on the way, at most 10
    #[arg(long, default_value_t = 5, value_name = "N")]
    pub depth: usize,
    /// How far behind a pointer the next place may be, at most 16M
    #[arg(long, default_value = "4K", value_name = "SIZE", value_parser = parse_size)]
    pub max_offset: u64,
    /// The same for places before a pointer
    #[arg(long, default_value = "0", value_name = "SIZE", value_parser = parse_size)]
    pub max_negative_offset: u64,
    /// Only paths that begin in a module whose name contains TEXT
    #[arg(long, value_name = "TEXT")]
    pub module: Option<String>,
    /// Also look for pointers in memory that the process cannot write
    #[arg(long)]
    pub all_memory: bool,
    /// Stop after this many paths
    #[arg(long, default_value_t = 100_000, value_name = "N")]
    pub max_paths: usize,
    /// Give up if there are more pointers; each takes up 16 bytes
    #[arg(long, default_value_t = 50_000_000, value_name = "N")]
    pub max_pointers: usize,
    /// Number of paths to print
    #[arg(long, default_value_t = 100, value_name = "N")]
    pub limit: usize,
    /// Save all paths to a file
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,
    /// Replace the file if it exists
    #[arg(long, requires = "output")]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct PointerCheckArguments {
    /// Id of the process, or a snapshot file
    #[arg(value_name = "PID|SNAPSHOT", value_parser = parse_source)]
    pub source: Source,
    /// List that `pointer scan` has saved
    pub file: PathBuf,
    /// Keep only paths that lead to this address
    #[arg(long, value_name = "ADDRESS", value_parser = parse_address)]
    pub target: Option<MemoryAddress>,
    /// Also keep paths that lead nowhere, with the reason
    #[arg(long, conflicts_with = "target")]
    pub broken: bool,
    /// Number of paths to print
    #[arg(long, default_value_t = 100, value_name = "N")]
    pub limit: usize,
    /// Save the paths that are left to a file
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,
    /// Replace the file if it exists
    #[arg(long, requires = "output")]
    pub force: bool,
}

#[derive(Debug, Subcommand)]
pub enum SnapshotCommand {
    /// Copy memory of a process to a file
    ///
    /// The file can contain passwords and other secrets. It is not encrypted.
    Create {
        /// Id of the process
        #[arg(value_parser = parse_pid)]
        pid: ProcessId,
        /// File to create [default: memforge-PID-TIME.mfsnap]
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
        /// Do not ask for confirmation
        #[arg(short, long)]
        yes: bool,
        /// Replace the file if it exists
        #[arg(long)]
        force: bool,
        /// Store the memory without compressing it
        #[arg(long)]
        no_compression: bool,
        /// Refuse to copy more than this
        #[arg(long, default_value = "1G", value_name = "SIZE", value_parser = parse_size)]
        max_size: u64,
        #[command(flatten)]
        filter: RegionArguments,
    },
    /// Show the metadata of a snapshot and verify its integrity
    Inspect {
        file: PathBuf,
        /// Also list the captured regions
        #[arg(long)]
        regions: bool,
    },
    /// Show the differences between two snapshots
    Compare {
        old: PathBuf,
        new: PathBuf,
        /// Only this part, as START..END or START+SIZE
        #[arg(long, value_parser = parse_range)]
        range: Option<AddressRange>,
        /// Number of changes to print
        #[arg(long, default_value_t = 100, value_name = "N")]
        limit: usize,
    },
    /// Write a part of a snapshot to a file as raw bytes
    Export {
        file: PathBuf,
        /// The part to export, as START..END or START+SIZE
        #[arg(value_parser = parse_range)]
        range: AddressRange,
        /// File to create
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
        /// Replace the file if it exists
        #[arg(long)]
        force: bool,
    },
}

/// Conditions that a region has to meet, all of them if there are several.
#[derive(Debug, Args)]
#[command(next_help_heading = "Region filters")]
pub struct RegionArguments {
    /// Only readable regions
    #[arg(short, long)]
    readable: bool,
    /// Only writable regions
    #[arg(short, long)]
    writable: bool,
    /// Only executable regions
    #[arg(short = 'x', long)]
    executable: bool,
    /// Only regions known not to be shared
    #[arg(long)]
    private: bool,
    /// Only regions of a file or module
    #[arg(long)]
    module: bool,
    /// Only regions with exactly this protection, such as r-- or rw-
    #[arg(long, value_name = "RWX", value_parser = parse_permissions)]
    protection: Option<MemoryPermissions>,
    /// Only regions whose name contains TEXT
    #[arg(long, value_name = "TEXT")]
    region: Option<String>,
}

impl From<RegionArguments> for RegionFilter {
    fn from(arguments: RegionArguments) -> Self {
        Self {
            readable: arguments.readable,
            writable: arguments.writable,
            executable: arguments.executable,
            private: arguments.private,
            module: arguments.module,
            permissions: arguments.protection,
            name: arguments.region,
        }
    }
}

fn parse_pid(text: &str) -> Result<ProcessId, String> {
    text.parse()
        .map(ProcessId::new)
        .map_err(|_| "a pid is a whole number".into())
}

fn parse_source(text: &str) -> Result<Source, String> {
    if text.is_empty() {
        return Err("give a pid or the name of a snapshot file".into());
    }
    Ok(text.parse().map_or_else(
        |_| Source::Snapshot(text.into()),
        |pid| Source::Process(ProcessId::new(pid)),
    ))
}

fn parse_path(text: &str) -> Result<PointerPath, Error> {
    text.parse()
}

fn parse_address(text: &str) -> Result<MemoryAddress, Error> {
    text.parse()
}

fn parse_place(text: &str) -> Result<Place, Error> {
    let (name, place) = text.rsplit_once('=').unwrap_or(("", text));
    let (address, data_type) = parse_typed(place)?;
    Ok(Place {
        name: name.into(),
        address,
        data_type,
    })
}

/// Parses `ADDRESS[:TYPE]`.
fn parse_typed(text: &str) -> Result<(PointerPath, Option<TypeName>), Error> {
    Ok(match text.rsplit_once(':') {
        Some((address, data_type)) => (parse_location(address)?, Some(data_type.parse()?)),
        None => (parse_location(text)?, None),
    })
}

fn parse_also(text: &str) -> Result<Also, Error> {
    let (place, value) = text
        .rsplit_once('=')
        .ok_or_else(|| Error::InvalidInput("write it like 0x7ff61a2b3c40:f32=100".into()))?;
    let (address, data_type) = parse_typed(place)?;
    Ok(Also {
        address,
        data_type,
        value: value.into(),
    })
}

fn parse_type(text: &str) -> Result<TypeName, Error> {
    text.parse()
}

fn parse_permissions(text: &str) -> Result<MemoryPermissions, Error> {
    text.parse()
}

fn parse_pattern(text: &str) -> Result<Pattern, Error> {
    text.parse()
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;
    use memforge_core::{MemoryDataType, TypeName};

    use super::{parse_also, parse_place};

    #[test]
    fn places_can_have_names_and_types() {
        let place = parse_place("a=b=0x10:f32").unwrap();
        assert_eq!(place.name, "a=b");
        assert_eq!(place.address.to_string(), "0x000000000010");
        assert_eq!(place.data_type, Some(TypeName::Fixed(MemoryDataType::F32)));
        let place = parse_place("16").unwrap();
        assert_eq!((place.name.as_str(), place.data_type), ("", None));
        let place = parse_place("hp=my game.exe+0x10,0x8:u8").unwrap();
        assert_eq!(place.address.to_string(), "my game.exe+0x10,0x8");
        assert_eq!(place.data_type, Some(TypeName::Fixed(MemoryDataType::U8)));
        for wrong in ["", "x=", "0x10:", "0x10:int", ":i32"] {
            assert!(parse_place(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn further_values_have_an_address_and_a_value() {
        let also = parse_also("a+0x10,0x8:i8=-5").unwrap();
        assert_eq!(also.address.to_string(), "a+0x10,0x8");
        assert_eq!(also.data_type, Some(TypeName::Fixed(MemoryDataType::I8)));
        assert_eq!(also.value, "-5");
        assert_eq!(parse_also("0x10=1").unwrap().data_type, None);
        for wrong in ["", "0x10", "=1", "0x10:int=1"] {
            assert!(parse_also(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn arguments_are_consistent() {
        super::Arguments::command().debug_assert();
    }
}
