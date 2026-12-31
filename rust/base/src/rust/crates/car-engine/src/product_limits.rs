//! Product-specific limits on exceptions to the ordinary schedule.
use crate::Engine;
use car_machine::json::Value;

#[derive(Default)]
struct Limits {
    capacity_retry_after: bool,
    forced_ordinary_cap: bool,
}

const PRODUCT: Limits = Limits {
    capacity_retry_after: matches!(
        car_machine::product_text!(capacity_retry_after, "").as_bytes(),
        b"yes"
    ),
    forced_ordinary_cap: matches!(
        car_machine::product_text!(forced_ordinary_cap, "").as_bytes(),
        b"yes"
    ),
};

pub(crate) fn capacity(wait: f64, after: &Value) -> f64 {
    PRODUCT.capacity(wait, after)
}

impl Engine {
    pub(crate) fn submission_caps(&self, forced: bool, relaxed: Option<&str>) -> (f64, f64) {
        self.caps(PRODUCT.relaxation(forced, relaxed))
    }
}

impl Limits {
    fn capacity(&self, wait: f64, after: &Value) -> f64 {
        if self.capacity_retry_after
            && let Value::Int(seconds) = after
            && let Some(seconds) = seconds.as_i64()
        {
            return wait.max(seconds as f64);
        }
        wait
    }

    fn relaxation<'a>(&self, forced: bool, relaxed: Option<&'a str>) -> Option<&'a str> {
        if self.forced_ordinary_cap && forced {
            None
        } else {
            relaxed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: Limits = Limits {
        capacity_retry_after: true,
        forced_ordinary_cap: true,
    };

    #[test]
    fn the_selected_product_controls_both_limits() {
        let names = include!("../../car-brand/src/product.in");
        let yes = |key: &str| names.entries().any(|row| row == (key, "yes"));
        assert_eq!(
            capacity(30., &Value::from(90)),
            if yes("capacity_retry_after") {
                90.
            } else {
                30.
            }
        );
        assert_eq!(
            PRODUCT.relaxation(true, Some("capacity")),
            (!yes("forced_ordinary_cap")).then_some("capacity")
        );
    }

    #[test]
    fn the_products_capacity_wait_is_a_floor() {
        assert_eq!(SAMPLE.capacity(30., &Value::from(90)), 90.);
        assert_eq!(SAMPLE.capacity(30., &Value::from(5)), 30.);
        assert_eq!(SAMPLE.capacity(30., &Value::Null), 30.);
        assert_eq!(Limits::default().capacity(30., &Value::from(90)), 30.);
    }

    #[test]
    fn the_product_can_keep_the_ordinary_day_on_send_now() {
        for reason in ["reset", "capacity"] {
            assert_eq!(SAMPLE.relaxation(true, Some(reason)), None);
            assert_eq!(SAMPLE.relaxation(false, Some(reason)), Some(reason));
            assert_eq!(
                Limits::default().relaxation(true, Some(reason)),
                Some(reason)
            );
        }
    }
}
