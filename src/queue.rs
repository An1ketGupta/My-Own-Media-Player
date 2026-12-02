//! Application-owned play queue policy for M4. Pure state: no engine, storage or filesystem.
//!
//! The engine only ever holds the current item, so queue advancement happens here alone.
use std::collections::HashSet;
use std::path::PathBuf;

/// Upper bound on queue entries, matching the playlist import limit.
pub const MAX_ENTRIES: usize = 10_000;

/// Stable per-entry identity. The same media may appear in several entries.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EntryId(pub u64);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Repeat {
    #[default]
    Off,
    One,
    All,
}
impl Repeat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::One => "one",
            Self::All => "all",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "off" => Self::Off,
            "one" => Self::One,
            "all" => Self::All,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: EntryId,
    pub path: PathBuf,
    /// The last attempt to load this entry failed.
    pub failed: bool,
}

/// What the controller should do after a queue decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Advance {
    /// Open this entry and play.
    Play(EntryId),
    /// Reload the same entry from zero (Repeat One after natural EOF).
    Replay(EntryId),
    /// No neighbor in that direction: keep the current selection.
    Boundary,
    /// Natural end of the final entry with no repeat: enter Ended.
    Ended,
    /// Every candidate failed during this advancement cycle: stop advancing.
    Exhausted,
}

/// Result of removing an entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Removal {
    NotFound,
    /// A non-active entry was removed; playback is unaffected.
    Inactive,
    /// The active entry was removed and this neighbor is now active.
    Replaced(EntryId),
    /// The queue became empty: stop.
    Emptied,
}

#[derive(Clone, Debug, Default)]
pub struct Queue {
    entries: Vec<Entry>,
    active: Option<EntryId>,
    repeat: Repeat,
    next_id: u64,
    /// Entries tried and failed in the current advancement cycle.
    attempts: HashSet<EntryId>,
}

impl Queue {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn active(&self) -> Option<EntryId> {
        self.active
    }
    pub fn active_entry(&self) -> Option<&Entry> {
        self.active.and_then(|id| self.entry(id))
    }
    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }
    pub fn position(&self, id: EntryId) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }
    pub fn repeat(&self) -> Repeat {
        self.repeat
    }
    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.repeat = repeat;
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    fn allocate(&mut self, path: PathBuf) -> Entry {
        self.next_id += 1;
        Entry {
            id: EntryId(self.next_id),
            path,
            failed: false,
        }
    }

    /// Replace the queue and make the first entry active. Excess paths beyond the bound are
    /// dropped; the return value reports how many were accepted.
    pub fn replace(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> usize {
        self.entries.clear();
        self.attempts.clear();
        self.active = None;
        let accepted = self.append(paths);
        self.active = self.entries.first().map(|entry| entry.id);
        accepted
    }

    /// Append without changing the active entry. Returns the number accepted.
    pub fn append(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> usize {
        let mut accepted = 0;
        for path in paths {
            if self.entries.len() >= MAX_ENTRIES {
                break;
            }
            let entry = self.allocate(path);
            self.entries.push(entry);
            accepted += 1;
        }
        accepted
    }

    /// Restore entries with existing IDs (from storage). Invalid active IDs are dropped.
    pub fn restore(
        &mut self,
        entries: Vec<(EntryId, PathBuf)>,
        active: Option<EntryId>,
        repeat: Repeat,
    ) {
        self.entries = entries
            .into_iter()
            .take(MAX_ENTRIES)
            .map(|(id, path)| Entry {
                id,
                path,
                failed: false,
            })
            .collect();
        let mut seen = HashSet::new();
        self.entries.retain(|entry| seen.insert(entry.id));
        self.next_id = self
            .entries
            .iter()
            .map(|entry| entry.id.0)
            .max()
            .unwrap_or(0);
        self.active = active.filter(|id| self.entry(*id).is_some());
        self.repeat = repeat;
        self.attempts.clear();
    }

    /// Explicit selection, e.g. double-click in the queue. Starts a new advancement cycle.
    pub fn select(&mut self, id: EntryId) -> bool {
        if self.entry(id).is_none() {
            return false;
        }
        self.active = Some(id);
        self.attempts.clear();
        true
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.active = None;
        self.attempts.clear();
    }

    /// Explicit Next. Repeat All wraps; Repeat One still moves to the neighbor.
    pub fn select_next(&mut self) -> Advance {
        self.attempts.clear();
        self.step(1, true)
    }

    /// Explicit Previous: always the previous entry, never a restart shortcut.
    pub fn select_previous(&mut self) -> Advance {
        self.attempts.clear();
        self.step(-1, true)
    }

    fn neighbor(&self, from: usize, direction: isize, wrap: bool) -> Option<usize> {
        let len = self.entries.len() as isize;
        let next = from as isize + direction;
        if (0..len).contains(&next) {
            Some(next as usize)
        } else if wrap && len > 0 {
            Some(next.rem_euclid(len) as usize)
        } else {
            None
        }
    }

    fn step(&mut self, direction: isize, explicit: bool) -> Advance {
        let Some(current) = self.active.and_then(|id| self.position(id)) else {
            return match self.entries.first() {
                Some(entry) if explicit => {
                    self.active = Some(entry.id);
                    Advance::Play(entry.id)
                }
                _ => Advance::Boundary,
            };
        };
        let wrap = self.repeat == Repeat::All;
        match self.neighbor(current, direction, wrap) {
            Some(index) => {
                let id = self.entries[index].id;
                self.active = Some(id);
                Advance::Play(id)
            }
            None => Advance::Boundary,
        }
    }

    /// Natural EOF of the active entry. Clears the advancement cycle (the item played).
    pub fn natural_end(&mut self) -> Advance {
        self.attempts.clear();
        let Some(id) = self.active else {
            return Advance::Ended;
        };
        if self.repeat == Repeat::One {
            return Advance::Replay(id);
        }
        match self.step(1, false) {
            Advance::Boundary => Advance::Ended,
            other => other,
        }
    }

    /// The active entry played successfully: end the advancement cycle.
    pub fn loaded(&mut self, id: EntryId) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.failed = false;
        }
        if self.active == Some(id) {
            self.attempts.clear();
        }
    }

    /// The active entry failed to load. Try the next untried candidate once; Repeat All may
    /// wrap, Repeat One never retries the failed item. Terminates after at most `len` attempts.
    pub fn failed(&mut self, id: EntryId) -> Advance {
        if self.active != Some(id) {
            return Advance::Boundary;
        }
        let Some(current) = self.position(id) else {
            return Advance::Exhausted;
        };
        self.entries[current].failed = true;
        self.attempts.insert(id);
        let wrap = self.repeat == Repeat::All;
        let mut index = current;
        for _ in 0..self.entries.len() {
            match self.neighbor(index, 1, wrap) {
                Some(next) => {
                    index = next;
                    let candidate = self.entries[index].id;
                    if !self.attempts.contains(&candidate) {
                        self.active = Some(candidate);
                        return Advance::Play(candidate);
                    }
                }
                None => break,
            }
        }
        Advance::Exhausted
    }

    /// Remove an entry. Removing the active entry selects its former next neighbor, otherwise
    /// its previous neighbor. Never touches the media file.
    pub fn remove(&mut self, id: EntryId) -> Removal {
        let Some(index) = self.position(id) else {
            return Removal::NotFound;
        };
        self.entries.remove(index);
        self.attempts.remove(&id);
        if self.active != Some(id) {
            return Removal::Inactive;
        }
        let replacement = self
            .entries
            .get(index)
            .or_else(|| index.checked_sub(1).and_then(|i| self.entries.get(i)))
            .map(|entry| entry.id);
        self.active = replacement;
        match replacement {
            Some(id) => Removal::Replaced(id),
            None => Removal::Emptied,
        }
    }

    /// Move an entry to `to` (clamped). The active entry ID is preserved.
    pub fn move_entry(&mut self, id: EntryId, to: usize) -> bool {
        let Some(from) = self.position(id) else {
            return false;
        };
        let entry = self.entries.remove(from);
        let to = to.min(self.entries.len());
        self.entries.insert(to, entry);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(names: &[&str]) -> Queue {
        let mut queue = Queue::default();
        queue.replace(names.iter().map(PathBuf::from));
        queue
    }
    fn ids(queue: &Queue) -> Vec<EntryId> {
        queue.entries().iter().map(|e| e.id).collect()
    }

    #[test]
    fn duplicates_have_distinct_entries_and_boundaries_are_quiet() {
        let mut q = queue(&["a.mp4", "a.mp4", "b.mp4"]);
        let all = ids(&q);
        assert_eq!(all.len(), 3);
        assert_ne!(all[0], all[1]);
        assert_eq!(q.active(), Some(all[0]));
        assert_eq!(q.select_previous(), Advance::Boundary);
        assert_eq!(q.active(), Some(all[0]));
        assert_eq!(q.select_next(), Advance::Play(all[1]));
        assert_eq!(q.select_next(), Advance::Play(all[2]));
        assert_eq!(q.select_next(), Advance::Boundary);
        assert_eq!(
            q.select_previous(),
            Advance::Play(all[1]),
            "previous never restarts"
        );
    }

    #[test]
    fn natural_end_follows_repeat_modes() {
        let mut q = queue(&["a", "b"]);
        let all = ids(&q);
        assert_eq!(q.natural_end(), Advance::Play(all[1]));
        assert_eq!(q.natural_end(), Advance::Ended);
        q.set_repeat(Repeat::One);
        assert_eq!(q.natural_end(), Advance::Replay(all[1]));
        assert_eq!(
            q.select_next(),
            Advance::Boundary,
            "explicit Next still moves, none left"
        );
        q.set_repeat(Repeat::All);
        assert_eq!(q.natural_end(), Advance::Play(all[0]));
        assert_eq!(
            q.select_previous(),
            Advance::Play(all[1]),
            "Repeat All wraps explicit Previous"
        );
        assert_eq!(q.select_next(), Advance::Play(all[0]));
    }

    #[test]
    fn failures_try_each_candidate_once_and_terminate() {
        for repeat in [Repeat::Off, Repeat::One, Repeat::All] {
            let mut q = queue(&["bad1", "bad2", "bad3"]);
            q.set_repeat(repeat);
            let mut current = q.active().unwrap();
            let mut steps = 0;
            loop {
                steps += 1;
                assert!(steps <= 3, "advancement must be bounded ({repeat:?})");
                match q.failed(current) {
                    Advance::Play(next) => current = next,
                    Advance::Exhausted => break,
                    other => panic!("{other:?}"),
                }
            }
            assert!(q.entries().iter().all(|e| e.failed));
        }
        // Without wrap, failures at the end stop even if earlier items are untried.
        let mut q = queue(&["good", "bad"]);
        let all = ids(&q);
        q.select_next();
        assert_eq!(q.failed(all[1]), Advance::Exhausted);
        // Repeat All wraps to the untried first entry; success clears the cycle.
        q.set_repeat(Repeat::All);
        q.select(all[1]);
        assert_eq!(q.failed(all[1]), Advance::Play(all[0]));
        q.loaded(all[0]);
        assert!(!q.entry(all[0]).unwrap().failed);
        assert_eq!(q.failed(all[1]), Advance::Boundary, "stale failure ignored");
    }

    #[test]
    fn removing_active_selects_next_then_previous_then_empties() {
        let mut q = queue(&["a", "b", "c"]);
        let all = ids(&q);
        assert_eq!(q.remove(all[1]), Removal::Inactive);
        assert_eq!(q.remove(all[0]), Removal::Replaced(all[2]));
        assert_eq!(q.remove(EntryId(999)), Removal::NotFound);
        q.append([PathBuf::from("d")]);
        let d = ids(&q)[1];
        q.select(d);
        assert_eq!(
            q.remove(d),
            Removal::Replaced(all[2]),
            "active last entry -> previous"
        );
        assert_eq!(q.remove(all[2]), Removal::Emptied);
        assert!(q.is_empty() && q.active().is_none());
    }

    #[test]
    fn reorder_preserves_active_identity_and_bounds() {
        let mut q = queue(&["a", "b", "c"]);
        let all = ids(&q);
        q.select(all[1]);
        assert!(q.move_entry(all[1], 99));
        assert_eq!(ids(&q), vec![all[0], all[2], all[1]]);
        assert_eq!(q.active(), Some(all[1]));
        assert!(q.move_entry(all[1], 0));
        assert_eq!(ids(&q), vec![all[1], all[0], all[2]]);
        assert!(!q.move_entry(EntryId(42), 0));
        let accepted = q.append(std::iter::repeat_n(PathBuf::from("x"), MAX_ENTRIES));
        assert_eq!(accepted, MAX_ENTRIES - 3);
        assert_eq!(q.len(), MAX_ENTRIES);
    }

    #[test]
    fn restore_validates_active_and_duplicate_ids() {
        let mut q = Queue::default();
        q.restore(
            vec![
                (EntryId(5), "a".into()),
                (EntryId(5), "dup".into()),
                (EntryId(9), "b".into()),
            ],
            Some(EntryId(77)),
            Repeat::All,
        );
        assert_eq!(q.len(), 2);
        assert_eq!(q.active(), None);
        assert_eq!(q.repeat(), Repeat::All);
        q.append([PathBuf::from("c")]);
        assert_eq!(
            q.entries()[2].id,
            EntryId(10),
            "new IDs never collide with restored ones"
        );
        assert_eq!(Repeat::parse("one"), Some(Repeat::One));
        assert_eq!(Repeat::parse("bogus"), None);
    }
}
