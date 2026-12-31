use super::*;
#[test]
fn self_then_nearest_parent_and_no_repeated_queries() {
    let mut rows = HashMap::from([
        (3, (2, 10, Some("Child".into()))),
        (2, (1, 10, Some("Parent".into()))),
        (1, (2, 10, None)),
    ]);
    assert_eq!(decide_host(3, &rows).as_deref(), Some("Child"));
    rows.get_mut(&3).unwrap().2 = None;
    assert_eq!(decide_host(3, &rows).as_deref(), Some("Parent"));
    rows.get_mut(&2).unwrap().2 = None;
    for (parent, want) in [(2, vec![3, 2, 1, 2]), (3, vec![3, 3])] {
        rows.get_mut(&3).unwrap().0 = parent;
        let mut seen = vec![];
        assert_eq!(
            nearest(3, |pid| {
                seen.push(pid);
                rows.get(&pid)
            }),
            None
        );
        assert_eq!(seen, want);
    }
}
