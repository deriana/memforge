//! Work on other threads.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use memforge_core::{CancellationToken, Control, Progress};

use crate::app::App;

/// Applies a result to the interface, on its thread.
type Apply = Box<dyn FnOnce(&mut App) + Send>;

pub enum Message {
    Progress(Progress),
    /// The task has ended, possibly with a panic.
    Done(Result<Apply, Box<dyn Any + Send>>),
    /// News about the attached process with the given number.
    Target(u64, Apply),
}

/// The operation that is running. There is at most one, so results always fit
/// the state they were started from.
pub struct Task {
    /// What it does, such as "scanning".
    pub label: &'static str,
    pub started: Instant,
    pub progress: Option<Progress>,
    pub token: CancellationToken,
    thread: JoinHandle<()>,
}

impl Task {
    /// Runs `work` on another thread and then `done` with its result here.
    pub fn start<T: Send + 'static>(
        label: &'static str,
        sender: Sender<Message>,
        work: impl FnOnce(&mut Control) -> T + Send + 'static,
        done: impl FnOnce(&mut App, T) + Send + 'static,
    ) -> Self {
        let token = CancellationToken::new();
        let cancellation = token.clone();
        let thread = std::thread::spawn(move || {
            let mut next = Instant::now();
            let mut report = |progress| {
                if Instant::now() >= next {
                    next = Instant::now() + Duration::from_millis(50);
                    // Without a receiver the interface has ended.
                    let _ = sender.send(Message::Progress(progress));
                }
            };
            let mut control = Control::new(cancellation).with_progress(&mut report);
            // A panic is passed on, or the interface would wait forever.
            let result = catch_unwind(AssertUnwindSafe(|| work(&mut control)));
            let apply =
                result.map(|value| Box::new(move |app: &mut App| done(app, value)) as Apply);
            let _ = sender.send(Message::Done(apply));
        });
        Self {
            label,
            started: Instant::now(),
            progress: None,
            token,
            thread,
        }
    }

    /// Cancels the work and waits until it has ended.
    pub fn stop(self) {
        self.token.cancel();
        let _ = self.thread.join();
    }
}
