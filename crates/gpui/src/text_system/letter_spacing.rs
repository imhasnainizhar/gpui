use crate::{Pixels, TextRun};
use smallvec::SmallVec;

/// The letter spacing along a line, as the byte offsets where it changes.
///
/// Text before the first change isn't spaced, so this is empty for a line without spacing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct LetterSpacing(SmallVec<[SpacingChange; 1]>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct SpacingChange {
    start: usize,
    spacing: Pixels,
}

impl LetterSpacing {
    pub(super) fn from_runs(runs: &[TextRun]) -> Self {
        let mut result = Self::default();
        let mut start = 0;
        for run in runs.iter().filter(|run| run.len > 0) {
            result.push(start, run.letter_spacing);
            start += run.len;
        }
        result
    }

    /// Applies `spacing` from the byte offset `start` on. Offsets must increase between calls.
    pub(super) fn push(&mut self, start: usize, spacing: Pixels) {
        let current = self.0.last().map_or(Pixels::ZERO, |change| change.spacing);
        if spacing != current {
            self.0.push(SpacingChange { start, spacing });
        }
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The space to add after the cluster at `index`, given its advance without spacing.
    ///
    /// Clusters without an advance, such as a zero-width space, get none, as in CSS. Negative
    /// spacing stops at the cluster's own advance, so that positions never run backwards.
    pub(super) fn after_cluster(&self, index: usize, advance: Pixels) -> Pixels {
        if self.is_empty() || advance <= Pixels::ZERO {
            return Pixels::ZERO;
        }
        let next = self.0.partition_point(|change| change.start <= index);
        let spacing = next
            .checked_sub(1)
            .map_or(Pixels::ZERO, |ix| self.0[ix].spacing);
        spacing.max(-advance)
    }

    /// The largest spacing of any text in the line.
    pub(super) fn widest(&self) -> Pixels {
        let unspaced_start = self
            .0
            .first()
            .filter(|change| change.start > 0)
            .map(|_| Pixels::ZERO);
        self.0
            .iter()
            .map(|change| change.spacing)
            .chain(unspaced_start)
            .max()
            .unwrap_or_default()
    }
}
