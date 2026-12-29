use super::devices::plain;
use antigravity_io::data::Home;
use app_antigravity::{
    errors::Pool,
    quota::{self, ResetEvidence},
    readiness::CreditGuard,
};
use std::path::Path;

pub struct Usage {
    pools: quota::Pools,
    gemini: ResetEvidence,
    claude: ResetEvidence,
}

impl Usage {
    pub fn read(desktop: &Path, cli: Option<&Path>, now: f64) -> Self {
        let mut limits = Vec::new();
        let mut unread = false;
        for (path, other) in [(Some(desktop), false), (cli, true)] {
            let Some(path) = path else { continue };
            if !plain(&path.join("conversation_summaries.db")) {
                unread = true;
                continue;
            }
            match Home::inspection(path) {
                Ok(home) => unread |= antigravity_cli::inspect_limits(&home, other, &mut limits),
                Err(_) => unread = true,
            }
        }
        let evidence = |pool| {
            let values: Vec<_> = limits
                .iter()
                .filter(|l| l.pool == pool)
                .map(|l| (l.stopped_at, l.reset_at))
                .collect();
            quota::newest_reset(&values)
        };
        let gemini = evidence(Pool::Gemini);
        let claude = evidence(Pool::ClaudeGpt);
        let pools = quota::Pools {
            gemini: quota::combined(Pool::Gemini, gemini, None, now, unread),
            claude_gpt: quota::combined(Pool::ClaudeGpt, claude, None, now, unread),
        };
        Self {
            pools,
            gemini,
            claude,
        }
    }
    pub fn reading(&self, pool: Pool, live_only: bool) -> (quota::Reading, bool) {
        let evidence = match pool {
            Pool::Gemini => self.gemini,
            Pool::ClaudeGpt => self.claude,
            Pool::Unknown => ResetEvidence::Unknown,
        };
        let safe = CreditGuard::AfterResetOnly.prevented();
        (
            quota::pool_usage(Some(&self.pools), pool, Some(safe), live_only),
            matches!(evidence, ResetEvidence::Conflicting { .. }),
        )
    }
}
