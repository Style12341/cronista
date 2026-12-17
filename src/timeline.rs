//! The editor's timeline: the media split into sections, each one kept (transcribed) or
//! skipped. Editing never touches the media file; it only decides which time ranges get
//! transcribed, so transcript times always match the original.

/// Cuts closer than this to an existing cut (or to the edges) are ignored.
pub const MIN_SECTION: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    pub start: f64,
    pub end: f64,
    pub keep: bool,
}

#[derive(Debug, Clone)]
pub struct Timeline {
    duration: f64,
    sections: Vec<Section>,
    undo: Vec<Vec<Section>>,
    redo: Vec<Vec<Section>>,
}

impl Timeline {
    pub fn new(duration: f64) -> Self {
        let duration = duration.max(0.0);
        Self {
            duration,
            sections: vec![Section {
                start: 0.0,
                end: duration,
                keep: true,
            }],
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Index of the section under `t`, clamped to the first and last section.
    pub fn section_at(&self, t: f64) -> usize {
        self.sections
            .iter()
            .position(|s| t < s.end)
            .unwrap_or(self.sections.len() - 1)
    }

    /// Cuts the section under `t` in two. Returns false when `t` is too close to a cut.
    pub fn split_at(&mut self, t: f64) -> bool {
        let i = self.section_at(t);
        let s = self.sections[i];
        if t - s.start < MIN_SECTION || s.end - t < MIN_SECTION {
            return false;
        }
        self.checkpoint();
        self.sections[i].end = t;
        self.sections.insert(i + 1, Section { start: t, ..s });
        true
    }

    /// Marks a section as kept or skipped. Returns false when nothing changed.
    pub fn set_keep(&mut self, index: usize, keep: bool) -> bool {
        match self.sections.get(index) {
            Some(s) if s.keep != keep => {
                self.checkpoint();
                self.sections[index].keep = keep;
                true
            }
            _ => false,
        }
    }

    /// Toggles a section between kept and skipped.
    pub fn toggle_keep(&mut self, index: usize) -> bool {
        let Some(cur) = self.sections.get(index).map(|s| s.keep) else {
            return false;
        };
        self.set_keep(index, !cur)
    }

    /// Marks every section inside `[start, end]` as kept or skipped in a single undoable step.
    /// Splits at `start` and `end` as needed and merges redundant adjacent cuts inside the range.
    pub fn set_range_keep(&mut self, start: f64, end: f64, keep: bool) -> bool {
        let a = start.min(end).clamp(0.0, self.duration);
        let b = start.max(end).clamp(0.0, self.duration);
        if b - a < MIN_SECTION {
            return false;
        }
        let prev = self.sections.clone();
        self.split_raw(a);
        self.split_raw(b);
        for s in &mut self.sections {
            let mid = (s.start + s.end) * 0.5;
            if mid >= a && mid <= b {
                s.keep = keep;
            }
        }
        self.coalesce_same_state();
        if self.sections == prev {
            return false;
        }
        self.undo.push(prev);
        self.redo.clear();
        true
    }

    /// Keeps ONLY `[start, end]` and skips everything before and after in a single undoable step.
    pub fn keep_only_range(&mut self, start: f64, end: f64) -> bool {
        let a = start.min(end).clamp(0.0, self.duration);
        let b = start.max(end).clamp(0.0, self.duration);
        if b - a < MIN_SECTION {
            return false;
        }
        let mut next = Vec::with_capacity(3);
        if a >= MIN_SECTION {
            next.push(Section { start: 0.0, end: a, keep: false });
        }
        let keep_start = if a >= MIN_SECTION { a } else { 0.0 };
        let keep_end = if self.duration - b >= MIN_SECTION { b } else { self.duration };
        next.push(Section { start: keep_start, end: keep_end, keep: true });
        if self.duration - b >= MIN_SECTION {
            next.push(Section { start: b, end: self.duration, keep: false });
        }
        if self.sections == next {
            return false;
        }
        self.checkpoint();
        self.sections = next;
        true
    }

    /// Restores the entire timeline to a single kept section in one undoable step.
    pub fn keep_all(&mut self) -> bool {
        let full = vec![Section {
            start: 0.0,
            end: self.duration,
            keep: true,
        }];
        if self.sections == full {
            return false;
        }
        self.checkpoint();
        self.sections = full;
        true
    }

    /// Moves the cut boundary between `sections[cut_index - 1]` and `sections[cut_index]`.
    /// Call `begin_drag_checkpoint()` once when starting a continuous drag, then pass `record_undo = false`.
    pub fn move_cut(&mut self, cut_index: usize, new_t: f64, record_undo: bool) -> bool {
        if cut_index == 0 || cut_index >= self.sections.len() {
            return false;
        }
        let min_t = self.sections[cut_index - 1].start + MIN_SECTION;
        let max_t = self.sections[cut_index].end - MIN_SECTION;
        if max_t <= min_t {
            return false;
        }
        let clamped = new_t.clamp(min_t, max_t);
        if (self.sections[cut_index].start - clamped).abs() < 1e-6 {
            return false;
        }
        if record_undo {
            self.checkpoint();
        }
        self.sections[cut_index - 1].end = clamped;
        self.sections[cut_index].start = clamped;
        true
    }

    /// Saves an undo snapshot before a continuous drag gesture (e.g. moving a cut handle).
    pub fn begin_drag_checkpoint(&mut self) {
        self.checkpoint();
    }

    /// Removes the last undo checkpoint if a drag ended without changing anything.
    pub fn finish_drag_checkpoint(&mut self) {
        if let Some(last) = self.undo.last() {
            if *last == self.sections {
                self.undo.pop();
            }
        }
    }

    fn split_raw(&mut self, t: f64) {
        let i = self.section_at(t);
        let s = self.sections[i];
        if t - s.start < MIN_SECTION || s.end - t < MIN_SECTION {
            return;
        }
        self.sections[i].end = t;
        self.sections.insert(i + 1, Section { start: t, ..s });
    }

    fn coalesce_same_state(&mut self) {
        let mut merged: Vec<Section> = Vec::with_capacity(self.sections.len());
        for s in self.sections.drain(..) {
            if let Some(last) = merged.last_mut() {
                if last.keep == s.keep && (last.end - s.start).abs() < 1e-9 {
                    last.end = s.end;
                    continue;
                }
            }
            merged.push(s);
        }
        self.sections = merged;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(&mut self.sections, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(&mut self.sections, next));
                true
            }
            None => false,
        }
    }

    /// Time ranges to transcribe, with touching kept sections merged.
    pub fn kept_ranges(&self) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for s in self.sections.iter().filter(|s| s.keep) {
            match out.last_mut() {
                Some(last) if (last.1 - s.start).abs() < 1e-9 => last.1 = s.end,
                _ => out.push((s.start, s.end)),
            }
        }
        out
    }

    pub fn kept_seconds(&self) -> f64 {
        self.kept_ranges().iter().map(|(a, b)| b - a).sum()
    }

    pub fn keeps_everything(&self) -> bool {
        self.sections.iter().all(|s| s.keep)
    }

    fn checkpoint(&mut self) {
        self.undo.push(self.sections.clone());
        self.redo.clear();
    }
}
