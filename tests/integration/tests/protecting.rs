//! Changes the protection of the fixture's memory, and of no other process.

#![cfg(any(windows, target_os = "linux", target_os = "macos"))]

mod common;

use common::Fixture;
use memforge_core::Error;
use memforge_platform::native;
use memforge_protection::Protector;

#[cfg(target_os = "linux")]
#[test]
fn linux_reports_that_it_is_unsupported() {
    let fixture = Fixture::start();
    let identity = fixture.attach().process().identity();
    let error = Protector::open(native().as_ref(), &identity).err().unwrap();
    assert!(matches!(error, Error::Unsupported { .. }), "{error:?}");
}

#[cfg(any(windows, target_os = "macos"))]
mod changing {
    use memforge_core::{AddressRange, MemoryAddress, MemoryPermissions, ProcessMemory};

    use super::*;

    fn protection(memory: &dyn ProcessMemory, address: MemoryAddress) -> MemoryPermissions {
        let regions = memory.regions().unwrap();
        let region = regions.iter().find(|region| region.range.contains(address));
        region.unwrap().permissions
    }

    #[test]
    fn a_page_is_protected_and_restored() {
        let mut fixture = Fixture::start();
        let memory = native().attach_writable(fixture.pid()).unwrap();
        let identity = memory.process().identity();
        let protector = Protector::open(native().as_ref(), &identity).unwrap();
        let page_size = native()
            .attach_protectable(fixture.pid())
            .unwrap()
            .page_size();
        // A page that holds nothing but the buffer.
        let page = fixture.buffer.align_up(page_size).unwrap();
        let offset = page.offset_from(fixture.buffer).unwrap() as usize;
        let range = AddressRange::new(page, 1).unwrap();

        for requested in [MemoryPermissions::READ, MemoryPermissions::NONE] {
            let plan = protector.plan(range, requested, false).unwrap();
            assert_eq!(plan.range.size(), page_size);
            let id = protector.apply(&plan).unwrap();
            assert_eq!(protection(memory.as_ref(), page), requested);
            let next = plan.range.end();
            let neighbour = protection(memory.as_ref(), next);
            assert_eq!(neighbour, MemoryPermissions::READ_WRITE);
            // The system enforces it.
            let error = memory.write(page, &[1]).unwrap_err();
            assert!(matches!(error, Error::Unwritable { .. }), "{error:?}");
            let read = memory.read(page, &mut [0]);
            assert_eq!(read.is_ok(), requested.read, "{read:?}");

            protector.restore(id).unwrap();
            assert_eq!(
                protection(memory.as_ref(), page),
                MemoryPermissions::READ_WRITE
            );
            // The process can use the page again.
            fixture.write(offset, &[77]);
            assert_eq!(fixture.contents(offset, 1), [77]);
        }
    }

    #[test]
    fn an_exit_is_reported() {
        let mut fixture = Fixture::start();
        let identity = fixture.attach().process().identity();
        let protector = Protector::open(native().as_ref(), &identity).unwrap();
        let range = AddressRange::new(fixture.buffer, 0x8000).unwrap();
        fixture.stop();
        let error = protector
            .plan(range, MemoryPermissions::READ, false)
            .unwrap_err();
        assert!(matches!(error, Error::ProcessExited(_)), "{error:?}");
    }
}
