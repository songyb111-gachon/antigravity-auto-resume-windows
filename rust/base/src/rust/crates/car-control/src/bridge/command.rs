//! One spelling for each built-in command. Edition commands stay open.
use car_machine::json::{Map, Value};

macro_rules! commands {
    (plain { $($plain:ident => $p:literal,)* } argument { $($arg:ident => $a:literal,)* }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Command { $($plain,)* $($arg,)* }

        impl Command {
            pub const ALL: [Self; 51] = [$(Self::$plain,)* $(Self::$arg,)*];
            pub const fn name(self) -> &'static str {
                match self { $(Self::$plain => $p,)* $(Self::$arg => $a,)* }
            }
            pub fn from_name(name: &str) -> Option<Self> {
                match name { $($p => Some(Self::$plain),)* $($a => Some(Self::$arg),)* _ => None }
            }
            pub const fn takes_argument(self) -> bool {
                match self { $(Self::$plain => false,)* $(Self::$arg => true,)* }
            }
        }
    }
}

commands! {
    plain {
        Status => "status",
        Settings => "settings",
        Describe => "describe",
        Defaults => "defaults",
        Pending => "pending",
        PendingAll => "pending-all",
        StartWatcher => "start-watcher",
        StopWatcher => "stop-watcher",
        Strings => "strings",
        History => "history",
        ClearHistory => "clear-history",
        Dashboard => "dashboard",
        CancelAll => "cancel-all",
        FailureSeen => "failure-seen",
        PluginCopy => "plugin-copy",
        StateAccess => "state-access",
        Demo => "demo",
        PowerAction => "power-action",
        DetectionCheck => "detection-check",
        Rescan => "rescan",
        HostApp => "host-app",
        HomeSuggestion => "home-suggestion",
        OwnReport => "own-report",
    }
    argument {
        Update => "update",
        Enabled => "enabled",
        Startup => "startup",
        Cancel => "cancel",
        ResetBudget => "reset-budget",
        RetryNow => "retry-now",
        Timeline => "timeline",
        Statistics => "statistics",
        ThreadEnabled => "thread-enabled",
        CancelThread => "cancel-thread",
        Diagnostics => "diagnostics",
        PreviewContinuation => "preview-continuation",
        InterruptionRecovery => "interruption-recovery",
        Compatibility => "compatibility",
        CompatImport => "compat-import",
        CompatRefresh => "compat-refresh",
        Postpone => "postpone",
        ReleaseHold => "release-hold",
        ThreadTier => "thread-tier",
        ProjectRule => "project-rule",
        Unpostpone => "unpostpone",
        ConversationMessage => "conversation-message",
        Logs => "logs",
        CheckSetting => "check-setting",
        PowerArm => "power-arm",
        PowerDisarm => "power-disarm",
        OnceWords => "once-words",
        HomeDismiss => "home-dismiss",
    }
}

pub enum Asked<'a> {
    Known(Command),
    Other(&'a Value),
}

impl<'a> Asked<'a> {
    pub fn read(value: &'a Value) -> Self {
        if let Value::Str(name) = value
            && let Some(command) = name.as_str().and_then(Command::from_name)
        {
            Self::Known(command)
        } else {
            Self::Other(value)
        }
    }
}

pub enum Given<'a> {
    Absent,
    Null,
    Is(&'a Value),
}

pub fn given<'a>(payload: &'a Map, key: &str) -> Given<'a> {
    match payload.get(key) {
        None => Given::Absent,
        Some(Value::Null) => Given::Null,
        Some(value) => Given::Is(value),
    }
}

#[cfg(test)]
mod tests {
    use super::Command;

    #[test]
    fn the_released_order_and_each_commands_golden() {
        const PLAIN: &[&str] = &[
            "status",
            "settings",
            "describe",
            "defaults",
            "pending",
            "pending-all",
            "start-watcher",
            "stop-watcher",
            "strings",
            "history",
            "clear-history",
            "dashboard",
            "cancel-all",
            "failure-seen",
            "plugin-copy",
            "state-access",
            "demo",
            "power-action",
            "detection-check",
            "rescan",
            "host-app",
            "home-suggestion",
            "own-report",
        ];
        const WITH_ARGUMENT: &[&str] = &[
            "update",
            "enabled",
            "startup",
            "cancel",
            "reset-budget",
            "retry-now",
            "timeline",
            "statistics",
            "thread-enabled",
            "cancel-thread",
            "diagnostics",
            "preview-continuation",
            "interruption-recovery",
            "compatibility",
            "compat-import",
            "compat-refresh",
            "postpone",
            "release-hold",
            "thread-tier",
            "project-rule",
            "unpostpone",
            "conversation-message",
            "logs",
            "check-setting",
            "power-arm",
            "power-disarm",
            "once-words",
            "home-dismiss",
        ];
        assert!(
            Command::ALL
                .into_iter()
                .filter(|cmd| !cmd.takes_argument())
                .map(Command::name)
                .eq(PLAIN.iter().copied())
        );
        assert!(
            Command::ALL
                .into_iter()
                .filter(|cmd| cmd.takes_argument())
                .map(Command::name)
                .eq(WITH_ARGUMENT.iter().copied())
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../tests/golden/bridge");
        for (command, name) in Command::ALL
            .into_iter()
            .zip(PLAIN.iter().chain(WITH_ARGUMENT))
        {
            assert_eq!(command.name(), *name);
            assert_eq!(Command::from_name(name), Some(command));
            assert_eq!(command.takes_argument(), WITH_ARGUMENT.contains(name));
            assert!(root.join(format!("{name}.json")).is_file(), "{name}");
        }
    }
}
