//! Ctrl+C.

use std::sync::{Mutex, PoisonError};

use memforge_core::{CancellationToken, Error, Result};

/// The token of the operation that is running, if there is one.
static RUNNING: Mutex<Option<CancellationToken>> = Mutex::new(None);

fn set(token: Option<CancellationToken>) {
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = token;
}

/// Makes Ctrl+C cancel the running operation, which then cleans up. If nothing
/// is running, such as while waiting for input, the program ends.
pub fn install() -> Result<()> {
    ctrlc::set_handler(|| {
        let running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        match &*running {
            Some(token) => token.cancel(),
            None => std::process::exit(130),
        }
    })
    .map_err(|error| Error::os("handle Ctrl+C", std::io::Error::other(error)))
}

/// Runs an operation that Ctrl+C can cancel.
pub fn cancellable<T>(operation: impl FnOnce(CancellationToken) -> Result<T>) -> Result<T> {
    let token = CancellationToken::new();
    set(Some(token.clone()));
    let result = operation(token);
    set(None);
    result
}
