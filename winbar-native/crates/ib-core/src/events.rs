//! Typed application events delivered to the UI-thread event loop.
#![allow(dead_code)]

use std::collections::VecDeque;

/// Immutable events processed sequentially on the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    WindowCreated {
        hwnd: isize,
        dpi: u32,
    },
    DpiChanged {
        hwnd: isize,
        dpi: u32,
        width: i32,
        height: i32,
    },
    WorkerStarted {
        name: String,
    },
    WorkerStopped {
        name: String,
    },
    WorkerFailed {
        name: String,
        message: String,
    },
    CloseRequested,
    ShutdownComplete,
}

/// Bounded FIFO event queue preventing unbounded memory growth if producers spike.
#[derive(Debug)]
pub struct EventQueue {
    items: VecDeque<AppEvent>,
    capacity: usize,
    dropped: u64,
}

impl EventQueue {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "EventQueue capacity must be > 0");
        Self {
            items: VecDeque::with_capacity(capacity.min(64)),
            capacity,
            dropped: 0,
        }
    }

    /// Pushes an event; returns `false` if the queue is full and the event was dropped.
    pub fn push(&mut self, event: AppEvent) -> bool {
        if self.items.len() >= self.capacity {
            self.dropped += 1;
            return false;
        }
        self.items.push_back(event);
        true
    }

    pub fn pop(&mut self) -> Option<AppEvent> {
        self.items.pop_front()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn dropped_count(&self) -> u64 {
        self.dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_queue_enforces_bound_and_fifo_order() {
        let mut q = EventQueue::new(2);
        assert!(q.push(AppEvent::WorkerStarted {
            name: "a".to_owned()
        }));
        assert!(q.push(AppEvent::WorkerStarted {
            name: "b".to_owned()
        }));
        assert!(!q.push(AppEvent::CloseRequested));
        assert_eq!(q.dropped_count(), 1);
        assert_eq!(q.len(), 2);
        assert_eq!(
            q.pop(),
            Some(AppEvent::WorkerStarted {
                name: "a".to_owned()
            })
        );
        assert_eq!(
            q.pop(),
            Some(AppEvent::WorkerStarted {
                name: "b".to_owned()
            })
        );
        assert!(q.is_empty());
    }
}
