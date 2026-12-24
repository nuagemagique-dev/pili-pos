//! The events for the one consumer. An event only says "read again", so the
//! same event is queued once and an unread link state is replaced: the queue
//! stays short when nobody reads it.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::types::ClientEvent;

#[derive(Debug, Default)]
pub(crate) struct EventQueue {
    queue: Mutex<VecDeque<ClientEvent>>,
    added: Notify,
}

impl EventQueue {
    pub(crate) fn push(&self, event: ClientEvent) {
        {
            let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(event, ClientEvent::Link { .. }) {
                queue.retain(|e| !matches!(e, ClientEvent::Link { .. }));
            }
            if queue.contains(&event) {
                return;
            }
            queue.push_back(event);
        }
        self.added.notify_one();
    }

    fn pop(&self) -> Option<ClientEvent> {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
    }

    /// Safe to cancel: an event leaves the queue only when it is returned.
    pub(crate) async fn next(&self, closed: &CancellationToken) -> ClientEvent {
        loop {
            if closed.is_cancelled() {
                return ClientEvent::Closed;
            }
            if let Some(event) = self.pop() {
                return event;
            }
            tokio::select! {
                () = self.added.notified() => {}
                () = closed.cancelled() => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn repeats_are_merged_and_the_last_link_state_wins() {
        let queue = EventQueue::default();
        let closed = CancellationToken::new();
        let link = |online| ClientEvent::Link {
            online,
            fdm_connected: true,
            training: false,
        };
        queue.push(link(true));
        queue.push(ClientEvent::TablesChanged);
        queue.push(ClientEvent::TablesChanged);
        queue.push(link(false));
        assert_eq!(queue.next(&closed).await, ClientEvent::TablesChanged);
        assert_eq!(queue.next(&closed).await, link(false));
        queue.push(ClientEvent::MenuChanged);
        closed.cancel();
        assert_eq!(queue.next(&closed).await, ClientEvent::Closed);
    }
}
