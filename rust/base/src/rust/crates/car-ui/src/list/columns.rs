//! Dashboard.cs:3288-3459. Heading and widest sampled cell include their padding.
//! Sampling belongs to the data change, never to a paint or a scroll.

#[derive(Clone, Debug)]
pub struct Column {
    pub title: String,
    pub weight: u32,
    pub heading: f32,
    pub widest: f32,
    pub switch: bool,
    pub whole: bool,
    pub descending: Option<bool>,
}
impl Column {
    pub fn new(title: impl Into<String>, weight: u32, heading: f32, widest: f32) -> Self {
        Self {
            title: title.into(),
            weight,
            heading,
            widest,
            switch: false,
            whole: false,
            descending: None,
        }
    }
}

pub fn fit(columns: &[Column], available: i32, scale: f32) -> Vec<i32> {
    let px = |d: f32| (d * scale).round_ties_even() as i32;
    let mut least = Vec::new();
    let mut hold = Vec::new();
    let mut keep = Vec::new();
    let mut full = Vec::new();
    for (i, c) in columns.iter().enumerate() {
        let floor = if c.switch {
            px(car_brand::checkbox::LAYOUT.at("switch_width").f() as f32 + 2.) + px(14.)
        } else {
            px(48.)
        };
        let title = px(c.heading).max(px(48.));
        let cell = px(c.widest);
        let need = floor.max(if i == 0 { cell.min(title) } else { cell });
        let held = need.min(px(96.)).max(floor);
        least.push(floor);
        hold.push(held);
        keep.push(held.max(title));
        full.push(title.max(if i == 0 { cell } else { need }));
    }
    if columns.is_empty() {
        return full;
    }
    let sum = |v: &[i32]| v.iter().sum::<i32>();
    let others = sum(&full[1..]);
    let title = px(columns[0].heading).max(px(48.));
    let mut widths = if title + others <= available {
        full[0] = full[0].min(available - others);
        full
    } else {
        let (lower, upper) = if sum(&keep) <= available {
            full[0] = keep[0];
            (&keep, &full)
        } else if sum(&hold) <= available {
            (&hold, &keep)
        } else {
            (&least, &hold)
        };
        let capped = |cap: i32| {
            lower
                .iter()
                .zip(upper)
                .map(|(&a, &b)| a.max(b.min(cap)))
                .collect::<Vec<_>>()
        };
        let (mut lo, mut hi) = (0, *upper.iter().max().unwrap());
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            if sum(&capped(mid)) <= available {
                lo = mid
            } else {
                hi = mid - 1
            }
        }
        capped(lo)
    };
    if let Some(i) = columns.iter().position(|c| c.whole) {
        let need = px(columns[i].widest.max(columns[i].heading));
        let mut missing = (need - widths[i]).max(0);
        widths[i] += missing;
        while missing > 0 {
            let Some(j) = (0..columns.len())
                .rev()
                .filter(|&j| j != i && widths[j] > least[j])
                .max_by_key(|&j| widths[j] - least[j])
            else {
                break;
            };
            let take = missing.min(widths[j] - least[j]);
            widths[j] -= take;
            missing -= take;
        }
    }
    let spare = (available - sum(&widths)).max(0);
    let total = columns
        .iter()
        .map(|c| u64::from(c.weight))
        .sum::<u64>()
        .max(1);
    let mut rest = spare;
    for (i, w) in widths.iter_mut().enumerate() {
        let extra = if i + 1 == columns.len() {
            rest
        } else {
            (spare as u64 * u64::from(columns[i].weight) / total) as i32
        };
        *w += extra;
        rest -= extra;
    }
    widths
}

/// DashboardVersions.HeldColumns: `widths` as they are where they fit in `room`. Else the last gives way first, down to
/// `ellipsis`, and past that every column in proportion to its width, the last taking what the others leave.
pub(super) fn hold(mut widths: Vec<i32>, room: i32, ellipsis: i32) -> Vec<i32> {
    let mut total = widths.iter().sum::<i32>();
    if room < 0 || total <= room {
        return widths;
    }
    let Some((last, others)) = widths.split_last_mut() else {
        return widths;
    };
    let gives = (total - room).min((*last - ellipsis).max(0));
    *last -= gives;
    total -= gives;
    if total > room {
        let mut rest = room;
        for width in others {
            *width = (f64::from(*width) * f64::from(room) / f64::from(total)).floor() as i32;
            rest -= *width;
        }
        *last = rest;
    }
    widths
}

// tests/test_gui_versions.py, ParserTests.test_the_columns_are_held_to_the_list_however_narrow_windows_makes_the_dialog.
#[test]
fn the_last_column_gives_way_first_and_then_all_in_proportion() {
    let least = || vec![216; 4];
    assert_eq!(hold(least(), 900, 108), least());
    assert_eq!(hold(least(), 856, 108), [216, 216, 216, 208]);
    assert_eq!(hold(least(), 756, 108), [216, 216, 216, 108]);
    assert_eq!(hold(least(), 500, 108), [142, 142, 142, 74]);
    assert_eq!(hold(vec![], 10, 1), Vec::<i32>::new());
    assert_eq!(hold(least(), -1, 1), least());
    for room in 0..900 {
        assert!(hold(least(), room, 108).iter().sum::<i32>() <= room);
    }
}

#[test]
fn readable_cells_take_precedence_over_long_headings() {
    // The German pending list, with the switch in the last column.
    let fit_rows = |head: &[i32], cells: &[i32], room, switch| {
        let columns = head
            .iter()
            .zip(cells)
            .enumerate()
            .map(|(i, (&h, &w))| {
                let mut c = Column::new("", 1, h as f32, w as f32);
                c.switch = switch && i + 1 == cells.len();
                c
            })
            .collect::<Vec<_>>();
        fit(&columns, room, 1.)
    };
    let head = [92, 53, 48, 110, 70, 150];
    let wide = [330, 250, 104, 64, 20, 56];
    for (cells, room, mut expected) in [
        (wide, 464, [92, 96, 96, 64, 58, 58]),
        ([60, 120, 90, 64, 20, 56], 500, [81, 96, 90, 81, 70, 81]),
        ([0; 6], 464, [92, 53, 48, 100, 70, 100]),
        (wide, 250, [48, 48, 48, 48, 48, 56]),
        (wide, 900, [216, 250, 104, 110, 70, 150]),
        (wide, 700, [92, 174, 104, 110, 70, 150]),
    ] {
        // fit includes the remainder the list gives its last column after capping.
        expected[5] += (room - expected.iter().sum::<i32>()).max(0);
        assert_eq!(fit_rows(&head, &cells, room, true), expected, "{room}");
    }
    assert_eq!(
        fit_rows(&[100, 60, 60], &[400, 90, 50], 205, false),
        [77, 77, 51]
    );
}

#[test]
fn the_version_list_stays_inside_its_room() {
    assert_eq!(
        hold(vec![216, 216, 216, 216], 856, 108),
        [216, 216, 216, 208]
    );
    assert_eq!(hold(vec![105, 116, 80, 397], 698, 24), [105, 116, 80, 397]);
    assert_eq!(
        hold(vec![274, 473, 335, 1293], 2375, 108),
        [274, 473, 335, 1293]
    );
    assert_eq!(
        hold(vec![576, 576, 576, 576], 2000, 144),
        [576, 576, 576, 272]
    );
    assert_eq!(
        hold(vec![624, 624, 624, 624], 1800, 144),
        [557, 557, 557, 129]
    );
    assert_eq!(hold(vec![216, 216, 216, 216], 0, 108), [0, 0, 0, 0]);
}
