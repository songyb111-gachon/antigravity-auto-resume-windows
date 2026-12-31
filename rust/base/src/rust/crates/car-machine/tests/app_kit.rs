//! The kit passes a sound part and catches each mistake with the check that is meant for it.
use car_machine::app::evidence::Conversation;
use car_machine::app::kit::fake::{Fake, Mistake};
use car_machine::app::kit::{KitCheck, World, run};
use car_machine::app::spec::{Edition, validate};
use car_machine::app::traits::Application;

fn fake(mistake: Option<Mistake>) -> Fake {
    Fake::new(mistake).expect("fake")
}

#[test]
fn a_sound_part_passes_every_check() {
    let fake = fake(None);
    assert_eq!(validate(fake.world().spec), []);
    assert_eq!(run(&fake.world()), []);
}

#[test]
fn each_mistake_fails_its_own_check() {
    let caught_by = |mistake| match mistake {
        Mistake::PresentEverywhere => KitCheck::AbsenceIsNotReadiness,
        Mistake::FillsGaps => KitCheck::UnknownNeverAuthorizes,
        Mistake::ShiftsAnswers => KitCheck::AnswersInOrder,
        Mistake::RenamesStops => KitCheck::IdsRoundTrip,
        Mistake::HidesUnread => KitCheck::FailedReadsAreTold,
        Mistake::OwnWord => KitCheck::WordsAreInTheTables,
        Mistake::TakesEveryReply => KitCheck::RepliesAreRead,
    };
    for mistake in Mistake::ALL {
        let faults = run(&fake(Some(mistake)).world());
        let checks: Vec<KitCheck> = faults.iter().map(|fault| fault.check).collect();
        assert!(!checks.is_empty(), "{mistake:?} passed");
        assert!(
            checks.iter().all(|check| *check == caught_by(mistake)),
            "{mistake:?}: {faults:?}"
        );
    }
}

/// A world in which nothing could go wrong must not be a pass.
#[test]
fn an_empty_world_is_not_a_pass() {
    let fake = fake(None);
    let full = fake.world();
    let empty = World {
        stopped: Vec::new(),
        gaps: Vec::new(),
        over: Vec::new(),
        quotas: Vec::new(),
        unread_quotas: Vec::new(),
        replies: Vec::new(),
        unreadable: Vec::<Conversation>::new(),
        ..fake.world()
    };
    let checks: Vec<KitCheck> = run(&empty).iter().map(|fault| fault.check).collect();
    assert_eq!(
        checks,
        [
            KitCheck::UnknownNeverAuthorizes,
            KitCheck::UnknownNeverAuthorizes,
            KitCheck::UnknownNeverAuthorizes,
            KitCheck::UnknownNeverAuthorizes,
            KitCheck::AnswersInOrder,
            KitCheck::FailedReadsAreTold,
            KitCheck::RepliesAreRead
        ]
    );
    assert!(full.stopped.len() >= 2);
}

/// Declared absent with nothing offered passes; offered and absent does not.
#[test]
fn an_absent_part_is_only_fine_where_nothing_needs_it() {
    let fake = fake(None);
    let all = fake.application();
    let lacks = |application| {
        let world = World {
            application,
            ..fake.world()
        };
        run(&world)
            .into_iter()
            .map(|fault| fault.to_string())
            .collect::<Vec<_>>()
    };
    let without = lacks(Application {
        pending: None,
        ..all
    });
    assert_eq!(
        without,
        ["AbsenceIsNotReadiness: Routes queue/Pending: absent_ability"]
    );
    assert_eq!(lacks(Application::default()).len(), 6);
    assert!(
        lacks(Application {
            activity: None,
            ..all
        })
        .is_empty()
    );
    assert_eq!(fake.world().edition, Edition::Standard);
}
