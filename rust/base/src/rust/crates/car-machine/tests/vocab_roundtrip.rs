//! Seat R1's property for the generated vocabularies (RUSTIFY-DESIGN 3.3): for every enum `gen_vocab.py` writes into
//! `vocab_gen.rs`, `parse(as_str(s)) == s` for each member, `ALL` holds the tag's words in the tag's order (the
//! `EnumDef` the diff exports), no word twice, and no near miss parses. A new generated enum fails the count until it
//! is listed here.

use car_machine::vocab_gen::*;

/// The members' words of `enum_name` in the module the generator named `module` (`domain.compat_vocabulary`).
fn words(module: &str, enum_name: &str) -> Vec<&'static str> {
    let found = MODULES
        .iter()
        .find(|each| each.name.replace('.', "_") == module)
        .and_then(|each| each.enums.iter().find(|each| each.name == enum_name));
    found
        .map(|each| each.members.iter().map(|(_, word)| *word).collect())
        .unwrap_or_default()
}

macro_rules! check {
    ($module:ident :: $name:ident) => {{
        let tag = words(stringify!($module), stringify!($name));
        let ours: Vec<&str> = $module::$name::ALL
            .iter()
            .map(|each| each.as_str())
            .collect();
        assert_eq!(ours, tag, "{}::{}", stringify!($module), stringify!($name));
        assert!(!ours.is_empty(), "{}", stringify!($name));
        for each in $module::$name::ALL {
            assert_eq!($module::$name::parse(each.as_str()), Some(*each));
        }
        let mut unique = ours.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(),
            ours.len(),
            "a word twice in {}",
            stringify!($name)
        );
        for each in &ours {
            let near = [
                String::new(),
                each.to_uppercase(),
                each.to_lowercase(),
                format!("{each} "),
                format!(" {each}"),
                format!("{each}\u{0}"),
            ];
            for odd in near {
                if !ours.contains(&odd.as_str()) {
                    assert_eq!($module::$name::parse(&odd), None, "{odd:?}");
                }
            }
        }
        1
    }};
}

#[test]
fn every_generated_word_parses_back_to_itself() {
    let mut checked = 0;
    checked += check!(domain_compat_vocabulary::CompatState);
    checked += check!(domain_compat_vocabulary::LocalResult);
    checked += check!(domain_compat_vocabulary::Tier);
    checked += check!(domain_compat_vocabulary::CompatCheck);
    checked += check!(domain_compat_vocabulary::Capability);
    checked += check!(domain_compat_vocabulary::ResolutionReason);
    checked += check!(domain_compat_vocabulary::ViewReason);
    checked += check!(domain_compat_vocabulary::RegistryReason);
    checked += check!(domain_compat_vocabulary::ImportReason);
    checked += check!(domain_compat_vocabulary::PermitReason);
    checked += check!(domain_compat_vocabulary::CompatSource);
    checked += check!(domain_compat_vocabulary::BundledState);
    checked += check!(domain_compat_vocabulary::CacheState);
    checked += check!(domain_compat_vocabulary::DataSource);
    checked += check!(domain_compat_vocabulary::ViewStatus);
    checked += check!(domain_compat_vocabulary::CacheOrigin);
    checked += check!(domain_compat_vocabulary::ReportedState);
    checked += check!(domain_compat_vocabulary::RefreshAnswer);
    checked += check!(domain_power_vocabulary::PowerAction);
    checked += check!(domain_power_vocabulary::PowerAfter);
    checked += check!(domain_power_vocabulary::PowerRepeat);
    checked += check!(domain_power_vocabulary::PowerPhase);
    checked += check!(domain_power_vocabulary::PowerWait);
    checked += check!(domain_power_vocabulary::PowerEnd);
    checked += check!(domain_power_vocabulary::PowerTasks);
    checked += check!(domain_power_vocabulary::PowerClass);
    checked += check!(domain_power_vocabulary::PowerNotice);
    checked += check!(domain_power_vocabulary::PowerUnavailable);
    checked += check!(domain_reason_vocabulary::WithdrawReason);
    checked += check!(domain_reason_vocabulary::ReasonCode);
    checked += check!(domain_reason_vocabulary::HomeState);
    checked += check!(domain_vocabulary::RecordState);
    checked += check!(domain_vocabulary::PublicCode);
    checked += check!(domain_vocabulary::EventCode);
    checked += check!(domain_vocabulary::Actor);
    checked += check!(domain_vocabulary::TurnStatus);
    checked += check!(domain_vocabulary::Page);
    checked += check!(domain_vocabulary::Overlay);
    checked += check!(domain_vocabulary::HoldKind);
    checked += check!(domain_vocabulary::ImportanceTier);
    checked += check!(domain_vocabulary::GateName);
    checked += check!(domain_vocabulary::GateResult);
    checked += check!(domain_vocabulary::FailureCategory);
    checked += check!(domain_vocabulary::EngineState);
    checked += check!(domain_vocabulary::WatcherStartState);
    checked += check!(domain_vocabulary::WatcherStopState);
    checked += check!(domain_vocabulary::ErrorCode);
    checked += check!(domain_vocabulary::ContinuationStyle);
    checked += check!(domain_vocabulary::CustomMode);
    checked += check!(domain_vocabulary::Theme);
    checked += check!(domain_vocabulary::Design);
    checked += check!(domain_vocabulary::QuietDays);
    checked += check!(domain_vocabulary::NewConversationPolicy);
    checked += check!(domain_vocabulary::ProjectPolicy);
    checked += check!(domain_vocabulary::RetryTiming);
    checked += check!(domain_vocabulary::RetryWait);
    checked += check!(domain_vocabulary::ChainCeiling);
    checked += check!(domain_vocabulary::TaskGuard);
    checked += check!(domain_vocabulary::ContextGuard);
    checked += check!(domain_vocabulary::StallWait);
    checked += check!(domain_vocabulary::KeepAwake);
    checked += check!(domain_vocabulary::AwakeCap);
    checked += check!(domain_vocabulary::SleepWait);
    checked += check!(domain_vocabulary::MemoryGuard);
    checked += check!(domain_vocabulary::MemoryLimit);
    checked += check!(domain_vocabulary::WatcherEnd);
    checked += check!(domain_vocabulary::StateAccess);
    checked += check!(domain_vocabulary::NotifyEvent);
    checked += check!(domain_vocabulary::Locale);
    checked += check!(domain_vocabulary::SendOutcome);
    checked += check!(domain_vocabulary::SendError);
    checked += check!(domain_vocabulary::LoadedState);
    checked += check!(domain_vocabulary::ActivityState);
    checked += check!(domain_vocabulary::IconState);
    checked += check!(domain_vocabulary::NoticeKind);
    let generated: usize = MODULES.iter().map(|each| each.enums.len()).sum();
    assert_eq!(checked, generated, "list every enum vocab_gen.rs has");
}
