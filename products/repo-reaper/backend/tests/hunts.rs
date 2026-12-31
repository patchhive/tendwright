//! Whole hunts, night after night.

mod world;

use std::{collections::BTreeMap, time::Duration};

use repo_reaper::db;
use world::*;

/// One test, because the settings are read once per process.
#[tokio::test(flavor = "multi_thread", worker_threads = 12)]
async fn hunts() {
    let night = start(true).await;
    nightly_hunts_do_not_repeat_themselves(&night).await;
    a_busy_database_loses_nothing(&night).await;
    std::fs::remove_dir_all(night.folder).unwrap();
}

async fn nightly_hunts_do_not_repeat_themselves(night: &Night) {
    // An issue from before: a long discussion, a stranger who copied our marker, and the comments
    // that two older versions left behind.
    let unfixable = "acme/app#1";
    let old =
        |run: &str| format!("<!-- patchhive:repo-reaper:{unfixable}:{run}:attempt -->\nold {run}");
    let copied = [
        old("run-9"),
        format!("<!-- patchhive:repo-reaper:{unfixable} -->\nmine"),
    ];
    {
        let mut world = night.world();
        (0..120).for_each(|_| world.comment(unfixable, "reporter", "me too"));
        world.comment(unfixable, BOT, &old("outcome:run-1"));
        world.comment(unfixable, BOT, &old("run-2"));
        copied
            .iter()
            .for_each(|text| world.comment(unfixable, "stranger", text));
    }

    for _ in 0..5 {
        night.hunt("acme/app").await;
    }

    // How often the AI was asked for a patch, and what the only comment says in the end.
    let expected = [
        ("unfixable", 1, "could not produce a concrete patch"),
        ("covered", 0, "existing open pull request"),
        ("bad-review", 1, "could not be applied"),
        ("ai-down", 5, "held"),
        ("judge-down", 5, "could not produce a concrete patch"),
        ("blocked", 1, "trust_gate_blocked"),
        ("gate-down", 5, "trust_gate_unavailable"),
        ("rejected", 1, "smith_rejected"),
        ("comments-down", 5, ""),
    ];
    let mut wrong = BTreeMap::new();
    for (index, (title, patches, says)) in expected.into_iter().enumerate() {
        let world = night.world();
        let mut ours = world.by_bot(&format!("acme/app#{}", index + 1));
        if title == "unfixable" {
            assert_eq!(
                ours.remove(0),
                old("outcome:run-1"),
                "older comments stay as they are"
            );
        }
        let good = match ours.as_slice() {
            // It can't tell whether it has commented before, so it must not comment.
            [] => title == "comments-down",
            [comment] => comment.contains(says) && title != "comments-down",
            _ => false,
        };
        if !good || world.patches_asked(title) != patches {
            let last = ours
                .last()
                .map(|text| text.lines().skip(2).collect::<Vec<_>>());
            wrong.insert(
                title,
                (world.patches_asked(title), ours.len(), format!("{last:?}")),
            );
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    {
        let world = night.world();
        assert_eq!(world.trespasses, 0);
        let theirs = world
            .comments
            .iter()
            .filter(|(_, author, _)| author == "stranger");
        assert!(theirs.map(|(_, _, text)| text).eq(&copied));
    }

    // A quiet night costs nothing, and the run's history says why nothing was done.
    let quiet = "acme/quiet";
    let asked = || night.world().asked.len();
    night.hunt(quiet).await;
    let before = asked();
    let history = night.hunt(quiet).await;
    assert_eq!(asked(), before, "nothing changed, so no AI may be asked");
    assert!(
        history.contains("acme/quiet/issues/1. RepoReaper could not fix"),
        "{history}"
    );

    let shown = night.press_run("discovery", "").await;
    assert_eq!(
        asked(),
        before,
        "looking everywhere is no reason to try again"
    );
    assert!(shown.contains("run RepoReaper on acme/quiet"), "{shown}");
    night.press_run("direct", quiet).await;
    assert!(
        asked() > before,
        "a run aimed at the repository tries again"
    );

    // Whatever a person does to the issue ends the wait, once.
    let patches = || night.world().patches_asked("unfixable");
    let mut so_far = patches();
    let changes: [fn(&mut World); 4] = [
        |world| world.comment("acme/quiet#1", "reporter", "It needs an empty file"),
        |world| world.comments.last_mut().unwrap().2.push_str(" and Linux"),
        // Past the 500 characters that the AI gets to see.
        |world| world.issues.get_mut("acme/quiet").unwrap()[0].2.push('!'),
        |_| {
            // Long ago, and still in the same order.
            let sql = "UPDATE repo_reaper_issue_attempts SET finished_at='2000' || substr(finished_at, 5)";
            db::get_conn().unwrap().execute(sql, []).unwrap();
        },
    ];
    for (index, change) in changes.into_iter().enumerate() {
        change(&mut night.world());
        night.hunt(quiet).await;
        night.hunt(quiet).await;
        so_far += 1;
        assert_eq!(patches(), so_far, "change {index}");
    }
    assert_eq!(night.world().by_bot("acme/quiet#1").len(), 1);
}

async fn a_busy_database_loses_nothing(night: &Night) {
    let count = |sql: &str| -> i64 {
        let conn = db::get_conn().unwrap();
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    };

    // One connection for nine workers: 120 attempts are paid for, and each is saved once.
    let paid = night.world().patches_asked("unfixable");
    let mut held = all_free_connections();
    held.pop();
    for _ in 0..4 {
        night.press_run("direct", "acme/many").await;
    }
    drop(held);
    let attempts = "SELECT COUNT(*) FROM repo_reaper_issue_attempts WHERE repo='acme/many'";
    assert_eq!(night.world().patches_asked("unfixable") - paid, 120);
    assert_eq!(count(attempts), 120);
    assert_eq!(count(&format!("{attempts} AND status='running'")), 0);
    for kind in ["attempt.started", "attempt.finished"] {
        let events = format!(
            "SELECT COUNT(*) FROM repo_reaper_run_artifacts AS event JOIN repo_reaper_issue_attempts
             ON attempt_id=repo_reaper_issue_attempts.id WHERE repo='acme/many' AND kind='{kind}'"
        );
        assert_eq!(count(&events), 120, "{kind}");
    }

    // No connection becomes free: no attempt, no comment and no AI, and an unreadable policy
    // still refuses.
    let ((), shown) = tokio::join!(
        async {
            until(|| !night.world().held.is_empty()).await;
            let refusal = db::github_write_refusal(&night.state.http, "acme/full")
                .await
                .unwrap();
            assert!(refusal.contains("Could not read"), "{refusal}");
            let lost = "could not save an attempt on acme/full#1, so it is not made";
            until(|| String::from_utf8_lossy(&LOG.lock().unwrap()).contains(lost)).await;
            night.world().held.clear();
        },
        night.press_run("direct", "acme/full"),
    );
    assert!(shown.contains("so it is not made"), "{shown}");
    let asked = night.world().asked.clone();
    let about = asked.iter().filter(|(_, about)| about == "full-at-start");
    assert_eq!(about.map(|(role, _)| *role).collect::<Vec<_>>(), ["scout"]);
    assert!(night.world().by_bot("acme/full#1").is_empty());
    let attempts = "SELECT COUNT(*) FROM repo_reaper_issue_attempts WHERE repo='acme/full'";
    assert_eq!(count(attempts), 0);

    // All connections are in use when the pull request opens.
    night.press_run("direct", "acme/open").await;
    let pull = db::tracked_pull_request("acme/open", 7).await.unwrap();
    assert!(pull.is_some_and(|pull| pull.accepts_follow_up()));
    let fixed = "SELECT COUNT(*) FROM repo_reaper_issue_attempts
        WHERE repo='acme/open' AND status='fixed' AND pr_number=7";
    assert_eq!(count(fixed), 1);

    // Another program is writing for longer than SQLite waits. A cost is still counted once.
    let writer = db::get_conn().unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let work = || db::update_perf("busy", "", "", "", "fixed", 1.0);
    let release = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        writer.execute_batch("COMMIT").unwrap();
    };
    let (saved, ()) = tokio::join!(db::save("a cost", work), release);
    saved.unwrap();
    let cost = "SELECT CAST(total_cost_usd AS INTEGER) FROM repo_reaper_agent_performance WHERE agent_name='busy'";
    assert_eq!(count(cost), 1);
}
