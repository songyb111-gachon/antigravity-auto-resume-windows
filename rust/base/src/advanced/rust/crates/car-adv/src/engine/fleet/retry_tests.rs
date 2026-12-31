use super::*;

#[test]
fn a_refusal_retries_only_the_unwritten_lines() {
    for refused in [WROTE, IGNORED] {
        let memory = Mutex::new(Memory::default());
        let mut journal = Vec::new();
        let result = record_lines(
            &memory,
            OK,
            3,
            || Ok(10.0),
            |code| {
                if code == refused {
                    return Err(());
                }
                journal.push(code);
                Ok(())
            },
        );
        assert_eq!(result, Err(()));
        assert_eq!(lock(&memory).ignored_told, None);
        for ignored in [3, 4] {
            record_lines(
                &memory,
                OK,
                ignored,
                || Ok(11.0),
                |code| {
                    journal.push(code);
                    Ok::<_, ()>(())
                },
            )
            .unwrap();
        }
        assert_eq!(journal, [WROTE, IGNORED]);
        assert_eq!(lock(&memory).ignored_told, Some(11.0));
    }
}
