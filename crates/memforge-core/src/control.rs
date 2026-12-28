//! Cancellation and progress of a long operation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{Error, Result};

/// Stops an operation from another thread or a signal handler. Clones share state.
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

    /// Fails with [`Error::Cancelled`] once the token was cancelled.
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Work done so far, out of `total`. The unit depends on the operation.
    pub completed: u64,
    pub total: u64,
    /// Matches or changes found so far.
    pub found: u64,
}

/// How the caller follows and stops an operation. The default does neither.
#[derive(Default)]
pub struct Control<'a> {
    cancellation: CancellationToken,
    on_progress: Option<&'a mut dyn FnMut(Progress)>,
}

impl<'a> Control<'a> {
    pub fn new(cancellation: CancellationToken) -> Self {
        Self {
            cancellation,
            on_progress: None,
        }
    }

    /// Calls `on_progress` on the working thread, many times per second. The
    /// operation waits for it, so it should return quickly.
    #[must_use]
    pub fn with_progress(mut self, on_progress: &'a mut dyn FnMut(Progress)) -> Self {
        self.on_progress = Some(on_progress);
        self
    }

    pub fn cancellation(&self) -> &CancellationToken {
        &self.cancellation
    }

    pub fn report(&mut self, progress: Progress) {
        if let Some(on_progress) = &mut self.on_progress {
            on_progress(progress);
        }
    }
}
