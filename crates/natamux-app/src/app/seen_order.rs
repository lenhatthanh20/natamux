//! A remembered map (`view_rules::Entries`) that takes a whole task list of updates in one pass
//! (T-0438 B-S6): a lookup and a move to the end cost O(1), not a scan and a copy of the list. It
//! gives the same entries in the same order as the updates one after the other on a `Vec`.

use std::collections::{HashMap, VecDeque};

pub(super) struct Ordered<T> {
    /// The entries in their order; a moved or dropped entry leaves an empty slot.
    slots: Vec<Option<(String, T)>>,
    /// The slots of each id, oldest first. More than one only when the file held an id twice.
    at: HashMap<String, VecDeque<usize>>,
    /// Every slot before this one is empty.
    front: usize,
    live: usize,
}

impl<T: Clone> Ordered<T> {
    pub(super) fn new(entries: &[(String, T)]) -> Self {
        let mut at: HashMap<String, VecDeque<usize>> = HashMap::with_capacity(entries.len());
        for (index, (id, _)) in entries.iter().enumerate() {
            at.entry(id.clone()).or_default().push_back(index);
        }
        Ordered {
            slots: entries.iter().cloned().map(Some).collect(),
            at,
            front: 0,
            live: entries.len(),
        }
    }

    /// The value of the first entry of `id`, as a scan from the start finds it.
    pub(super) fn get(&self, id: &str) -> Option<&T> {
        let index = *self.at.get(id)?.front()?;
        let (_, value) = self.slots.get(index)?.as_ref()?;
        Some(value)
    }

    /// The id of the newest entry.
    pub(super) fn last_id(&self) -> Option<&str> {
        let (id, _) = self.slots.iter().rev().flatten().next()?;
        Some(id.as_str())
    }

    /// Adds an entry at the end.
    pub(super) fn push(&mut self, id: &str, value: T) {
        let index = self.slots.len();
        self.at.entry(id.to_owned()).or_default().push_back(index);
        self.slots.push(Some((id.to_owned(), value)));
        self.live += 1;
    }

    /// Drops the first entry of `id`.
    pub(super) fn remove_first(&mut self, id: &str) {
        let Some(indexes) = self.at.get_mut(id) else {
            return;
        };
        let index = indexes.pop_front();
        if indexes.is_empty() {
            self.at.remove(id);
        }
        if let Some(slot) = index.and_then(|index| self.slots.get_mut(index))
            && slot.take().is_some()
        {
            self.live -= 1;
        }
    }

    /// Drops every entry of `id` and adds one at the end.
    pub(super) fn put(&mut self, id: &str, value: T) {
        for index in self.at.remove(id).unwrap_or_default() {
            if let Some(slot) = self.slots.get_mut(index)
                && slot.take().is_some()
            {
                self.live -= 1;
            }
        }
        self.push(id, value);
    }

    /// Drops the oldest entries past `max`.
    pub(super) fn trim(&mut self, max: usize) {
        while self.live > max {
            let Some(slot) = self.slots.get_mut(self.front) else {
                break;
            };
            self.front += 1;
            let Some((id, _)) = slot.take() else {
                continue;
            };
            self.live -= 1;
            // The oldest slot of all is the oldest of its id.
            let emptied = self.at.get_mut(&id).is_some_and(|indexes| {
                indexes.pop_front();
                indexes.is_empty()
            });
            if emptied {
                self.at.remove(&id);
            }
        }
    }

    pub(super) fn into_entries(self) -> Vec<(String, T)> {
        self.slots.into_iter().flatten().collect()
    }
}
