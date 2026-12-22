//! Application-owned play queue policy for M4. Pure state: no engine, storage or filesystem.
//!
//! The engine only ever holds the current item, so queue advancement happens here alone.
use crate::media_files::natural_order;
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

/// One-time orders for the queue list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SortBy {
    Name,
    NameReversed,
    /// Folder first, then name.
    Folder,
    /// File type first, then name.
    Type,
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
    /// Play order while shuffle is on: every entry exactly once. Empty when shuffle is off.
    order: Vec<EntryId>,
    shuffle: bool,
    random: u64,
    /// Changes whenever entries are added, removed or moved.
    revision: u64,
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .to_lowercase()
}

impl Queue {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Positions of the entries whose file name contains every word of `text`, ignoring case.
    pub fn matching(&self, text: &str) -> Vec<usize> {
        let text = text.to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let name = file_name(&entry.path);
                words.iter().all(|word| name.contains(word))
            })
            .map(|(index, _)| index)
            .collect()
    }
    /// Reorder the list once. The active entry keeps playing and a shuffled play order stays.
    pub fn sort(&mut self, by: SortBy) {
        self.revision += 1;
        let mut keyed: Vec<_> = std::mem::take(&mut self.entries)
            .into_iter()
            .map(|entry| {
                let group = match by {
                    SortBy::Name | SortBy::NameReversed => String::new(),
                    SortBy::Folder => entry
                        .path
                        .parent()
                        .map(|folder| folder.to_string_lossy().to_lowercase())
                        .unwrap_or_default(),
                    SortBy::Type => entry
                        .path
                        .extension()
                        .map(|kind| kind.to_string_lossy().to_lowercase())
                        .unwrap_or_default(),
                };
                (group, file_name(&entry.path), entry)
            })
            .collect();
        keyed.sort_by(|a, b| {
            let order = natural_order(&a.0, &b.0).then_with(|| natural_order(&a.1, &b.1));
            if by == SortBy::NameReversed {
                order.reverse()
            } else {
                order
            }
        });
        self.entries = keyed.into_iter().map(|(_, _, entry)| entry).collect();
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
    pub fn shuffle(&self) -> bool {
        self.shuffle
    }
    /// Turn shuffle on or off. The queue list and the active entry never change; only the
    /// order in which Next, Previous and natural end move does.
    pub fn set_shuffle(&mut self, shuffle: bool) {
        self.shuffle = shuffle;
        self.reshuffle(true);
    }
    /// Draw a new play order. The active entry comes first when `active_first`, otherwise last.
    fn reshuffle(&mut self, active_first: bool) {
        self.order.clear();
        if !self.shuffle {
            return;
        }
        self.order.extend(self.entries.iter().map(|entry| entry.id));
        for index in (1..self.order.len()).rev() {
            let other = self.random_below(index + 1);
            self.order.swap(index, other);
        }
        if let Some(at) = self
            .active
            .and_then(|id| self.order.iter().position(|other| *other == id))
        {
            let to = if active_first {
                0
            } else {
                self.order.len() - 1
            };
            self.order.swap(at, to);
        }
    }
    /// xorshift64*, seeded once from the standard library's per-process random keys.
    fn random_below(&mut self, bound: usize) -> usize {
        if self.random == 0 {
            use std::hash::{BuildHasher, Hasher};
            let hasher = std::collections::hash_map::RandomState::new().build_hasher();
            self.random = hasher.finish() | 1;
        }
        self.random ^= self.random >> 12;
        self.random ^= self.random << 25;
        self.random ^= self.random >> 27;
        let value = self.random.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32;
        (value as usize) % bound.max(1)
    }
    /// The entry at a position of the play order.
    fn at(&self, index: usize) -> EntryId {
        if self.shuffle {
            self.order[index]
        } else {
            self.entries[index].id
        }
    }
    /// Position of an entry in the play order.
    fn turn(&self, id: EntryId) -> Option<usize> {
        if self.shuffle {
            self.order.iter().position(|other| *other == id)
        } else {
            self.position(id)
        }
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
        self.order.clear();
        let accepted = self.append(paths);
        self.active = self.entries.first().map(|entry| entry.id);
        self.reshuffle(true);
        accepted
    }

    /// Append without changing the active entry. Returns the number accepted.
    pub fn append(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> usize {
        self.revision += 1;
        let mut accepted = 0;
        let played = self
            .active
            .and_then(|id| self.turn(id))
            .map_or(0, |index| index + 1);
        for path in paths {
            if self.entries.len() >= MAX_ENTRIES {
                break;
            }
            let entry = self.allocate(path);
            if self.shuffle {
                // Somewhere among the entries still to come.
                let ahead = self.order.len().saturating_sub(played);
                let at = played.min(self.order.len()) + self.random_below(ahead + 1);
                self.order.insert(at, entry.id);
            }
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
        self.revision += 1;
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
        self.reshuffle(true);
    }

    /// Explicit selection, e.g. double-click in the queue. Starts a new advancement cycle.
    pub fn select(&mut self, id: EntryId) -> bool {
        if self.entry(id).is_none() {
            return false;
        }
        if self.shuffle
            && self.active != Some(id)
            && let Some(at) = self.turn(id)
        {
            // Play the chosen entry next, so Previous still returns to where we were.
            self.order.remove(at);
            let after = self
                .active
                .and_then(|active| self.turn(active))
                .map_or(0, |index| index + 1);
            self.order.insert(after, id);
        }
        self.active = Some(id);
        self.attempts.clear();
        true
    }

    pub fn clear(&mut self) {
        self.revision += 1;
        self.entries.clear();
        self.order.clear();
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
        let Some(current) = self.active.and_then(|id| self.turn(id)) else {
            return match self.entries.first() {
                Some(_) if explicit => {
                    let first = self.at(0);
                    self.active = Some(first);
                    Advance::Play(first)
                }
                _ => Advance::Boundary,
            };
        };
        let wrap = self.repeat == Repeat::All;
        match self.neighbor(current, direction, wrap) {
            Some(index) => {
                if self.shuffle && direction > 0 && index <= current && self.order.len() > 1 {
                    // Every entry has played: draw a new order that does not repeat this one.
                    self.reshuffle(false);
                }
                let id = self.at(index);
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
        let (Some(listed), Some(current)) = (self.position(id), self.turn(id)) else {
            return Advance::Exhausted;
        };
        self.entries[listed].failed = true;
        self.attempts.insert(id);
        let wrap = self.repeat == Repeat::All;
        let mut index = current;
        for _ in 0..self.entries.len() {
            match self.neighbor(index, 1, wrap) {
                Some(next) => {
                    index = next;
                    let candidate = self.at(index);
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
        let (Some(listed), Some(index)) = (self.position(id), self.turn(id)) else {
            return Removal::NotFound;
        };
        self.revision += 1;
        self.entries.remove(listed);
        if self.shuffle {
            self.order.remove(index);
        }
        self.attempts.remove(&id);
        if self.active != Some(id) {
            return Removal::Inactive;
        }
        let replacement =
            (!self.entries.is_empty()).then(|| self.at(index.min(self.entries.len() - 1)));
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
        self.revision += 1;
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
    fn shuffle_plays_everything_once_and_keeps_the_list_and_history() {
        let names: Vec<String> = (0..50).map(|n| n.to_string()).collect();
        let mut q = Queue::default();
        q.replace(names.iter().map(PathBuf::from));
        let listed = ids(&q);
        q.set_shuffle(true);
        assert_eq!(ids(&q), listed, "the list itself never moves");
        let mut played = vec![q.active().unwrap()];
        while let Advance::Play(id) = q.natural_end() {
            played.push(id);
        }
        assert_eq!(played.len(), 50);
        assert_eq!(played.iter().collect::<HashSet<_>>().len(), 50);
        assert_ne!(
            played, listed,
            "50 entries in list order would not be shuffled"
        );
        assert_eq!(q.select_previous(), Advance::Play(played[48]));
        // A chosen entry plays now; Previous returns to the one before it.
        q.select(played[3]);
        assert_eq!(q.select_previous(), Advance::Play(played[48]));
        q.set_shuffle(false);
        q.select(listed[7]);
        assert_eq!(q.select_next(), Advance::Play(listed[8]));
    }

    #[test]
    fn shuffle_wraps_without_an_immediate_repeat_and_survives_edits() {
        let mut q = queue(&["a", "b", "c"]);
        q.set_repeat(Repeat::All);
        q.set_shuffle(true);
        for _ in 0..200 {
            let before = q.active();
            assert!(matches!(q.natural_end(), Advance::Play(id) if Some(id) != before));
        }
        q.append(["d", "e"].map(PathBuf::from));
        let mut sorted = q.order.clone();
        sorted.sort();
        assert_eq!(sorted, ids(&q));
        while q.len() > 1 {
            let active = q.active().unwrap();
            assert!(matches!(q.remove(active), Removal::Replaced(id) if q.entry(id).is_some()));
            assert_eq!(q.order.len(), q.len());
        }
        let last = q.active().unwrap();
        assert_eq!(q.remove(last), Removal::Emptied);
        // Failures stay bounded in shuffled order too.
        let mut q = queue(&["x", "y", "z"]);
        q.set_repeat(Repeat::All);
        q.set_shuffle(true);
        let mut failures = 1;
        while let Advance::Play(_) = q.failed(q.active().unwrap()) {
            failures += 1;
        }
        assert_eq!(failures, 3);
    }

    #[test]
    fn sorting_is_natural_keeps_the_active_entry_and_searching_matches_every_word() {
        let mut q = queue(&["b/Ep 10.mkv", "b/ep 2.MP4", "a/Zoo.mkv", "a/Ep 1.mp4"]);
        let active = q.active();
        let names = |q: &Queue| -> Vec<String> {
            q.entries()
                .iter()
                .map(|e| e.path.to_string_lossy().into_owned())
                .collect()
        };
        q.sort(SortBy::Name);
        assert_eq!(
            names(&q),
            ["a/Ep 1.mp4", "b/ep 2.MP4", "b/Ep 10.mkv", "a/Zoo.mkv"]
        );
        assert_eq!(q.active(), active);
        q.sort(SortBy::NameReversed);
        assert_eq!(names(&q)[0], "a/Zoo.mkv");
        q.sort(SortBy::Folder);
        assert_eq!(
            names(&q),
            ["a/Ep 1.mp4", "a/Zoo.mkv", "b/ep 2.MP4", "b/Ep 10.mkv"]
        );
        q.sort(SortBy::Type);
        assert_eq!(
            names(&q),
            ["b/Ep 10.mkv", "a/Zoo.mkv", "a/Ep 1.mp4", "b/ep 2.MP4"]
        );
        assert_eq!(q.matching("EP mkv"), [0]);
        assert_eq!(q.matching("ep"), [0, 2, 3]);
        assert!(q.matching("a/").is_empty(), "folders are not searched");
        let before = q.revision();
        q.append([PathBuf::from("c")]);
        assert_ne!(q.revision(), before);
        q.set_shuffle(true);
        let order = q.order.clone();
        q.sort(SortBy::Name);
        assert_eq!(q.order, order, "sorting leaves the shuffled order alone");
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
