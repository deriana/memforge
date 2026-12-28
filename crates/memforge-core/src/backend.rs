//! Building blocks shared by platform backends.

use std::collections::HashSet;

use crate::address::MemoryAddress;
use crate::region::{MemoryRegion, MemoryType};

/// Fills `buffer` one page at a time until `read_page` fails and returns how
/// many leading bytes were filled.
///
/// Some APIs reject a whole range because of one inaccessible page. This finds
/// the part before that page. `read_page` has to fill the slice it is given or
/// return `false`.
pub fn read_by_page(
    address: MemoryAddress,
    buffer: &mut [u8],
    page_size: usize,
    mut read_page: impl FnMut(MemoryAddress, &mut [u8]) -> bool,
) -> usize {
    let mut done = 0;
    while done < buffer.len() {
        let Some(current) = address.checked_add(done as u64) else {
            break;
        };
        let to_page_end = page_size - (current.get() % page_size as u64) as usize;
        let len = to_page_end.min(buffer.len() - done);
        if !read_page(current, &mut buffer[done..done + len]) {
            break;
        }
        done += len;
    }
    done
}

/// Reclassifies mapped files as images if any mapping of the file is
/// executable, for systems that do not tell the two apart.
pub fn mark_images(regions: &mut [MemoryRegion]) {
    let images: HashSet<String> = regions
        .iter()
        .filter(|region| region.permissions.execute)
        .filter_map(|region| region.backing.clone())
        .collect();
    for region in regions {
        if region
            .backing
            .as_ref()
            .is_some_and(|path| images.contains(path))
        {
            region.memory_type = MemoryType::Image;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address::AddressRange;
    use crate::region::MemoryPermissions;

    #[test]
    fn paged_read_stops_at_the_first_bad_page() {
        let mut buffer = [0; 0x2800];
        let mut pages = Vec::new();
        let count = read_by_page(
            MemoryAddress::new(0x1800),
            &mut buffer,
            0x1000,
            |address, page| {
                pages.push((address.get(), page.len()));
                page.fill(1);
                address.get() < 0x3000
            },
        );
        assert_eq!(count, 0x1800);
        assert_eq!(pages, [(0x1800, 0x800), (0x2000, 0x1000), (0x3000, 0x1000)]);
    }

    #[test]
    fn paged_read_stops_at_the_end_of_the_address_space() {
        let mut buffer = [0; 32];
        let start = MemoryAddress::new(u64::MAX - 15);
        let count = read_by_page(start, &mut buffer, 0x1000, |_, _| true);
        assert_eq!(count, 16);
    }

    #[test]
    fn data_sections_of_an_executable_file_are_images() {
        let region = |start, permissions, path: &str| MemoryRegion {
            memory_type: MemoryType::Mapped,
            backing: Some(path.into()),
            ..MemoryRegion::new(
                AddressRange::new(MemoryAddress::new(start), 0x1000).unwrap(),
                permissions,
            )
        };
        let mut regions = [
            region(0x1000, MemoryPermissions::READ_EXECUTE, "/lib/a.so"),
            region(0x2000, MemoryPermissions::READ_WRITE, "/lib/a.so"),
            region(0x3000, MemoryPermissions::READ, "/data/font"),
        ];
        mark_images(&mut regions);
        let types = regions.map(|region| region.memory_type);
        assert_eq!(
            types,
            [MemoryType::Image, MemoryType::Image, MemoryType::Mapped]
        );
    }
}
