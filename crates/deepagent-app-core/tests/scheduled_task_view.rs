use deepagent_app_core::ScheduledTaskView;
use deepagent_runtime::schedule::ScheduledTask;

fn task(cron: &str) -> ScheduledTask {
    ScheduledTask {
        id: "abcd1234".into(),
        cron: cron.into(),
        prompt: "brief the workspace".into(),
        created_at: 1_700_000_000_000,
        last_fired_at: None,
        recurring: Some(true),
        permanent: None,
        automation: None,
    }
}

#[test]
fn projection_uses_the_shared_next_occurrence() {
    let view = ScheduledTaskView::from_task(&task("0 9 * * *"));
    assert_eq!(view.id, "abcd1234");
    assert!(view.recurring);
    assert!(view.next_run_at.is_some_and(|next| next > view.created_at));
}

#[test]
fn unreadable_cron_stays_listed_without_a_next_run() {
    let view = ScheduledTaskView::from_task(&task("not a cron"));
    assert_eq!(view.cron, "not a cron");
    assert_eq!(view.next_run_at, None);
}
