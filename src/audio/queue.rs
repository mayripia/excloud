use crate::api::models::TrackRef;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

pub struct Queue {
    items: Vec<TrackRef>,
    order: Vec<usize>,
    pos: usize,
    history: Vec<usize>,
    hist_pos: usize,
    pub shuffle: bool,
    pub repeat: RepeatMode,
}

impl Default for Queue {
    fn default() -> Self {
        Self::new()
    }
}

impl Queue {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            order: Vec::new(),
            pos: 0,
            history: Vec::new(),
            hist_pos: 0,
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    }

    pub fn set_items(&mut self, items: Vec<TrackRef>) {
        self.order = (0..items.len()).collect();
        if self.shuffle {
            fastrand::shuffle(&mut self.order);
        }
        self.items = items;
        self.pos = 0;
        self.history.clear();
        self.hist_pos = 0;
    }

    pub fn clear(&mut self) {
        self.set_items(Vec::new());
        self.shuffle = false;
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn items(&self) -> &[TrackRef] {
        &self.items
    }

    pub fn current(&self) -> Option<&TrackRef> {
        self.order.get(self.pos).and_then(|&i| self.items.get(i))
    }

    pub fn current_item_index(&self) -> Option<usize> {
        self.order.get(self.pos).copied()
    }

    pub fn start(&mut self) -> Option<&TrackRef> {
        if self.items.is_empty() {
            return None;
        }
        self.pos = 0;
        let item = self.order[0];
        self.history.clear();
        self.history.push(item);
        self.hist_pos = 0;
        self.current()
    }

    pub fn play_at(&mut self, item_index: usize) -> Option<&TrackRef> {
        if item_index >= self.items.len() {
            return None;
        }
        let pos = self.order.iter().position(|&i| i == item_index)?;
        self.pos = pos;
        self.history.clear();
        self.history.push(item_index);
        self.hist_pos = 0;
        self.current()
    }

    pub fn play_track(&mut self, track: TrackRef) -> Option<&TrackRef> {
        let index = match self.items.iter().position(|item| item.id == track.id) {
            Some(index) => index,
            None => {
                self.items.push(track);
                let index = self.items.len() - 1;
                self.order.push(index);
                index
            }
        };
        self.play_at(index)
    }

    pub fn advance(&mut self) -> Option<&TrackRef> {
        if self.items.is_empty() {
            return None;
        }
        if self.repeat == RepeatMode::One {
            return self.current();
        }
        if self.pos + 1 < self.order.len() {
            self.pos += 1;
        } else if self.repeat == RepeatMode::All {
            self.new_cycle();
        } else {
            return None;
        }
        let item = self.order[self.pos];
        self.history.truncate(self.hist_pos + 1);
        self.history.push(item);
        self.hist_pos = self.history.len() - 1;
        self.current()
    }

    // Manual "next" ignores repeat-one and wraps around like repeat-all.
    pub fn skip(&mut self) -> Option<&TrackRef> {
        if self.items.is_empty() {
            return None;
        }
        if self.pos + 1 < self.order.len() {
            self.pos += 1;
        } else {
            self.new_cycle();
        }
        let item = self.order[self.pos];
        self.history.truncate(self.hist_pos + 1);
        self.history.push(item);
        self.hist_pos = self.history.len() - 1;
        self.current()
    }

    fn new_cycle(&mut self) {
        let last = self.order.get(self.pos).copied();
        if self.shuffle {
            fastrand::shuffle(&mut self.order);
            if self.order.len() > 1 && Some(self.order[0]) == last {
                let swap = 1 + fastrand::usize(..self.order.len() - 1);
                self.order.swap(0, swap);
            }
        }
        self.pos = 0;
    }

    pub fn go_back(&mut self) -> Option<&TrackRef> {
        if self.items.is_empty() {
            return None;
        }
        if self.hist_pos > 0 {
            self.hist_pos -= 1;
            let item = self.history[self.hist_pos];
            if let Some(pos) = self.order.iter().position(|&i| i == item) {
                self.pos = pos;
            }
            return self.current();
        }
        if self.repeat == RepeatMode::All {
            self.pos = self.order.len().saturating_sub(1);
            let item = self.order.get(self.pos).copied()?;
            self.history.clear();
            self.history.push(item);
            self.hist_pos = 0;
            return self.current();
        }
        None
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        if self.items.is_empty() {
            return;
        }
        if on {
            let current = self.current_item_index();
            self.order = (0..self.items.len()).collect();
            fastrand::shuffle(&mut self.order);
            if let Some(current) = current {
                if let Some(pos) = self.order.iter().position(|&i| i == current) {
                    self.order.swap(0, pos);
                }
            }
            self.pos = 0;
        } else {
            let current = self.current_item_index();
            self.order = (0..self.items.len()).collect();
            self.pos = current.unwrap_or(0);
        }
    }

    pub fn up_next(&self) -> Option<&TrackRef> {
        let next = self.order.get(self.pos + 1)?;
        self.items.get(*next)
    }

    /// Upcoming playback order starting from the current track.
    pub fn ordered_from_current(&self, limit: usize) -> Vec<(usize, TrackRef)> {
        self.order
            .iter()
            .skip(self.pos)
            .take(limit)
            .filter_map(|&index| self.items.get(index).map(|track| (index, track.clone())))
            .collect()
    }

    pub fn contains(&self, track_id: u64) -> bool {
        self.items.iter().any(|t| t.id == track_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: u64) -> TrackRef {
        TrackRef {
            id,
            ..Default::default()
        }
    }

    #[test]
    fn shuffle_covers_every_track_once() {
        let mut queue = Queue::new();
        queue.set_items((1..=2000).map(track).collect());
        queue.set_shuffle(true);
        let mut seen = Vec::new();
        seen.push(queue.start().unwrap().id);
        while let Some(t) = queue.advance() {
            seen.push(t.id);
        }
        assert_eq!(seen.len(), 2000);
        let mut unique = seen.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 2000);
    }

    #[test]
    fn repeat_all_starts_new_cycle() {
        let mut queue = Queue::new();
        queue.set_items((1..=5).map(track).collect());
        queue.repeat = RepeatMode::All;
        queue.start();
        for _ in 0..4 {
            queue.advance().unwrap();
        }
        let last = queue.current().unwrap().id;
        let next = queue.advance().unwrap().id;
        assert_ne!(last, next);
    }

    #[test]
    fn history_walks_back() {
        let mut queue = Queue::new();
        queue.set_items((1..=4).map(track).collect());
        queue.start();
        let first = queue.current().unwrap().id;
        queue.advance().unwrap();
        let second = queue.current().unwrap().id;
        queue.advance().unwrap();
        assert_eq!(queue.go_back().unwrap().id, second);
        assert_eq!(queue.go_back().unwrap().id, first);
        assert!(queue.go_back().is_none());
    }

    #[test]
    fn disabling_shuffle_keeps_current() {
        let mut queue = Queue::new();
        queue.set_items((1..=10).map(track).collect());
        queue.set_shuffle(true);
        queue.start();
        queue.advance().unwrap();
        let current = queue.current().unwrap().id;
        queue.set_shuffle(false);
        assert_eq!(queue.current().unwrap().id, current);
    }

    #[test]
    fn manual_skip_ignores_repeat_one() {
        let mut queue = Queue::new();
        queue.set_items((1..=3).map(track).collect());
        queue.repeat = RepeatMode::One;
        queue.start();
        let first = queue.current().unwrap().id;
        let next = queue.skip().unwrap().id;
        assert_ne!(first, next);
        queue.skip().unwrap();
        let wrapped = queue.skip().unwrap().id;
        assert_eq!(wrapped, first);
    }
}
