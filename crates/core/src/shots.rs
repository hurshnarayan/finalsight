use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{Error, Result};

pub(crate) const MAX_SHOTS: u8 = 10;
const DEBOUNCE: Duration = Duration::from_millis(700);

pub(crate) fn validate_capacity(max_shots: u8) -> Result<()> {
    if (1..=MAX_SHOTS).contains(&max_shots) {
        Ok(())
    } else {
        Err(Error::new(format!(
            "maxShots must be between 1 and {MAX_SHOTS}"
        )))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum AppendShot {
    Added,
    Duplicate,
}

/// Per-problem JPEGs in capture order, with a deadline the event loop can wait on.
pub struct ShotBuffer {
    shots: VecDeque<Arc<[u8]>>,
    capacity: usize,
    deadline: Option<Instant>,
}

impl ShotBuffer {
    pub fn new(max_shots: u8) -> Result<Self> {
        validate_capacity(max_shots)?;
        let capacity = usize::from(max_shots);
        Ok(Self {
            shots: VecDeque::with_capacity(capacity),
            capacity,
            deadline: None,
        })
    }

    pub fn shots(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        self.shots.iter().map(Arc::as_ref)
    }

    pub fn shot(&self, index: usize) -> Option<&[u8]> {
        self.shots.get(index).map(Arc::as_ref)
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn set_capacity(&mut self, max_shots: u8) -> Result<()> {
        validate_capacity(max_shots)?;
        let cap = usize::from(max_shots);
        self.capacity = cap;
        while self.shots.len() > cap {
            self.shots.pop_front();
        }
        Ok(())
    }

    pub(crate) fn frames(&self) -> impl Iterator<Item = &Arc<[u8]>> {
        self.shots.iter()
    }

    pub fn is_dirty(&self) -> bool {
        self.deadline.is_some()
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    pub fn append(&mut self, jpeg: Vec<u8>, now: Instant) -> AppendShot {
        if self.shots.back().is_some_and(|last| last.as_ref() == jpeg) {
            return AppendShot::Duplicate;
        }
        if self.shots.len() == self.capacity {
            self.shots.pop_front();
        }
        self.shots.push_back(jpeg.into());
        self.deadline = Some(now + DEBOUNCE);
        AppendShot::Added
    }

    pub fn drop_last(&mut self, now: Instant) -> bool {
        if self.shots.pop_back().is_none() {
            return false;
        }
        self.deadline = if self.shots.is_empty() {
            None
        } else {
            Some(now + DEBOUNCE)
        };
        true
    }

    pub fn remove_at(&mut self, index: usize, now: Instant) -> bool {
        if self.shots.remove(index).is_none() {
            return false;
        }
        self.deadline = if self.shots.is_empty() {
            None
        } else {
            Some(now + DEBOUNCE)
        };
        true
    }

    pub fn clear(&mut self) {
        self.shots.clear();
        self.deadline = None;
    }

    /// Consume the pending deadline when it is due. Retain the shots for later edits.
    pub fn take_due(&mut self, now: Instant) -> Option<Vec<Arc<[u8]>>> {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            return self.force_send();
        }
        None
    }

    /// Return an ordered snapshot and cancel the pending automatic send.
    pub fn force_send(&mut self) -> Option<Vec<Arc<[u8]>>> {
        self.deadline = None;
        if self.shots.is_empty() {
            return None;
        }
        Some(self.shots.iter().cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_rapid_captures_coalesce_into_one_ordered_request() {
        let mut shots = ShotBuffer::new(10).expect("create buffer");
        let start = Instant::now();
        for shot in 0..5 {
            let now = start + Duration::from_millis(u64::from(shot) * 100);
            assert!(shots.take_due(now).is_none());
            assert_eq!(shots.append(vec![shot], now), AppendShot::Added);
        }

        let due = start + Duration::from_millis(1100);
        assert!(shots.is_dirty());
        assert_eq!(shots.deadline(), Some(due));
        assert!(shots.take_due(due - Duration::from_millis(1)).is_none());
        let request = shots.take_due(due).expect("one request at the deadline");
        assert_eq!(
            request.iter().map(|shot| shot[0]).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4]
        );
        assert!(shots.take_due(due + DEBOUNCE).is_none());
        assert!(!shots.is_dirty());
        assert_eq!(shots.shots().len(), 5);
    }

    #[test]
    fn full_buffer_evicts_oldest_in_capture_order() {
        for capacity in [1, 3, 10] {
            let mut shots = ShotBuffer::new(capacity).expect("create buffer");
            let now = Instant::now();
            for shot in 0..12 {
                shots.append(vec![shot], now);
            }

            let retained: Vec<_> = shots.shots().map(|shot| shot[0]).collect();
            assert_eq!(retained, ((12 - capacity)..12).collect::<Vec<_>>());
        }
        assert!(ShotBuffer::new(0).is_err());
        assert!(ShotBuffer::new(11).is_err());
    }

    #[test]
    fn only_consecutive_matches_are_deduped_without_resetting_deadline() {
        let mut shots = ShotBuffer::new(10).expect("create buffer");
        let start = Instant::now();
        shots.append(vec![1], start);
        let next = start + Duration::from_millis(100);

        assert_eq!(shots.append(vec![1], next), AppendShot::Duplicate);
        assert_eq!(shots.deadline(), Some(start + DEBOUNCE));
        assert_eq!(shots.shots().len(), 1);
        shots.append(vec![2], next);
        assert_eq!(shots.append(vec![1], next), AppendShot::Added);
        assert_eq!(
            shots.shots().map(|shot| shot[0]).collect::<Vec<_>>(),
            [1, 2, 1]
        );
    }

    #[test]
    fn send_drop_and_clear_leave_no_stale_request() {
        let mut shots = ShotBuffer::new(10).expect("create buffer");
        let start = Instant::now();
        assert!(!shots.drop_last(start));
        assert!(shots.force_send().is_none());
        shots.append(vec![1], start);
        shots.append(vec![2], start);
        let request = shots.force_send().expect("force send");
        assert!(shots.take_due(start + DEBOUNCE).is_none());

        assert!(shots.remove_at(0, start));
        assert_eq!(shots.shot(0), Some([2].as_slice()));
        assert!(!shots.remove_at(5, start));
        shots.append(vec![1], start);

        let edit = start + DEBOUNCE;
        assert!(shots.drop_last(edit));
        assert_eq!(shots.shots().next(), Some([2].as_slice()));
        assert_eq!(shots.deadline(), Some(edit + DEBOUNCE));
        assert!(shots.drop_last(edit));
        assert!(!shots.is_dirty());
        shots.append(vec![3], edit);
        shots.clear();
        assert_eq!(shots.shots().len(), 0);
        assert!(shots.take_due(edit + DEBOUNCE).is_none());
        assert_eq!(request[1].as_ref(), [2]);
    }
}
