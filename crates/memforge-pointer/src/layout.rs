//! What the memory of a process looks like, and following paths through it.

use std::collections::HashMap;
use std::fmt;

use memforge_core::reading::readable_ranges;
use memforge_core::{
    AddressRange, Control, Error, MemoryAddress, MemoryRegion, MemoryType, PointerWidth,
    ProcessMemory, Progress, Result,
};
use rayon::prelude::*;

use crate::path::{Base, PointerPath, is_usable_name};

/// How programs and libraries begin on Windows, Linux and macOS.
const MAGIC: [&[u8]; 4] = [
    b"MZ",
    b"\x7fELF",
    &[0xcf, 0xfa, 0xed, 0xfe],
    &[0xce, 0xfa, 0xed, 0xfe],
];

/// Paths that are followed between two looks at the cancellation.
const BATCH: usize = 1024;

#[derive(Debug, Clone)]
struct Module {
    /// File name without the folder.
    name: String,
    start: MemoryAddress,
    /// Another module has the same name.
    ambiguous: bool,
}

/// The modules and the readable memory of a process at one moment.
#[derive(Debug, Clone)]
pub struct Layout {
    width: PointerWidth,
    modules: Vec<Module>,
    /// Memory of modules, in ascending order, with their index.
    parts: Vec<(AddressRange, usize)>,
    readable: Vec<AddressRange>,
}

/// Why a path leads nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Broken {
    ModuleMissing,
    ModuleAmbiguous,
    /// The pointer at this address cannot be read.
    Unreadable(MemoryAddress),
    /// What is at this address does not point to readable memory.
    NotAPointer(MemoryAddress),
    /// An offset leads out of the memory that the pointer points into.
    Outside,
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ModuleMissing => f.write_str("the module is not there"),
            Self::ModuleAmbiguous => f.write_str("several modules have this name"),
            Self::Unreadable(address) => write!(f, "{address} cannot be read"),
            Self::NotAPointer(address) => write!(f, "there is no pointer at {address}"),
            Self::Outside => f.write_str("an offset leaves the memory"),
        }
    }
}

/// Where a path leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// The address of the base, and the one after each offset.
    pub steps: Vec<MemoryAddress>,
    /// Why there are no more steps, if the target was not reached.
    pub broken: Option<Broken>,
}

impl Resolution {
    pub fn target(&self) -> Option<MemoryAddress> {
        match self.broken {
            None => self.steps.last().copied(),
            Some(_) => None,
        }
    }
}

impl Layout {
    /// The current layout of a running process.
    pub fn new(memory: &dyn ProcessMemory) -> Result<Self> {
        let width = memory.process().architecture.ok_or_else(|| {
            Error::InvalidInput(
                "the size of a pointer is unknown, because the architecture of the process is"
                    .into(),
            )
        })?;
        let regions = memory.regions()?;
        let (modules, parts) = modules(&regions);
        Ok(Self {
            width: width.pointer_width(),
            modules,
            parts,
            readable: readable_ranges(&regions)?,
        })
    }

    /// The layout of a process of which some regions may be missing, as in a
    /// snapshot.
    ///
    /// Offsets would be wrong in a module without its beginning, so such
    /// modules are left out.
    pub fn of_part(memory: &dyn ProcessMemory) -> Result<Self> {
        let mut layout = Self::new(memory)?;
        let mut complete = Vec::with_capacity(layout.modules.len());
        for module in &layout.modules {
            let mut start = [0; 4];
            complete.push(match memory.read(module.start, &mut start) {
                Ok(count) => MAGIC.iter().any(|magic| start[..count].starts_with(magic)),
                Err(Error::Unreadable(_)) => false,
                Err(error) => return Err(error),
            });
        }
        layout.parts.retain(|(_, module)| complete[*module]);
        // The indices have to stay valid.
        for (module, complete) in layout.modules.iter_mut().zip(complete) {
            if !complete {
                module.name.clear();
            }
        }
        Ok(layout)
    }

    pub fn pointer_width(&self) -> PointerWidth {
        self.width
    }

    /// The readable memory without gaps around `address`.
    pub(crate) fn readable_around(&self, address: MemoryAddress) -> Option<AddressRange> {
        containing(&self.readable, address, |range| *range).copied()
    }

    /// Whether the module of an address can be the base of a path.
    pub(crate) fn is_static(&self, address: MemoryAddress) -> bool {
        self.static_module(address).is_some()
    }

    fn static_module(&self, address: MemoryAddress) -> Option<&Module> {
        let (_, module) = containing(&self.parts, address, |(range, _)| *range)?;
        Some(&self.modules[*module]).filter(|module| !module.ambiguous)
    }

    /// Expresses an address relative to its module.
    pub(crate) fn base_of(&self, address: MemoryAddress) -> Option<Base> {
        let module = self.static_module(address)?;
        Some(Base::Module {
            name: module.name.clone(),
            offset: address.offset_from(module.start)?,
        })
    }

    fn base_address(&self, base: &Base) -> Result<MemoryAddress, Broken> {
        let (name, offset) = match base {
            Base::Address(address) => return Ok(*address),
            Base::Module { name, offset } => (name, *offset),
        };
        // Windows does not care about the case, and others rarely have both.
        let mut modules = self.modules.iter();
        let module = modules.find(|module| module.name.eq_ignore_ascii_case(name));
        let module = module.ok_or(Broken::ModuleMissing)?;
        if module.ambiguous {
            return Err(Broken::ModuleAmbiguous);
        }
        module.start.checked_add(offset).ok_or(Broken::Outside)
    }

    /// Follows a path. Fails only if the process cannot be read any more.
    pub fn resolve(&self, memory: &dyn ProcessMemory, path: &PointerPath) -> Result<Resolution> {
        let mut resolution = Resolution {
            steps: Vec::with_capacity(path.offsets.len() + 1),
            broken: None,
        };
        let mut current = match self.base_address(&path.base) {
            Ok(address) => address,
            Err(broken) => {
                resolution.broken = Some(broken);
                return Ok(resolution);
            }
        };
        resolution.steps.push(current);
        if self.readable_around(current).is_none() {
            resolution.broken = Some(Broken::Unreadable(current));
        }
        for offset in &path.offsets {
            if resolution.broken.is_some() {
                break;
            }
            match self.step(memory, current, *offset)? {
                Ok(next) => {
                    resolution.steps.push(next);
                    current = next;
                }
                Err(broken) => resolution.broken = Some(broken),
            }
        }
        Ok(resolution)
    }

    /// Reads the pointer at `address` and adds `offset` to it.
    fn step(
        &self,
        memory: &dyn ProcessMemory,
        address: MemoryAddress,
        offset: i64,
    ) -> Result<Result<MemoryAddress, Broken>> {
        let mut bytes = [0; 8];
        let bytes = &mut bytes[..self.width.bytes()];
        match memory.read(address, bytes) {
            Ok(count) if count == bytes.len() => {}
            Ok(_) | Err(Error::Unreadable(_)) => return Ok(Err(Broken::Unreadable(address))),
            Err(error) => return Err(error),
        }
        let pointer = decode(bytes);
        let Some(range) = self.readable_around(MemoryAddress::new(pointer)) else {
            return Ok(Err(Broken::NotAPointer(address)));
        };
        let next = pointer.checked_add_signed(offset).map(MemoryAddress::new);
        Ok(next
            .filter(|next| range.contains(*next) && next.fits(self.width))
            .ok_or(Broken::Outside))
    }
}

/// A pointer of 4 or 8 bytes. MemForge runs on the same machine as the process,
/// so the byte order is the same.
pub(crate) fn decode(bytes: &[u8]) -> u64 {
    if let Ok(bytes) = bytes.try_into() {
        return u64::from_ne_bytes(bytes);
    }
    bytes
        .try_into()
        .map_or(0, |bytes| u64::from(u32::from_ne_bytes(bytes)))
}

/// Finds the entry with `address` in a list in ascending order.
fn containing<T>(
    entries: &[T],
    address: MemoryAddress,
    range: impl Fn(&T) -> AddressRange,
) -> Option<&T> {
    let next = entries.partition_point(|entry| range(entry).end() <= address);
    entries
        .get(next)
        .filter(|entry| range(entry).contains(address))
}

fn modules(regions: &[MemoryRegion]) -> (Vec<Module>, Vec<(AddressRange, usize)>) {
    let mut modules: Vec<Module> = Vec::new();
    let mut by_path: HashMap<&str, usize> = HashMap::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    let mut parts: Vec<(AddressRange, usize)> = Vec::new();
    // The module that the previous region belongs to.
    let mut previous: Option<(AddressRange, usize, &str)> = None;
    for region in regions {
        let path = region
            .backing
            .as_deref()
            .filter(|_| region.memory_type == MemoryType::Image);
        let owner = match path {
            Some(path) => {
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
                if !is_usable_name(name) {
                    previous = None;
                    continue;
                }
                let index = *by_path.entry(path).or_insert_with(|| {
                    let index = modules.len();
                    let same = by_name.insert(name.to_ascii_lowercase(), index);
                    if let Some(same) = same {
                        modules[same].ambiguous = true;
                    }
                    modules.push(Module {
                        name: name.into(),
                        // The regions are in ascending order.
                        start: region.range.start(),
                        ambiguous: same.is_some(),
                    });
                    index
                });
                Some((index, path))
            }
            None => previous
                .filter(|(before, _, path)| {
                    before.end() == region.range.start() && is_zeroed_data(region, path)
                })
                .map(|(_, index, path)| (index, path)),
        };
        previous = owner.map(|(index, path)| (region.range, index, path));
        if let Some((index, _)) = owner {
            parts.push((region.range, index));
        }
    }
    (modules, parts)
}

/// On Linux, variables that start out as zero are not part of the file. They are
/// in memory without a name right after the module.
fn is_zeroed_data(region: &MemoryRegion, path: &str) -> bool {
    path.starts_with('/')
        && region.memory_type == MemoryType::Anonymous
        && region.backing.is_none()
        && region
            .label
            .as_deref()
            .is_none_or(|label| label == "[anon:.bss]")
}

/// Follows many paths, in the same order.
pub fn check(
    memory: &dyn ProcessMemory,
    layout: &Layout,
    paths: &[PointerPath],
    control: &mut Control,
) -> Result<Vec<Resolution>> {
    let mut resolutions = Vec::with_capacity(paths.len());
    let mut found = 0;
    for batch in paths.chunks(BATCH) {
        control.cancellation().check()?;
        let batch: Vec<Resolution> = batch
            .par_iter()
            .map(|path| layout.resolve(memory, path))
            .collect::<Result<_>>()?;
        found += batch.iter().filter(|entry| entry.broken.is_none()).count();
        resolutions.extend(batch);
        control.report(Progress {
            completed: resolutions.len() as u64,
            total: paths.len() as u64,
            found: found as u64,
        });
    }
    Ok(resolutions)
}

/// The targets of the paths and how many lead there, the most common one first.
///
/// After a restart of the program, the right target is usually among the first.
/// It does not have to be the very first one, because paths that only worked by
/// chance can agree as well.
pub fn targets<'a>(
    resolutions: impl IntoIterator<Item = &'a Resolution>,
) -> Vec<(MemoryAddress, usize)> {
    let mut counts: HashMap<MemoryAddress, usize> = HashMap::new();
    for target in resolutions.into_iter().filter_map(Resolution::target) {
        *counts.entry(target).or_default() += 1;
    }
    let mut targets: Vec<_> = counts.into_iter().collect();
    targets.sort_unstable_by_key(|(address, count)| (std::cmp::Reverse(*count), *address));
    targets
}
