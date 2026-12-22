use std::collections::HashMap;
use std::ops::Range;

impl super::Rows {
    /// Limit UIKit's Dynamic Type scaling of custom cell heights. A value of
    /// 100 keeps the base height and the default is 180 percent. The cell
    /// template still controls its own type and spacing.
    pub fn with_dynamic_type_limit(mut self, percent: u16) -> Self {
        self.dynamic_type_limit = (percent != 180).then_some(percent.max(100));
        self
    }

    #[cfg(any(test, all(target_os = "ios", feature = "native")))]
    pub(crate) fn scaled_cell_height(&self, points: u16, scale: f64) -> f64 {
        let limit = f64::from(self.dynamic_type_limit.unwrap_or(180)) / 100.;
        (f64::from(points) * scale.clamp(1., limit)).ceil()
    }
}

/// Variable-height list geometry in whole logical points. Both representations
/// use Fenwick trees. Seeks and single height corrections are logarithmic.
pub struct Heights(Storage);

enum Storage {
    Dense {
        tree: Vec<u64>,
        heights: Vec<u32>,
    },
    Estimated {
        rows: usize,
        estimate: u32,
        measured: HashMap<usize, u64>,
    },
}

fn estimated_block(slot: usize, estimate: u32) -> u64 {
    slot.isolate_lowest_one() as u64 * u64::from(estimate)
}

#[inline]
fn prefix(mut slot: usize, block: impl Fn(usize) -> u64) -> u64 {
    let mut total = 0;
    while slot > 0 {
        total += block(slot);
        slot &= slot - 1;
    }
    total
}

#[inline]
fn seek(rows: usize, mut offset: u64, block: impl Fn(usize) -> u64) -> usize {
    let mut slot = 0;
    let mut bit = rows.isolate_highest_one();
    while bit > 0 {
        let next = slot + bit;
        if next <= rows {
            let height = block(next);
            if height <= offset {
                offset -= height;
                slot = next;
            }
        }
        bit >>= 1;
    }
    slot
}

impl Heights {
    /// Use known heights for compact storage and fast lookups.
    pub fn new(heights: impl IntoIterator<Item = u32>) -> Self {
        let heights: Vec<_> = heights.into_iter().collect();
        let mut tree = vec![0; heights.len() + 1];
        for (i, h) in heights.iter().enumerate() {
            let slot = i + 1;
            tree[slot] += u64::from(*h);
            let parent = slot + slot.isolate_lowest_one();
            if parent < tree.len() {
                tree[parent] += tree[slot];
            }
        }
        Self(Storage::Dense { tree, heights })
    }

    /// Reserve geometry for up to u32::MAX rows without allocating per row.
    /// Only changed prefix blocks consume storage. Prefer `new` if most
    /// heights are already known, since sparse lookups require hashing.
    pub fn estimated(rows: usize, estimate: u32) -> Self {
        assert!(u32::try_from(rows).is_ok(), "total height must fit in u64");
        Self(Storage::Estimated {
            rows,
            estimate,
            measured: HashMap::new(),
        })
    }

    fn rows(&self) -> usize {
        match &self.0 {
            Storage::Dense { heights, .. } => heights.len(),
            Storage::Estimated { rows, .. } => *rows,
        }
    }

    /// Distance from the start to the top of a row, clamped to total height.
    #[inline]
    pub fn top(&self, row: usize) -> u64 {
        let end = row.min(self.rows());
        match &self.0 {
            Storage::Dense { tree, .. } => prefix(end, |i| tree[i]),
            Storage::Estimated {
                estimate, measured, ..
            } if measured.is_empty() => end as u64 * u64::from(*estimate),
            Storage::Estimated {
                estimate, measured, ..
            } => prefix(end, |i| {
                measured
                    .get(&i)
                    .copied()
                    .unwrap_or_else(|| estimated_block(i, *estimate))
            }),
        }
    }

    /// The first row whose bottom is past `offset`, or the end of the list.
    #[inline]
    pub fn at(&self, offset: u64) -> usize {
        match &self.0 {
            Storage::Dense { tree, heights } => seek(heights.len(), offset, |i| tree[i]),
            Storage::Estimated {
                rows,
                estimate,
                measured,
            } if measured.is_empty() => offset
                .checked_div(u64::from(*estimate))
                .map_or(*rows, |n| usize::try_from(n).unwrap_or(*rows).min(*rows)),
            Storage::Estimated {
                rows,
                estimate,
                measured,
            } => seek(*rows, offset, |i| {
                measured
                    .get(&i)
                    .copied()
                    .unwrap_or_else(|| estimated_block(i, *estimate))
            }),
        }
    }

    /// Half-open range, including partially visible rows. Does not allocate.
    #[inline]
    pub fn visible(&self, offset: u64, viewport: u64) -> Range<usize> {
        let first = self.at(offset);
        if viewport == 0 || first == self.rows() {
            return first..first;
        }
        let last = self.at(offset.saturating_add(viewport - 1));
        first..last.saturating_add(1).min(self.rows())
    }

    fn height(&self, row: usize) -> u64 {
        match &self.0 {
            Storage::Dense { heights, .. } => u64::from(heights[row]),
            Storage::Estimated { .. } => self.top(row + 1) - self.top(row),
        }
    }

    /// Correct a measured row and return a new offset preserving the reader's
    /// position, or the bottom of the document when following a live stream.
    pub fn measure(
        &mut self,
        row: usize,
        height: u32,
        offset: u64,
        viewport: u64,
        follow: bool,
    ) -> u64 {
        let rows = self.rows();
        assert!(row < rows);
        let anchor = self.at(offset);
        let within = offset - self.top(anchor);
        let old = self.height(row);
        if old != u64::from(height) {
            let mut slot = row + 1;
            while slot <= rows {
                match &mut self.0 {
                    Storage::Dense { tree, heights } => {
                        heights[row] = height;
                        tree[slot] = tree[slot] - old + u64::from(height);
                    }
                    Storage::Estimated {
                        estimate, measured, ..
                    } => {
                        let base = estimated_block(slot, *estimate);
                        let sum =
                            measured.get(&slot).copied().unwrap_or(base) - old + u64::from(height);
                        if sum == base {
                            measured.remove(&slot);
                        } else {
                            measured.insert(slot, sum);
                        }
                    }
                }
                let Some(parent) = slot.checked_add(slot.isolate_lowest_one()) else {
                    break;
                };
                slot = parent;
            }
        }
        let bottom = self.top(rows).saturating_sub(viewport);
        if follow || anchor == rows {
            return bottom;
        }
        bottom.min(self.top(anchor) + within.min(self.height(anchor).saturating_sub(1)))
    }
}
