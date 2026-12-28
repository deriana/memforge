//! The JSON output, which is described in `docs/cli.md`.
//!
//! Addresses and scanned values are strings, because many JSON readers cannot
//! hold every 64-bit number.

use memforge_app::WatchEvent;
use memforge_core::{
    AddressRange, Error, IdentityMatch, MemoryRegion, ProcessInfo, RegionChanges, Support,
};
use memforge_scanner::ScanStatistics;
use memforge_snapshot::{SnapshotComparison, SnapshotInfo, SnapshotMetadata};
use serde_json::{Value, json};

pub fn error_kind(error: &Error) -> &'static str {
    match error {
        Error::PermissionDenied { .. } => "permission_denied",
        Error::ProcessNotFound(_) => "process_not_found",
        Error::ProcessExited(_) => "process_exited",
        Error::ProcessMismatch { .. } => "process_mismatch",
        Error::Unsupported { .. } => "unsupported",
        Error::Unreadable(_) => "unreadable",
        Error::Unwritable { .. } => "unwritable",
        Error::PartialWrite { .. } => "partial_write",
        Error::ProtectionUnchanged { .. } => "protection_unchanged",
        Error::InvalidInput(_) => "invalid_input",
        Error::InvalidFile(_) => "invalid_file",
        Error::LimitExceeded(_) => "limit_exceeded",
        Error::Cancelled => "cancelled",
        _ => "system",
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn process(process: &ProcessInfo) -> Value {
    json!({
        "pid": process.pid.get(),
        "parent_pid": process.parent_pid.map(|pid| pid.get()),
        "name": process.name,
        "path": process.path,
        "architecture": process.architecture.map(|architecture| architecture.to_string()),
        "owner": process.owner,
        "start_time": process.start_time.map(|time| time.to_string()),
    })
}

pub fn support(support: &Support) -> Value {
    match support {
        Support::Available { backend } => json!({ "status": "available", "backend": backend }),
        Support::Restricted { backend, condition } => {
            json!({ "status": "restricted", "backend": backend, "condition": condition })
        }
        Support::Unsupported { reason } => json!({ "status": "unsupported", "reason": reason }),
    }
}

pub fn range(range: AddressRange) -> Value {
    json!({
        "start": range.start().to_string(),
        "end": range.end().to_string(),
        "size": range.size(),
    })
}

pub fn region(region: &MemoryRegion) -> Value {
    json!({
        "range": range(region.range),
        "state": region.state.to_string(),
        "type": region.memory_type.to_string(),
        "permissions": region.permissions.to_string(),
        "initial_permissions": region.initial_permissions.map(|initial| initial.to_string()),
        "copy_on_write": region.copy_on_write,
        "guarded": region.guarded,
        "shared": region.shared,
        "backing": region.backing,
        "label": region.label,
    })
}

pub fn regions(regions: &[MemoryRegion]) -> Value {
    regions.iter().map(region).collect()
}

pub fn region_changes(changes: &RegionChanges) -> Value {
    let altered: Vec<Value> = changes
        .altered
        .iter()
        .map(|(before, after)| json!({ "before": region(before), "after": region(after) }))
        .collect();
    json!({
        "added": regions(&changes.added),
        "removed": regions(&changes.removed),
        "altered": altered,
    })
}

pub fn statistics(statistics: ScanStatistics) -> Value {
    json!({
        "bytes_read": statistics.bytes_read,
        "bytes_unreadable": statistics.bytes_unreadable,
        "duration_ms": statistics.duration.as_secs_f64() * 1000.0,
    })
}

pub fn event(event: &WatchEvent) -> Value {
    match event {
        WatchEvent::Exited => json!({ "event": "exited" }),
        WatchEvent::Restarted(info) => json!({ "event": "restarted", "process": process(info) }),
        WatchEvent::MetadataChanged { before, after } => json!({
            "event": "metadata_changed",
            "before": process(before),
            "after": process(after),
        }),
        WatchEvent::RegionsChanged(changes) => json!({
            "event": "regions_changed",
            "regions": region_changes(changes),
        }),
    }
}

fn metadata(metadata: &SnapshotMetadata, with_regions: bool) -> Value {
    let mut value = json!({
        "format_version": metadata.format_version,
        "timestamp": metadata.timestamp,
        "process": process(&metadata.process),
        "operating_system": metadata.operating_system,
        "byte_order": if metadata.big_endian { "big" } else { "little" },
        "region_count": metadata.captured_regions.len(),
    });
    if with_regions {
        value["regions"] = regions(&metadata.captured_regions);
    }
    value
}

pub fn snapshot(info: &SnapshotInfo, with_regions: bool) -> Value {
    json!({
        "metadata": metadata(&info.metadata, with_regions),
        "captured_bytes": info.captured_bytes,
        "integrity_hash": info.integrity_hash.to_string(),
    })
}

pub fn comparison(comparison: &SnapshotComparison) -> Value {
    let changes: Vec<Value> = comparison
        .changes
        .iter()
        .map(|change| {
            json!({
                "range": range(change.range),
                "old": hex(&change.old),
                "new": hex(&change.new),
            })
        })
        .collect();
    json!({
        "old": snapshot(&comparison.old, false),
        "new": snapshot(&comparison.new, false),
        "same_process": match comparison.process {
            IdentityMatch::Same => Some(true),
            IdentityMatch::Different => Some(false),
            IdentityMatch::Unverifiable => None,
        },
        "bytes_compared": comparison.bytes_compared,
        "bytes_changed": comparison.bytes_changed,
        "bytes_unchanged": comparison.bytes_unchanged(),
        "bytes_only_in_old": comparison.bytes_only_in_old,
        "bytes_only_in_new": comparison.bytes_only_in_new,
        "change_count": comparison.change_count,
        "changes": changes,
        "regions": region_changes(&comparison.regions),
    })
}
