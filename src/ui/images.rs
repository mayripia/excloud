use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use eframe::egui::TextureHandle;

const RETRY_AFTER: Duration = Duration::from_secs(20);

pub struct ImageCache {
    entries: HashMap<String, Entry>,
    order: VecDeque<String>,
    cap: usize,
}

enum Entry {
    Loading,
    Ready(TextureHandle),
    Failed(Instant),
}

impl Default for ImageCache {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            cap: 400,
        }
    }
}

impl ImageCache {
    pub fn get(&mut self, url: &str) -> Option<TextureHandle> {
        let texture = match self.entries.get(url) {
            Some(Entry::Ready(texture)) => texture.clone(),
            _ => return None,
        };
        self.touch(url);
        Some(texture)
    }

    pub fn is_known(&self, url: &str) -> bool {
        match self.entries.get(url) {
            Some(Entry::Failed(at)) => at.elapsed() < RETRY_AFTER,
            Some(_) => true,
            None => false,
        }
    }

    pub fn mark_loading(&mut self, url: &str) {
        self.entries.insert(url.to_string(), Entry::Loading);
        self.touch(url);
        self.evict();
    }

    pub fn insert(&mut self, url: &str, texture: TextureHandle) {
        self.entries.insert(url.to_string(), Entry::Ready(texture));
        self.touch(url);
        self.evict();
    }

    pub fn mark_failed(&mut self, url: &str) {
        self.entries
            .insert(url.to_string(), Entry::Failed(Instant::now()));
        self.touch(url);
        self.evict();
    }

    fn touch(&mut self, url: &str) {
        self.order.retain(|existing| existing != url);
        self.order.push_back(url.to_string());
    }

    fn evict(&mut self) {
        let mut attempts = self.order.len() * 2 + 8;
        while self.entries.len() > self.cap && attempts > 0 {
            attempts -= 1;
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if matches!(self.entries.get(&oldest), Some(Entry::Loading)) {
                self.order.push_back(oldest);
                continue;
            }
            self.entries.remove(&oldest);
        }
    }
}
