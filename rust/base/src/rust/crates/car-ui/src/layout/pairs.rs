//! DashboardPages.OverviewHeights. Use the narrower column for both needs.
use super::{NodeId, Pass, Pixels, shares};

impl Pass<'_> {
    // Dashboard.RowGap assigns half to each neighbour before Px rounds it.
    pub(super) fn pair_gap(&self, gap: f32) -> i32 {
        2 * self.near(gap / 2.)
    }

    pub(super) fn pair_needs(&mut self, ids: &[NodeId], width: i32, gap: f32) -> Vec<i32> {
        let width = (width - self.pair_gap(gap)).max(0) / 2;
        ids.chunks(2)
            .map(|row| {
                row.iter()
                    .map(|&id| self.height(id, width))
                    .max()
                    .unwrap_or(0)
            })
            .collect()
    }
    pub(super) fn place_pairs(&mut self, ids: &[NodeId], inner: Pixels, gap: f32, comfort: f32) {
        let needs = self.pair_needs(ids, inner.w, gap);
        let heights = heights(
            &needs,
            inner.h - self.pair_gap(gap) * (needs.len() as i32 - 1).max(0),
            self.near(comfort),
        );
        let gap = self.pair_gap(gap);
        let room = (inner.w - gap).max(0);
        let mut y = inner.y;
        for (row, h) in ids.chunks(2).zip(heights) {
            self.place(row[0], Pixels::new(inner.x, y, room / 2, h));
            if let Some(&id) = row.get(1) {
                self.place(
                    id,
                    Pixels::new(inner.x + room / 2 + gap, y, room - room / 2, h),
                )
            }
            y += h + gap
        }
    }
}
fn heights(needs: &[i32], free: i32, comfort: i32) -> Vec<i32> {
    let Some(&tall) = needs.iter().max() else {
        return vec![];
    };
    let even = free / needs.len() as i32;
    if even >= tall {
        return vec![even.min(tall + comfort); needs.len()];
    }
    // Shares gives any odd pixel to the last row. Overview gives it to the first.
    let reverse: Vec<_> = needs.iter().rev().copied().collect();
    shares(&reverse, free).into_iter().rev().collect()
}
#[test]
fn pairs_keep_their_content_and_stop_at_comfort() {
    for (free, want) in [
        (120, [100, 70]),
        (189, [100, 89]),
        (201, [100, 100]),
        (500, [124, 124]),
    ] {
        assert_eq!(heights(&[100, 70], free, 24), want)
    }
    assert_eq!(heights(&[100, 60, 60], 241, 24), [100, 71, 70])
}

#[test]
fn two_rows_share_only_the_pixels_above_the_bottom_padding() {
    for (needs, room, expected) in [
        ([194, 194], 443, [213, 213]),
        ([194, 148], 443, [213, 213]),
        ([194, 184], 443, [213, 213]),
        ([194, 194], 800, [218, 218]),
        ([194, 148], 800, [218, 218]),
        ([194, 148], 377, [194, 166]),
        ([194, 194], 400, [194, 194]),
    ] {
        assert_eq!(heights(&needs, room - 17, 24), expected);
    }
    assert_eq!(heights(&[100, 50, 20], 290, 30), [100, 95, 95]);
    assert_eq!(heights(&[0, 0], 86, 24), [24, 24]);
}
