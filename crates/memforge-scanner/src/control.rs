//! Cancellation and progress of a running scan.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use memforge_core::{Error, Result};

/// Stops a scan from another thread or a signal handler. Clones share state.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub(crate) fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanProgress {
    /// Work done so far, out of `total`. The unit depends on the kind of scan.
    pub completed: u64,
    pub total: u64,
    /// Matches found so far.
    pub matches: u64,
}

/// How the caller follows and stops a scan. The default does neither.
#[derive(Default)]
pub struct ScanControl<'a> {
    cancellation: CancellationToken,
    on_progress: Option<&'a mut dyn FnMut(ScanProgress)>,
}

impl<'a> ScanControl<'a> {
    pub fn new(cancellation: CancellationToken) -> Self {
        Self {
            cancellation,
            on_progress: None,
        }
    }

    /// Calls `on_progress` on the scanning thread, many times per second. The
    /// scan waits for it, so it should return quickly.
    #[must_use]
    pub fn with_progress(mut self, on_progress: &'a mut dyn FnMut(ScanProgress)) -> Self {
        self.on_progress = Some(on_progress);
        self
    }

    pub(crate) fn cancellation(&self) -> &CancellationToken {
        &self.cancellation
    }

    pub(crate) fn report(&mut self, progress: ScanProgress) {
        if let Some(on_progress) = &mut self.on_progress {
            on_progress(progress);
        }
    }
}
