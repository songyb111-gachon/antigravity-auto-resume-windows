//! The one place that knows the PC's number signs and what day it is, for all the advanced pages write themselves.
use car_window::data::Data;

/// For words made where no window's data is at hand: rows and lines the edition hands to the standard pages. A time is
/// written without its date on its own day, so there is always a now.
pub fn today() -> Data {
    let mut d = Data::default();
    d.now = car_platform::ui::desktop::seconds();
    d
}
pub struct Numbers {
    decimal: String,
    separator: String,
    groups: Vec<usize>,
}
impl Numbers {
    pub fn for_locale(locale: Option<&str>) -> Self {
        let (decimal, separator, groups) = car_platform::ui::popup::number_symbols(locale);
        Self {
            decimal,
            separator,
            groups,
        }
    }
    pub fn user() -> Self {
        Self::for_locale(None)
    }
    pub fn count(&self, n: i64) -> String {
        let digits = n.unsigned_abs().to_string();
        let mut end = digits.len();
        let mut parts = Vec::new();
        let mut width = 0;
        for &size in &self.groups {
            if size != 0 {
                width = size
            }
            while width > 0 && end > width {
                parts.push(&digits[end - width..end]);
                end -= width;
                if size != 0 {
                    break;
                }
            }
        }
        parts.push(&digits[..end]);
        parts.reverse();
        let mut text = parts.join(&self.separator);
        if n < 0 {
            text.insert(0, '-')
        }
        text
    }
    pub fn megabytes(&self, bytes: f64) -> String {
        self.share(bytes / 1048576.)
    }
    /// To a tenth, and whole where it is whole.
    pub fn share(&self, n: f64) -> String {
        let rounded = (n * 10.).round() / 10.;
        if rounded == 0. {
            "0".into()
        } else {
            rounded.to_string().replace('.', &self.decimal)
        }
    }
}
#[test]
fn regression_analytics_uses_windows_number_symbols() {
    let de = Numbers::for_locale(Some("de-DE"));
    assert_eq!(
        (de.count(1234), de.share(1.5)),
        ("1.234".into(), "1,5".into())
    );
    let india = Numbers {
        decimal: ".".into(),
        separator: ",".into(),
        groups: vec![3, 2, 0],
    };
    assert_eq!(india.count(123456789), "12,34,56,789");
    assert_eq!(india.share(2.), "2");
}

#[test]
fn megabytes_have_the_pcs_decimal_sign() {
    let mb = |locale, n: f64| Numbers::for_locale(Some(locale)).megabytes(n * 1048576.);
    assert_eq!([mb("de-DE", 1.5), mb("en-US", 1.5)], ["1,5", "1.5"]);
    assert_eq!([mb("de-DE", 20.), mb("de-DE", 0.)], ["20", "0"]);
}
