//! The public surface-job units are integer device pixels, with far edges
//! excluded. Conversion to DIPs happens only at the control and painter.
use crate::wire::{get, number, object};
use car_machine::json::{Str, Value};
use car_platform::ui::Pixels;

pub type BoxPx = [i32; 4];
pub fn edges(p: Pixels) -> BoxPx {
    [p.x, p.y, p.x + p.w, p.y + p.h]
}
pub fn pixels([x, y, r, b]: BoxPx) -> Pixels {
    Pixels::new(x, y, r - x, b - y)
}
pub fn contains([x, y, r, b]: BoxPx, (u, v): (i32, i32)) -> bool {
    x <= u && u < r && y <= v && v < b
}
pub fn round(x: f64) -> i32 {
    x.round_ties_even() as i32
}
pub fn across([x, y, r, b]: BoxPx, width: i32) -> BoxPx {
    [width - r, y, width - x, b]
}
pub fn list(v: &Value) -> &[Value] {
    if let Value::Array(items) = v {
        items
    } else {
        &[]
    }
}
pub fn array<const N: usize>(a: [i32; N]) -> Value {
    Value::Array(a.map(Value::from).into())
}
pub fn rect(v: &Value, k: &str) -> BoxPx {
    let a = list(get(v, k));
    std::array::from_fn(|i| a.get(i).and_then(number).unwrap_or_default() as i32)
}
pub fn set(v: &mut Value, k: &str, x: impl Into<Value>) {
    if let Value::Object(m) = v {
        m.insert(Str::new(k), x.into());
    }
}

pub trait Measure {
    fn size(&self, role: &str, words: &str, width: i32, wrap: bool) -> (i32, i32);
    /// Ascent and x-height. Bearings are still in physical left/right order.
    fn metrics(&self, role: &str) -> (f64, f64);
    fn ink(&self, role: &str, words: &str) -> (i32, i32);
}
#[derive(Debug)]
pub struct Plan {
    pub scale: f64,
    pub rtl: bool,
    pub size: [i32; 2],
    pub card: BoxPx,
    pub items: Vec<Value>,
    pub targets: Vec<(usize, BoxPx)>,
}
impl Plan {
    pub fn json(&self, tip: bool) -> Value {
        let targets = Value::Array(
            self.targets
                .iter()
                .map(|(i, r)| Value::Array(vec![(*i as u64).into(), array(*r)]))
                .collect(),
        );
        let mut v = object([
            ("size", array(self.size)),
            ("card", array(self.card)),
            ("items", self.items.clone().into()),
            ("targets", targets),
            ("scale", self.scale.into()),
        ]);
        if tip {
            set(&mut v, "rows", Value::Array(vec![]))
        }
        if self.rtl || !tip {
            set(&mut v, "rtl", self.rtl)
        }
        v
    }
    pub fn hit(&self, p: (i32, i32)) -> Option<usize> {
        self.targets
            .iter()
            .find(|(_, r)| contains(*r, p))
            .map(|&(i, _)| i)
    }
}
