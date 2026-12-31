//! Measure validated, ordered store reads on private copies of the tick fixture's SQLite file.

use std::hint::black_box;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use car_machine::domain::newtypes::{HomeKey, InterruptionId, ThreadId};
use car_machine::domain::states::RecordState;
use car_machine::json::Str;
use car_store::Store;

use super::{Row, alloc, flag, number_flag};
use crate::links::Probe;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Interleave the two equivalent workloads, alternating which is timed first in each round.
/// This keeps a shift in CPU or disk load from always favoring the same entry point.
fn measure_pair(
    names: [&str; 2],
    rows: usize,
    samples: usize,
    warmup: usize,
    mut reads: [&mut dyn FnMut() -> Result<usize, String>; 2],
) -> Result<Vec<Row>, String> {
    let mut check = |index: usize| -> Result<(), String> {
        let count = reads[index]()?;
        if count != rows {
            let name = names[index];
            return Err(format!("{name}: expected {rows} rows, got {count}"));
        }
        Ok(())
    };
    for round in 0..warmup {
        for index in [round % 2, 1 - round % 2] {
            check(index)?;
        }
    }
    let mut times = [Vec::with_capacity(samples), Vec::with_capacity(samples)];
    for round in 0..samples {
        for index in [round % 2, 1 - round % 2] {
            let start = Instant::now();
            check(index)?;
            times[index].push(start.elapsed().as_nanos() as u64);
        }
    }
    let mut result = Vec::with_capacity(2);
    for (index, (name, times)) in names.into_iter().zip(times).enumerate() {
        alloc::start();
        let counted = check(index);
        let counts = alloc::stop();
        counted?;
        let mut row = Row::of(name, Some(rows as u64), &times);
        row.allocs = Some(counts.allocations as f64);
        row.alloc_bytes = Some(counts.bytes as f64);
        println!(
            "{name} {rows} rows: {:.2} rows/ms at p50",
            rows as f64 / row.p50
        );
        result.push(row);
    }
    Ok(result)
}

pub fn run(arguments: &[String]) -> Result<Vec<Row>, String> {
    let fixtures =
        PathBuf::from(flag(arguments, "--fixtures").ok_or("--fixtures DIR is required")?);
    let samples: usize = number_flag(arguments, "--samples", 20)?;
    let warmup: usize = number_flag(arguments, "--warmup", 2)?;
    if samples == 0 {
        return Err("--samples must be positive".into());
    }
    let sizes = flag(arguments, "--records").unwrap_or("10,100,1000");
    let mut result = Vec::new();
    for size in sizes.split(',') {
        let records: usize = size
            .parse()
            .map_err(|_| format!("invalid record count {size}"))?;
        if records == 0 {
            return Err("--records must be positive".into());
        }
        let folder = std::env::temp_dir().join(format!(
            "car-v0629-r3-bench-store-{}-{records}",
            std::process::id()
        ));
        std::fs::create_dir(&folder).map_err(|error| error.to_string())?;
        let scratch = Scratch(folder);
        std::fs::copy(
            fixtures
                .join(format!("records-{records}"))
                .join("state/state.sqlite"),
            scratch.0.join("state.sqlite"),
        )
        .map_err(|error| error.to_string())?;
        let store = Store::open(&scratch.0, Arc::new(Probe)).map_err(|error| error.to_string())?;
        let states: Vec<RecordState> = RecordState::ALL
            .iter()
            .copied()
            .filter(|state| state.is_waiting())
            .collect();
        let words: Vec<String> = states
            .iter()
            .map(|state| state.as_str().to_owned())
            .collect();
        let home = HomeKey::lit("");
        let rows = store
            .records_in(&words, Some(""))
            .map_err(|error| error.to_string())?;
        let typed = store
            .records_with(&states, Some(&home))
            .map_err(|error| error.to_string())?;
        if rows.len() != records || typed.iter().map(|row| row.to_row()).ne(rows.iter()) {
            return Err("fixture rows differ from the ordered typed read".into());
        }
        let ids = rows
            .iter()
            .map(|row| {
                InterruptionId::new(Str::new(
                    car_store::value::text_of(row, "interruption_id").expect("validated ID"),
                ))
            })
            .collect::<Vec<_>>();
        let threads = rows
            .iter()
            .map(|row| {
                ThreadId::new(Str::new(
                    car_store::value::text_of(row, "thread_id").expect("validated thread"),
                ))
            })
            .collect::<Vec<_>>();
        let batch = store
            .read_facts(&ids, &threads)
            .map_err(|error| error.to_string())?;
        if batch
            .records
            .iter()
            .map(|row| row.as_ref().map(|row| row.to_row()))
            .ne(rows.iter().map(Some))
        {
            return Err("fixture rows differ from batched reads".into());
        }
        result.extend(measure_pair(
            ["store-rows", "store-typed"],
            records,
            samples,
            warmup,
            [
                &mut || {
                    let found = store
                        .records_in(&words, Some(""))
                        .map_err(|error| error.to_string())?;
                    Ok(black_box(found).len())
                },
                &mut || {
                    let found = store
                        .records_with(&states, Some(&home))
                        .map_err(|error| error.to_string())?;
                    Ok(black_box(found).len())
                },
            ],
        )?);
        result.extend(measure_pair(
            ["store-scalar-facts", "store-batch-facts"],
            records,
            samples,
            warmup,
            [
                &mut || {
                    let mut count = 0;
                    for (id, thread) in ids.iter().zip(&threads) {
                        let record = store.record(id).map_err(|error| error.to_string())?;
                        black_box(
                            store
                                .thread_enabled(
                                    thread.as_text().as_str().expect("validated thread"),
                                )
                                .map_err(|error| error.to_string())?,
                        );
                        count += usize::from(black_box(record).is_some());
                    }
                    Ok(count)
                },
                &mut || {
                    let found = store
                        .read_facts(&ids, &threads)
                        .map_err(|error| error.to_string())?;
                    black_box(found.thread_enabled);
                    Ok(black_box(found.records)
                        .iter()
                        .filter(|record| record.is_some())
                        .count())
                },
            ],
        )?);
    }
    Ok(result)
}
