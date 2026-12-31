use super::*;

fn goal() -> CapabilityDef {
    definitions()
        .into_iter()
        .find(|each| each.id == "goal_continuation")
        .expect("goal_continuation ships")
}

#[test]
fn goal_continuation_s_try_rests_on_m2b_as_a_part_only_where_the_world_can_try() {
    let goal = goal();
    assert_eq!(
        goal.narrowed_by,
        Vec::<Measurement>::new(),
        "the tag's definition"
    );
    assert_eq!(goal.measurements, vec![Measurement::M2]);
    assert_eq!(goal.narrowed(false), Vec::<Measurement>::new());
    assert_eq!(goal.narrowed(true), vec![Measurement::M2b]);
    for other in definitions()
        .iter()
        .filter(|each| each.id != "goal_continuation")
    {
        assert_eq!(other.narrowed(true), other.narrowed_by, "{}", other.id);
    }
    assert!(problems(&goal).is_empty());
}

#[test]
fn goal_continuation_journals_what_a_try_came_to_and_nothing_else_gained_a_code() {
    let goal = goal();
    assert!(goal.codes.is_empty(), "the tag's definition");
    for word in ["tried", "worked", "did_not", "unknown", "taken_back"] {
        assert!(code_shape(word));
        assert_eq!(goal.code(word), Some(format!("goal.{word}")));
    }
    assert_eq!(goal.code("expired"), None);
    assert_eq!(goal.code(""), None);
    for other in definitions()
        .iter()
        .filter(|each| each.id != "goal_continuation")
    {
        assert_eq!(other.code("taken_back"), None, "{}", other.id);
        assert_eq!(other.code("tried"), None, "{}", other.id);
    }
}
