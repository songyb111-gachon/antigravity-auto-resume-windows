use super::*;

fn scan(sizes: &[u32]) -> (Result<Vec<Holder>, AdapterError>, Vec<u32>) {
    let mut calls = Vec::new();
    let result = inventory(WIN32_ERROR(0), |buffer, needed, count| {
        assert_eq!(buffer.len(), *count as usize);
        let n = sizes[calls.len().min(sizes.len() - 1)];
        calls.push(*count);
        *needed = n;
        if n > *count {
            return ERROR_MORE_DATA;
        }
        *count = n;
        for (i, info) in buffer.iter_mut().take(n as usize).enumerate() {
            info.Process.dwProcessId = i as u32 + 1;
            info.Process.ProcessStartTime.dwHighDateTime = 2;
            info.Process.ProcessStartTime.dwLowDateTime = i as u32;
        }
        WIN32_ERROR(0)
    });
    (result, calls)
}

#[test]
fn ordinary_answers_take_one_walk() {
    for n in [1, 0, 16] {
        let (result, calls) = scan(&[n]);
        assert_eq!(
            result.unwrap(),
            (0..n)
                .map(|i| Holder {
                    pid: i + 1,
                    created: (2 << 32) + u64::from(i),
                })
                .collect::<Vec<_>>()
        );
        assert_eq!(calls, [16]);
    }
}

#[test]
fn growth_still_has_three_retries() {
    for sizes in [&[17][..], &[1024], &[17, 18, 19, 7]] {
        let (result, calls) = scan(sizes);
        assert_eq!(result.unwrap().len(), *sizes.last().unwrap() as usize);
        assert_eq!(
            &calls[1..],
            if sizes.len() == 1 { sizes } else { &sizes[..3] }
        );
    }
    let (result, calls) = scan(&[17, 18, 19, 20]);
    assert_eq!(result, Err(AdapterError("resource_inventory_unstable")));
    assert_eq!(calls.len(), 4);
    assert_eq!(
        scan(&[1025]).0,
        Err(AdapterError("resource_inventory_failed"))
    );
}

#[test]
fn refusals_keep_their_words() {
    assert_eq!(
        inventory(WIN32_ERROR(5), |_, _, _| unreachable!()),
        Err(AdapterError("resource_registration_failed"))
    );
    assert_eq!(
        inventory(WIN32_ERROR(0), |_, _, _| WIN32_ERROR(5)),
        Err(AdapterError("resource_inventory_failed"))
    );
}
