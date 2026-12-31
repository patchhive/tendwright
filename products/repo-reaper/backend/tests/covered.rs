//! Whether somebody already works on an issue, asked before any patch is paid for.

mod world;

use world::*;

/// One test, because the settings are read once per process.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn covered() {
    let night = start(false).await;
    let other = "acme/another";
    for (what, repo, parent, branch_on, opens) in [
        ("an old branch", "acme/alone", "", "bot/alone", false),
        ("GitHub does not say", "acme/alone", "", "down", false),
        (
            "the fork's branch",
            "acme/alone",
            other,
            "bot/alone-1",
            false,
        ),
        (
            "another fork's branch",
            "acme/alone",
            other,
            "bot/alone",
            true,
        ),
        ("a pull request elsewhere", "acme/mention", "", "", true),
    ] {
        forget_pushed_branches(&night);
        {
            let mut world = night.world();
            world.asked.clear();
            (world.parent, world.branch_on) = (parent, branch_on);
        }
        let shown = night.press_run("direct", repo).await;
        let mut world = night.world();
        let asked = world.asked.iter().filter(|(role, _)| *role == "reaper");
        assert_eq!(asked.count(), usize::from(opens), "{what}: {shown}");
        let pulls = std::mem::take(&mut world.pulls);
        assert_eq!(pulls.len(), usize::from(opens), "{what}: {shown}");
    }
    std::fs::remove_dir_all(night.folder).unwrap();
}
