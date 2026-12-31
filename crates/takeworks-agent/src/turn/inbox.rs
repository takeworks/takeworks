//! Messages for an agent that is already working.

use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

/// Takes messages while a turn runs. Once the agent may rest, it takes none.
#[derive(Debug, Default)]
pub struct Inbox {
    state: Mutex<State>,
    changed: Notify,
}

#[derive(Debug, Default)]
struct State {
    waiting: Vec<String>,
    holds: usize,
    is_closed: bool,
}

impl Inbox {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hands the agent a message. False: it rests already.
    pub fn send(&self, text: String) -> bool {
        let mut state = self.state();
        if !state.is_closed {
            state.waiting.push(text);
        }
        let is_taken = !state.is_closed;
        drop(state);
        self.changed.notify_one();
        is_taken
    }

    /// Keeps the agent from resting, because a message will follow. False: it rests already.
    pub fn hold(&self) -> bool {
        let mut state = self.state();
        state.holds += usize::from(!state.is_closed);
        !state.is_closed
    }

    /// Ends one [`Self::hold`].
    pub fn release(&self) {
        let mut state = self.state();
        state.holds = state.holds.saturating_sub(1);
        drop(state);
        self.changed.notify_one();
    }

    /// From now on nobody can reach the agent.
    pub(super) fn close(&self) {
        self.state().is_closed = true;
    }

    /// The messages that came in, without waiting.
    pub(super) fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.state().waiting)
    }

    /// Waits until there are messages, or until the agent may rest: then it is closed and the answer is empty.
    pub(super) async fn next(&self) -> Vec<String> {
        loop {
            {
                let mut state = self.state();
                if !state.waiting.is_empty() || state.holds == 0 {
                    state.is_closed |= state.waiting.is_empty();
                    return std::mem::take(&mut state.waiting);
                }
            }
            self.changed.notified().await;
        }
    }

    /// Waits for messages, without letting the agent rest.
    pub(super) async fn message(&self) -> Vec<String> {
        loop {
            let waiting = self.take();
            if !waiting.is_empty() {
                return waiting;
            }
            self.changed.notified().await;
        }
    }
}
