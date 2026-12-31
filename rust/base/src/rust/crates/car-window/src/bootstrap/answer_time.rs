use super::*;

struct Reader;
impl Hearing for Reader {
    fn line(&self, _: &str) {}
    fn ask(&self, _: Option<String>) -> bool {
        std::thread::sleep(Duration::from_secs(6));
        true
    }
}

#[test]
fn the_bootstrap_charges_work_but_not_time_reading_notes() {
    let request = Request::update("2", false, None);
    let limit = Duration::from_secs(5);
    let answer = tests::drive(
        r#"
[Console]::WriteLine('ask: install v2')
if ([Console]::ReadLine() -ne 'install') { exit 9 }
exit 0
"#,
        limit,
        &request,
        &Reader,
    );
    assert_eq!(answer.end, End::Done(0), "{answer:?}");
    let active = tests::drive("Start-Sleep -Seconds 7", limit, &request, &Reader);
    assert_eq!(active.end, End::Running, "{active:?}");
}
