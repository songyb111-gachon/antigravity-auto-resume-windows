//! Applications without compatibility measurements cannot inherit the native engine's
//! evidence, its account cleanup, its hook installation or its scheduled power task.
use crate::measured::Table;
use crate::seam::{Edges, Unavailable};
use crate::vocabulary::{AutoResult, Measurement, OptionKey};
use car_machine::json::Value;
use car_policy::plug::Point;
use std::collections::BTreeMap;

pub(super) struct NoEvidence;

impl Edges for NoEvidence {
    fn default_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn default_live_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn table_for(&self, _: Option<&str>) -> Result<Table, Unavailable> {
        Err(Unavailable)
    }
    fn checked_for(
        &self,
        _: Option<&str>,
    ) -> Result<BTreeMap<Measurement, AutoResult>, Unavailable> {
        Err(Unavailable)
    }
    fn sending_points(&self) -> Vec<Point> {
        crate::product::edges::sending_points()
    }
    fn hook_follow(&self, _: bool) {}
    fn power_tasks_follow(&self, _: bool) {}
    fn account_forget(&self) {}
    fn usage_touched(&self, _: OptionKey) -> Vec<i64> {
        Vec::new()
    }
    fn usage_order_problem(
        &self,
        _: &BTreeMap<String, BTreeMap<OptionKey, i64>>,
        windows: &[i64],
    ) -> (Option<String>, Option<String>) {
        (
            (!windows.is_empty()).then(|| "unavailable".to_owned()),
            None,
        )
    }
    fn usage_previews(&self, _: f64) -> Vec<(i64, Option<String>)> {
        Vec::new()
    }
    fn wording_problem(&self, _: &Value) -> Option<String> {
        Some("unavailable".to_owned())
    }
    fn wording_limit(&self) -> i64 {
        0
    }
    fn wording_placeholders(&self) -> Vec<String> {
        Vec::new()
    }
}
