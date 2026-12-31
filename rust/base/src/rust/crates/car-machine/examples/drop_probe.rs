use car_machine::json::{Map, Str, Value};
use std::{hint::black_box, time::Instant};
fn row() -> Value {
    let mut m = Map::with_capacity(10);
    for key in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"] {
        m.insert(Str::lit(key), Value::from(7));
    }
    Value::Object(m)
}
fn main() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(|| {
            for _ in 0..std::env::args().nth(1).unwrap().parse::<usize>().unwrap() {
                let mut ns = 0;
                for _ in 0..100 {
                    let rows = black_box((0..10000).map(|_| row()).collect::<Vec<_>>());
                    let start = Instant::now();
                    drop(rows);
                    ns += start.elapsed().as_nanos();
                }
                let array = black_box(Value::Array((0..1000000).map(Value::from).collect()));
                let start = Instant::now();
                drop(array);
                let a = start.elapsed().as_nanos();
                let mut nested = Value::Null;
                for _ in 0..10000 {
                    nested = Value::Array(vec![nested]);
                }
                let nested = black_box(nested);
                let start = Instant::now();
                drop(nested);
                println!("{} {} {}", ns, a, start.elapsed().as_nanos());
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
