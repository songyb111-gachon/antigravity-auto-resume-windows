use super::{Access, SCAN_MOST, scan_names};

fn listing(good: usize, bad_at: Option<usize>) -> impl Iterator<Item = std::io::Result<String>> {
    (0..good + usize::from(bad_at.is_some())).map(move |index| {
        if Some(index) == bad_at {
            Err(std::io::Error::other("the listing dropped"))
        } else {
            Ok(format!("pc-{index}.json"))
        }
    })
}

#[test]
fn an_entry_that_fails_at_the_first_one_past_the_bound_is_the_listings_oserror() {
    // v0.6.26 engine/fleet.py read_peers: the 1,025th entry is fetched (and raises) before `count >= SCAN_MOST`
    assert_eq!(
        scan_names(listing(SCAN_MOST, Some(SCAN_MOST)), SCAN_MOST + 1),
        Err(Access::Os)
    );
    assert_eq!(
        scan_names(listing(3, Some(1)), SCAN_MOST + 1),
        Err(Access::Os)
    );
}

#[test]
fn one_past_the_bound_is_counted_and_never_looked_at() {
    let names = scan_names(listing(SCAN_MOST + 5, None), SCAN_MOST + 1).expect("listed");
    assert_eq!(names.len(), SCAN_MOST + 1);
    assert_eq!(names[SCAN_MOST], "");
    assert_eq!(names[SCAN_MOST - 1], format!("pc-{}.json", SCAN_MOST - 1));
    let few = scan_names(listing(SCAN_MOST, None), SCAN_MOST + 1).expect("listed");
    assert_eq!(few.len(), SCAN_MOST);
}
