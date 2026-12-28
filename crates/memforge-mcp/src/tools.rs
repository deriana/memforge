//! What an agent can do.

use std::io::Write;
use std::time::Duration;

use memforge_app::locate;
use memforge_core::{
    CancellationToken, Control, Error, MemoryDataType, Platform, ProcessMemory, RegionFilter,
    Result, Value,
};
use memforge_freeze::{DEFAULT_INTERVAL, FreezeEntry, FreezeRequest, Freezer, MAX_INTERVAL};
use memforge_memory::{Verification, WriteOptions};
use memforge_pointer::{Layout, MAX_DEPTH, MAX_OFFSET, PointerScanOptions};
use memforge_scanner::{Comparison, ScanOptions, ScanQuery, ScanSession};
use serde_json::{Map, Value as Json, json};

use crate::access::Access;
use crate::arguments::Arguments;

/// Searches that are kept. Each can hold hundreds of megabytes.
const MAX_SCANS: usize = 2;

const DEFAULT_LIMIT: u64 = 20;
const MAX_LIMIT: u64 = 200;

/// Most bytes that are read as one value.
const MAX_LENGTH: u64 = 4096;

const READING: [&str; 6] = [
    "list_processes",
    "start_scan",
    "continue_scan",
    "scan_results",
    "read_value",
    "find_pointer_paths",
];

const WRITING: [&str; 4] = [
    "write_value",
    "freeze_value",
    "list_frozen",
    "unfreeze_value",
];

const INSTRUCTIONS: &str = "\
MemForge finds and reads values in the memory of processes that the user chose.

To find a value that a program shows, such as 128:
1. list_processes gives the pid.
2. start_scan with type i32 and condition 128. There are usually many results.
3. The value has to change in the program. Ask the user to do that, or do it yourself if you can.
4. continue_scan with the new value. Repeat steps 3 and 4 until a few results remain.
If nothing remains, begin again with type f32 and a condition such as `128 +- 0.5`, then f64.

An address is only valid until the program ends. find_pointer_paths finds paths such as \
`game.exe+0x1a40,0x10`, which can take the place of an address and often work after a restart.";

const WRITING_INSTRUCTIONS: &str = "

write_value changes a value, and freeze_value keeps it from changing until unfreeze_value or the \
end of this server. A wrong change can crash the program or damage its data, so only change what \
the user asked for, and only once few results remain. If the program shows no change, the address \
is a copy: write the old value back and try another result.";

const READING_INSTRUCTIONS: &str = "

This server was started without --write, so it cannot change anything.";

fn text(description: &str) -> Json {
    json!({ "type": "string", "description": description })
}

fn integer(description: &str) -> Json {
    json!({ "type": "integer", "minimum": 0, "description": description })
}

fn tool(name: &str, description: &str, properties: Json, required: &[&str]) -> Json {
    // Letting go of a value changes nothing, but it ends something.
    let read_only = READING.contains(&name) || name == "list_frozen";
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
        "annotations": {
            "readOnlyHint": read_only,
            "destructiveHint": matches!(name, "write_value" | "freeze_value"),
            "openWorldHint": false,
        },
    })
}

fn definitions(write: bool) -> Vec<Json> {
    let pid = || integer("Process id from list_processes");
    let address =
        || text("Address such as 0x7ff61a2b3c40, or a pointer path such as game.exe+0x1a40,0x10");
    let data_type = || {
        json!({
            "type": "string",
            "enum": MemoryDataType::ALL.map(MemoryDataType::name).iter().copied()
                .chain(["ptr"]).collect::<Vec<_>>(),
            "description": "Type of the value. `ptr` is an unsigned integer as large as a \
                pointer of the process, and values of `bytes` are hexadecimal digits",
        })
    };
    let limit = || integer("How many results to return, 20 if left out and at most 200");
    let scan_id = || integer("The scan_id that start_scan returned");
    let mut tools = vec![
        tool(
            "list_processes",
            "Lists the running processes that the user allowed. If one is missing, it is not \
             running or not allowed.",
            json!({}),
            &[],
        ),
        tool(
            "start_scan",
            "Searches the memory of a process for a value and returns a scan_id, the number of \
             results and the first of them. Only the two latest searches are kept.",
            json!({
                "pid": pid(),
                "type": data_type(),
                "condition": text("`128`, `> 5`, `<= 5`, `1..10` or `100 +- 0.5`. Without it, \
                    everything matches, which suits a value that is not known"),
                "all_memory": {
                    "type": "boolean",
                    "description": "Also search memory that the process cannot write. Values \
                        that change are never there",
                },
                "limit": limit(),
            }),
            &["pid", "type"],
        ),
        tool(
            "continue_scan",
            "Keeps only the results of a search that meet a further condition now.",
            json!({
                "scan_id": scan_id(),
                "condition": text("The same as for start_scan, or `increased`, `decreased`, \
                    `changed`, `unchanged`, `increased by 5`, `decreased by 5 +- 0.5`, which \
                    compare with the scan before"),
                "limit": limit(),
            }),
            &["scan_id", "condition"],
        ),
        tool(
            "scan_results",
            "Returns more results of a search, with their values at the time of its latest scan.",
            json!({
                "scan_id": scan_id(),
                "offset": integer("How many results to skip"),
                "limit": limit(),
            }),
            &["scan_id"],
        ),
        tool(
            "read_value",
            "Reads the value at an address now.",
            json!({
                "pid": pid(),
                "address": address(),
                "type": data_type(),
                "length": integer("How many bytes to read with the type `bytes`, 64 if left out \
                    and at most 4096"),
            }),
            &["pid", "address", "type"],
        ),
        tool(
            "find_pointer_paths",
            "Finds paths of pointers from the program to an address, which often still work \
             after the program was started again. Takes several seconds. Many paths work only by \
             chance, so try them with read_value after a restart.",
            json!({
                "pid": pid(),
                "address": address(),
                "max_depth": integer("Most pointers in a path, 5 if left out and at most 10"),
                "max_offset": integer("Largest offset in bytes, 4096 if left out. A smaller one \
                    gives fewer and better paths"),
                "limit": limit(),
            }),
            &["pid", "address"],
        ),
    ];
    if !write {
        return tools;
    }
    tools.extend([
        tool(
            "write_value",
            "Changes a value in memory. Nothing is changed unless the memory still holds the \
             expected value.",
            json!({
                "pid": pid(),
                "address": address(),
                "type": data_type(),
                "expected": text("The value that is there now, from a scan or read_value"),
                "value": text("The new value"),
            }),
            &["pid", "address", "type", "expected", "value"],
        ),
        tool(
            "freeze_value",
            "Keeps a value from changing: whenever the process changes it, it is written again. \
             Lasts until unfreeze_value, the end of the process or the end of this server.",
            json!({
                "pid": pid(),
                "address": address(),
                "type": data_type(),
                "value": text("The value to keep"),
                "interval_ms": integer("Time between two looks in milliseconds, 100 if left out \
                    and at least 10"),
            }),
            &["pid", "address", "type", "value"],
        ),
        tool(
            "list_frozen",
            "Lists the frozen values with their status and what the memory holds.",
            json!({}),
            &[],
        ),
        tool(
            "unfreeze_value",
            "Lets a frozen value go. It keeps the value that it has.",
            json!({ "id": integer("The id that freeze_value returned") }),
            &["id"],
        ),
    ]);
    tools
}

pub struct Tools<'a> {
    platform: &'a dyn Platform,
    access: Access,
    write: bool,
    log: &'a mut dyn Write,
    freezer: Freezer,
    /// The latest one at the end.
    scans: Vec<(u64, ScanSession)>,
    last_scan: u64,
}

impl<'a> Tools<'a> {
    pub fn new(
        platform: &'a dyn Platform,
        access: Access,
        write: bool,
        log: &'a mut dyn Write,
    ) -> Self {
        Self {
            platform,
            access,
            write,
            log,
            freezer: Freezer::new(),
            scans: Vec::new(),
            last_scan: 0,
        }
    }

    pub fn instructions(&self) -> String {
        let more = if self.write {
            WRITING_INSTRUCTIONS
        } else {
            READING_INSTRUCTIONS
        };
        format!("{INSTRUCTIONS}{more}")
    }

    pub fn list(&self) -> Vec<Json> {
        definitions(self.write)
    }

    /// `None` if there is no such tool.
    pub fn call(
        &mut self,
        name: &str,
        arguments: Map<String, Json>,
        token: &CancellationToken,
    ) -> Option<Result<Json>> {
        if WRITING.contains(&name) && !self.write {
            return Some(Err(Error::InvalidInput(
                "the user did not allow changes; MemForge has to be started with --write".into(),
            )));
        }
        let arguments = &Arguments::new(arguments);
        Some(match name {
            "list_processes" => self.list_processes(arguments),
            "start_scan" => self.start_scan(arguments, token),
            "continue_scan" => self.continue_scan(arguments, token),
            "scan_results" => self.scan_results(arguments),
            "read_value" => self.read_value(arguments),
            "find_pointer_paths" => self.find_pointer_paths(arguments, token),
            "write_value" => self.write_value(arguments, token),
            "freeze_value" => self.freeze_value(arguments, token),
            "list_frozen" => arguments.only(&[]).map(|()| {
                let entries = self.freezer.entries();
                json!({ "frozen": entries.iter().map(frozen).collect::<Vec<_>>() })
            }),
            "unfreeze_value" => self.unfreeze_value(arguments),
            _ => return None,
        })
    }

    fn list_processes(&self, arguments: &Arguments) -> Result<Json> {
        arguments.only(&[])?;
        let processes = self.access.processes(self.platform)?;
        let processes: Vec<Json> = processes
            .iter()
            .map(|process| {
                json!({
                    "pid": process.pid.get(),
                    "name": memforge_app::printable(&process.name),
                })
            })
            .collect();
        Ok(json!({ "processes": processes }))
    }

    fn start_scan(&mut self, arguments: &Arguments, token: &CancellationToken) -> Result<Json> {
        arguments.only(&["pid", "type", "condition", "all_memory", "limit"])?;
        let limit = arguments.number("limit", DEFAULT_LIMIT, MAX_LIMIT)?;
        let filter = RegionFilter {
            writable: !arguments.flag("all_memory")?,
            ..RegionFilter::default()
        };
        let memory = self.access.open(self.platform, arguments.pid()?)?;
        let data_type = arguments.data_type()?.resolve(memory.process())?;
        let condition = arguments.text("condition")?;
        let comparison = Comparison::parse(data_type, condition.as_deref().unwrap_or("unknown"))?;
        let session = ScanSession::start(
            memory.as_ref(),
            &memforge_app::regions(memory.as_ref(), &filter)?,
            &ScanQuery::new(data_type, comparison),
            &ScanOptions::default(),
            &mut Control::new(token.clone()),
        )?;
        if self.scans.len() == MAX_SCANS {
            self.scans.remove(0);
        }
        self.last_scan += 1;
        self.scans.push((self.last_scan, session));
        self.show(self.last_scan, 0, limit)
    }

    fn continue_scan(&mut self, arguments: &Arguments, token: &CancellationToken) -> Result<Json> {
        arguments.only(&["scan_id", "condition", "limit"])?;
        let limit = arguments.number("limit", DEFAULT_LIMIT, MAX_LIMIT)?;
        let condition = arguments.required("condition")?;
        let (id, position) = self.position(arguments)?;
        let session = &mut self.scans[position].1;
        let memory = self.access.open(self.platform, session.process().pid)?;
        let comparison = Comparison::parse(session.data_type(), &condition)?;
        // If it fails, the results of the scan before remain.
        session.next(
            memory.as_ref(),
            &comparison,
            &mut Control::new(token.clone()),
        )?;
        // It is in use, so the other one should go first.
        let scan = self.scans.remove(position);
        self.scans.push(scan);
        self.show(id, 0, limit)
    }

    fn scan_results(&self, arguments: &Arguments) -> Result<Json> {
        arguments.only(&["scan_id", "offset", "limit"])?;
        let limit = arguments.number("limit", DEFAULT_LIMIT, MAX_LIMIT)?;
        let offset = arguments.number("offset", 0, u64::MAX)?;
        self.show(self.position(arguments)?.0, offset, limit)
    }

    /// The id of a search and where it is.
    fn position(&self, arguments: &Arguments) -> Result<(u64, usize)> {
        let text = arguments.required("scan_id")?;
        self.scans
            .iter()
            .position(|(id, _)| text == id.to_string())
            .map(|position| (self.scans[position].0, position))
            .ok_or_else(|| {
                Error::InvalidInput(format!(
                    "there is no search `{}` anymore; begin a new one with start_scan",
                    memforge_app::printable(&text)
                ))
            })
    }

    fn show(&self, id: u64, offset: u64, limit: u64) -> Result<Json> {
        let session = self.scans.iter().find(|(other, _)| *other == id);
        let Some((_, session)) = session else {
            return Err(Error::InvalidInput(format!("there is no search {id}")));
        };
        // Skipping to the end of a long list would take a while.
        let results: Vec<Json> = if offset < session.count() {
            session
                .results()
                .skip(usize::try_from(offset).unwrap_or(usize::MAX))
                .take(limit as usize)
                .map(|found| {
                    json!({
                        "address": found.address.to_string(),
                        "value": found.value.to_string(),
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok(json!({
            "scan_id": id,
            "scans": session.stage(),
            "type": session.data_type().name(),
            "count": session.count(),
            "incomplete": session.is_truncated(),
            "results": results,
        }))
    }

    fn read_value(&self, arguments: &Arguments) -> Result<Json> {
        arguments.only(&["pid", "address", "type", "length"])?;
        let length = arguments.number("length", 64, MAX_LENGTH)?;
        let memory = self.access.open(self.platform, arguments.pid()?)?;
        let data_type = arguments.data_type()?.resolve(memory.process())?;
        let address = locate(memory.as_ref(), &arguments.address()?)?;
        let length = data_type.width().unwrap_or(length as usize);
        let value = read(memory.as_ref(), address, data_type, length)?;
        Ok(json!({
            "address": address.to_string(),
            "type": data_type.name(),
            "value": value.to_string(),
        }))
    }

    fn find_pointer_paths(&self, arguments: &Arguments, token: &CancellationToken) -> Result<Json> {
        arguments.only(&["pid", "address", "max_depth", "max_offset", "limit"])?;
        let limit = arguments.number("limit", DEFAULT_LIMIT, MAX_LIMIT)?;
        let defaults = PointerScanOptions::default();
        let options = PointerScanOptions {
            max_depth: arguments.number("max_depth", defaults.max_depth as u64, MAX_DEPTH as u64)?
                as usize,
            max_offset: arguments.number("max_offset", defaults.max_offset, MAX_OFFSET)?,
            ..defaults
        };
        let memory = self.access.open(self.platform, arguments.pid()?)?;
        let memory = memory.as_ref();
        let target = locate(memory, &arguments.address()?)?;
        let writable = RegionFilter {
            writable: true,
            ..RegionFilter::default()
        };
        let found = memforge_pointer::scan(
            memory,
            &Layout::new(memory)?,
            &memforge_app::regions(memory, &writable)?,
            target,
            &options,
            &mut Control::new(token.clone()),
        )?;
        let paths = found.paths.iter().take(limit as usize);
        Ok(json!({
            "address": target.to_string(),
            "count": found.paths.len(),
            "incomplete": found.truncated,
            "paths": paths.map(ToString::to_string).collect::<Vec<_>>(),
        }))
    }

    fn write_value(&mut self, arguments: &Arguments, token: &CancellationToken) -> Result<Json> {
        arguments.only(&["pid", "address", "type", "expected", "value"])?;
        let process = self.access.check(self.platform, arguments.pid()?)?;
        let memory = memforge_memory::open(self.platform, &process)?;
        let data_type = arguments.data_type()?.resolve(memory.process())?;
        let value = Value::parse(data_type, &arguments.required("value")?)?;
        let expected = Value::parse(data_type, &arguments.required("expected")?)?;
        let options = WriteOptions {
            allow_shared: false,
            expected: Some(expected.to_bytes()),
            cancellation: token.clone(),
        };
        // With other lengths, the comparison would never succeed.
        if expected.to_bytes().len() != value.to_bytes().len() {
            return Err(Error::InvalidInput(
                "`expected` and `value` need the same number of bytes".into(),
            ));
        }
        let address = locate(memory.as_ref(), &arguments.address()?)?;
        let report = memforge_memory::write(memory.as_ref(), address, &value.to_bytes(), &options);
        // A partial write is a change, too.
        if matches!(report, Ok(_) | Err(Error::PartialWrite { .. })) {
            self.log(format_args!(
                "changed {data_type} at {address} in {process}"
            ));
        }
        let current = match report?.verification {
            Verification::Confirmed => Some(value.to_string()),
            Verification::Different(bytes) => {
                Value::decode(data_type, &bytes).map(|value| value.to_string())
            }
            Verification::Unreadable => None,
        };
        Ok(json!({
            "address": address.to_string(),
            "previous": expected.to_string(),
            "value": value.to_string(),
            "current": current,
            "replaced_by_process": current.as_ref().is_some_and(|now| *now != value.to_string()),
        }))
    }

    fn freeze_value(&mut self, arguments: &Arguments, token: &CancellationToken) -> Result<Json> {
        arguments.only(&["pid", "address", "type", "value", "interval_ms"])?;
        let interval = arguments.number(
            "interval_ms",
            DEFAULT_INTERVAL.as_millis() as u64,
            MAX_INTERVAL.as_millis() as u64,
        )?;
        let memory = self.access.open(self.platform, arguments.pid()?)?;
        let data_type = arguments.data_type()?.resolve(memory.process())?;
        let request = FreezeRequest {
            process: memory.process().identity(),
            address: locate(memory.as_ref(), &arguments.address()?)?,
            value: Value::parse(data_type, &arguments.required("value")?)?,
            interval: Duration::from_millis(interval),
            allow_shared: false,
        };
        let (process, address) = (request.process.clone(), request.address);
        token.check()?;
        let id = self.freezer.add(self.platform, request)?;
        self.log(format_args!(
            "began to freeze {data_type} at {address} in {process}"
        ));
        Ok(json!({ "id": id.to_string(), "address": address.to_string() }))
    }

    fn unfreeze_value(&mut self, arguments: &Arguments) -> Result<Json> {
        arguments.only(&["id"])?;
        let text = arguments.required("id")?;
        let entries = self.freezer.entries();
        let Some(entry) = entries.iter().find(|entry| entry.id.to_string() == text) else {
            return Err(Error::InvalidInput(
                "there is no such frozen value; list_frozen shows them".into(),
            ));
        };
        self.freezer.remove(entry.id)?;
        self.log(format_args!(
            "let go of the value at {} in {}",
            entry.address, entry.process
        ));
        Ok(frozen(entry))
    }

    /// Tells the user what the agent did, but never what the memory contains.
    fn log(&mut self, event: std::fmt::Arguments) {
        let event = memforge_app::printable(&event.to_string());
        // Nobody may be listening, and that is no reason to fail.
        let _ = writeln!(self.log, "{event}");
    }
}

fn frozen(entry: &FreezeEntry) -> Json {
    json!({
        "id": entry.id.to_string(),
        "pid": entry.process.pid.get(),
        "address": entry.address.to_string(),
        "type": entry.value.data_type().name(),
        "value": entry.value.to_string(),
        "current": entry.current.as_ref().map(ToString::to_string),
        "status": entry.status.to_string(),
        "writes": entry.writes,
    })
}

fn read(
    memory: &dyn ProcessMemory,
    address: memforge_core::MemoryAddress,
    data_type: MemoryDataType,
    length: usize,
) -> Result<Value> {
    let range = memforge_core::AddressRange::new(address, length as u64)?;
    let mut bytes = vec![0; length];
    let count = memory.read(address, &mut bytes)?;
    if count < length {
        return Err(Error::Unreadable(range));
    }
    Value::decode(data_type, &bytes).ok_or(Error::Unreadable(range))
}
