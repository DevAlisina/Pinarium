use serde::Serialize;
use serde_json::Value;
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

const CAPACITY: usize = 1024;

#[derive(Debug, Serialize)]
pub struct Event {
    pub cycle: u64,
    pub kind: &'static str,
    pub source: String,
    pub data: Value,
}

#[derive(Debug, Serialize)]
pub struct EventBatch {
    pub dropped: u64,
    pub events: Vec<Event>,
}

#[derive(Default)]
pub(crate) struct EventQueue {
    queue: VecDeque<Event>,
    dropped: u64,
}
pub(crate) type SharedEvents = Rc<RefCell<EventQueue>>;

impl EventQueue {
    pub fn push(&mut self, cycle: u64, kind: &'static str, source: impl Into<String>, data: Value) {
        if self.queue.len() == CAPACITY {
            self.queue.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
        self.queue.push_back(Event { cycle, kind, source: source.into(), data });
    }

    pub fn take(&mut self) -> EventBatch {
        EventBatch { dropped: std::mem::take(&mut self.dropped), events: self.queue.drain(..).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queue_reports_overflow_and_drains() {
        let mut q = EventQueue::default();
        for t in 0..1030 { q.push(t, "test", "source", Value::Null); }
        let batch = q.take();
        assert_eq!(batch.dropped, 6);
        assert_eq!(batch.events.len(), 1024);
        assert_eq!(batch.events[0].cycle, 6);
        assert!(q.take().events.is_empty());
    }
}
