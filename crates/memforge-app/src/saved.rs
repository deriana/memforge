//! Values that are found again in the next run of a program.
//!
//! The file is a list of pointer paths, so every function that reads such a list
//! takes it. A line `#value i32 Money` names the value that the paths after it
//! lead to.

use std::path::Path;

use memforge_core::{
    Control, Error, MemoryAddress, MemoryDataType, ProcessMemory, RegionFilter, Result,
};
use memforge_pointer::{Base, Layout, PointerPath, PointerScanOptions, check, scan, targets};
use memforge_snapshot::write_private_file;

use crate::pointers::{file_name, read_list};

/// Paths that are kept for one value. Some of them stop working after a restart,
/// and the others then still agree on the right place.
const MAX_PATHS: usize = 200;

const MAX_NAME: usize = 60;

const HEAD: &str = "#value ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedValue {
    pub name: String,
    pub data_type: MemoryDataType,
    pub paths: Vec<PointerPath>,
}

/// Where a saved value is at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub address: MemoryAddress,
    /// Whether more than half of the paths lead there. If not, it may be
    /// something else.
    pub certain: bool,
}

impl SavedValue {
    /// Fails if the name or the paths cannot be saved.
    pub fn new(name: &str, data_type: MemoryDataType, paths: Vec<PointerPath>) -> Result<Self> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::InvalidInput("type a name first".into()));
        }
        if name.chars().count() > MAX_NAME || name.contains(char::is_control) {
            return Err(Error::InvalidInput("use a shorter and simpler name".into()));
        }
        if data_type == MemoryDataType::Bytes {
            return Err(Error::InvalidInput("only numbers can be saved".into()));
        }
        if paths.is_empty() {
            return Err(Error::InvalidInput("there is no path to the value".into()));
        }
        // At the next start, something else would be there.
        if paths
            .iter()
            .any(|path| matches!(path.base, Base::Address(_)))
        {
            return Err(Error::InvalidInput(
                "an address is different after every start; use a path such as \
                 game.exe+0x1a40,0x10"
                    .into(),
            ));
        }
        Ok(Self {
            name: name.into(),
            data_type,
            paths,
        })
    }

    /// Follows all paths and takes the place that most of them lead to.
    pub fn find(&self, memory: &dyn ProcessMemory, layout: &Layout) -> Result<Option<Place>> {
        let resolutions = check(memory, layout, &self.paths, &mut Control::default())?;
        let found = targets(&resolutions);
        Ok(found.first().map(|(address, count)| Place {
            address: *address,
            certain: count * 2 > self.paths.len(),
        }))
    }
}

/// Finds paths to `address` for [`SavedValue::paths`].
///
/// Those of `known` that lead there are better than new ones, because they have
/// already worked in several runs. Fails if there is no path at all.
pub fn find_paths(
    memory: &dyn ProcessMemory,
    address: MemoryAddress,
    known: &[PointerPath],
    control: &mut Control,
) -> Result<Vec<PointerPath>> {
    let layout = Layout::new(memory)?;
    let resolutions = check(memory, &layout, known, control)?;
    let proven: Vec<PointerPath> = known
        .iter()
        .zip(&resolutions)
        .filter(|(_, resolution)| resolution.target() == Some(address))
        .map(|(path, _)| path.clone())
        .collect();
    if !proven.is_empty() {
        return Ok(proven);
    }
    let writable = RegionFilter {
        writable: true,
        ..RegionFilter::default()
    };
    let regions = crate::regions(memory, &writable)?;
    let mut paths: Vec<PointerPath> = Vec::new();
    // Values are often far inside of one large object, or behind several small
    // ones.
    for (max_depth, max_offset) in [(2, 0x1_0000), (4, 0x1000)] {
        let options = PointerScanOptions {
            max_depth,
            max_offset,
            ..PointerScanOptions::default()
        };
        let found = scan(memory, &layout, &regions, address, &options, control)?;
        let mut left = MAX_PATHS / 2;
        for path in found.paths {
            if left == 0 {
                break;
            }
            if !paths.contains(&path) {
                paths.push(path);
                left -= 1;
            }
        }
    }
    if paths.is_empty() {
        return Err(Error::InvalidInput(
            "no way to this value was found that works after a restart".into(),
        ));
    }
    Ok(paths)
}

/// The name of the file for a program.
pub fn values_file_name(process: &str) -> String {
    format!("{}.values.txt", file_name(process))
}

/// Replaces the file, and creates its folder.
pub fn save_values(path: &Path, values: &[SavedValue]) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|error| Error::os(format!("create {}", folder.display()), error))?;
    }
    write_private_file(path, true, |out| {
        let mut text = String::from("# MemForge saved values\n");
        for value in values {
            text += &format!("{HEAD}{} {}\n", value.data_type, value.name);
            for path in &value.paths {
                text += &format!("{path}\n");
            }
        }
        out.write_all(text.as_bytes())
            .map_err(|error| Error::os("write the saved values", error))
    })
}

/// Without a file, there are no values.
pub fn load_values(path: &Path) -> Result<Vec<SavedValue>> {
    match path.try_exists() {
        Ok(false) => return Ok(Vec::new()),
        Ok(true) => {}
        Err(error) => return Err(Error::os(format!("read {}", path.display()), error)),
    }
    let text = read_list(path)?;
    let mut values: Vec<SavedValue> = Vec::new();
    // The name, the type and the paths so far.
    let mut current: Option<(&str, MemoryDataType, Vec<PointerPath>)> = None;
    let mut finish = |value: Option<(&str, MemoryDataType, Vec<PointerPath>)>| {
        if let Some((name, data_type, paths)) = value {
            values.push(SavedValue::new(name, data_type, paths)?);
        }
        Ok(())
    };
    for (index, line) in text.lines().enumerate() {
        let invalid = || Error::InvalidFile(format!("line {} is not valid", index + 1));
        if let Some(head) = line.strip_prefix(HEAD) {
            let (data_type, name) = head.split_once(' ').ok_or_else(invalid)?;
            finish(current.take()).map_err(|_: Error| invalid())?;
            current = Some((name, data_type.parse().map_err(|_| invalid())?, Vec::new()));
        } else if !line.trim().is_empty() && !line.starts_with('#') {
            let (_, _, paths) = current.as_mut().ok_or_else(invalid)?;
            paths.push(line.parse().map_err(|_| invalid())?);
        }
    }
    finish(current).map_err(|_| Error::InvalidFile("the last value is not complete".into()))?;
    Ok(values)
}
