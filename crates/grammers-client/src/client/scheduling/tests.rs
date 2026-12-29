use super::*;

#[test]
fn schedule_time_roundtrips_unix_and_when_online() {
    assert_eq!(ScheduleTime::WhenOnline.to_telegram_date(), 0x7fff_fffe);
    assert_eq!(
        ScheduleTime::from_telegram_date(0x7fff_fffe),
        ScheduleTime::WhenOnline
    );
    assert_eq!(
        ScheduleTime::AtUnix(1_700_000_000).to_telegram_date(),
        1_700_000_000
    );
    assert_eq!(
        ScheduleTime::from_telegram_date(1_700_000_000),
        ScheduleTime::AtUnix(1_700_000_000)
    );
}
