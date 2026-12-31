//! The pages that show what RepoReaper's pull requests came to.

use std::sync::Arc;

use axum::{extract::State, http::StatusCode, response::Response, routing::get, Router};
use chrono::{DateTime, TimeDelta, Utc};

use crate::{
    contributions::{view, Counts, Outcome, PullRequest, Shown, View, ENOUGH_FOR_A_SHARE},
    later::Fate,
    site::{escape, icon, page, whole_page},
    state::AppState,
};

type Site = State<Arc<AppState>>;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/", get(|site: Site| show(site, "/", overview)))
        .route(
            "/activity",
            get(|site: Site| show(site, "/activity", activity)),
        )
        .route(
            "/statistics",
            get(|site: Site| show(site, "/statistics", statistics)),
        )
        .route(
            "/milestones",
            get(|site: Site| show(site, "/milestones", milestones)),
        )
}

/// More than anyone scrolls through. The API has them all.
const SHOWN: usize = 100;

async fn show(State(state): Site, here: &str, make: fn(&View) -> Response) -> Response {
    match view(&state) {
        Ok(view) => make(&view),
        Err(error) => {
            tracing::error!("the pull requests could not be shown: {error:#}");
            let text =
                "<p class=\"panel bad\">The registry can't read its own records right now.</p>";
            page(
                StatusCode::INTERNAL_SERVER_ERROR,
                here,
                "Something is wrong",
                "",
                text,
            )
        }
    }
}

fn overview(view: &View) -> Response {
    let mut latest = view
        .pull_requests
        .iter()
        .filter(|shown| !shown.own_repository)
        .take(3)
        .peekable();
    let latest = if latest.peek().is_none() {
        String::new()
    } else {
        format!(
            "<section class=\"panel list\"><div class=\"tools\"><h2>Latest pull requests</h2><a href=\"/activity\">All activity</a></div>\n{}</section>",
            list(latest)
        )
    };
    let first = first_merge(view).map_or(String::new(), |pull| {
        format!(
            "<section class=\"panel first\">{}<p><a href=\"/milestones\">What happened next</a></p></section>",
            first_merge_story(pull, "First milestone · ")
        )
    });
    let body = format!(
        "<section class=\"hero\"><img class=\"waves\" src=\"/waves.svg\" alt=\"\">
<div class=\"intro\"><p class=\"label\">{}Tendwright / public registry</p>
<h1>Every fix, in the open</h1>
<p>RepoReaper looks for open issues it can fix and offers the maintainers a pull request. Each cell is one of them, whatever came of it.</p>
<div class=\"row\"><a class=\"button primary\" href=\"/activity\">See the activity</a><a class=\"button\" href=\"/opt-out\">Opt out a repository</a></div></div>
{}</section>
{}
{first}
{latest}
{}",
        icon("cell"),
        honeycomb(&view.pull_requests),
        tiles(&view.others),
        freshness(view),
    );
    whole_page(StatusCode::OK, "/", "Every fix, in the open", &body)
}

/// The cells of the honeycomb by row, each with its turn to be filled. The bee has none.
const CELLS: [&[Option<usize>]; 4] = [
    &[Some(9), Some(8)],
    &[Some(2), Some(4), Some(5)],
    &[Some(10), Some(3), None, Some(0)],
    &[Some(7), Some(1), Some(6)],
];

fn honeycomb(pulls: &[Shown]) -> String {
    let rows: String = CELLS
        .iter()
        .map(|row| {
            let cells: String = row
                .iter()
                .map(|turn| match turn.map(|turn| pulls.get(turn)) {
                    None => "<span class=\"hex bee\"><img src=\"/icon.webp\" alt=\"\" width=\"80\" height=\"75\"></span>".into(),
                    Some(None) => "<span class=\"hex empty\"></span>".into(),
                    Some(Some(shown)) => {
                        let pull = &shown.pull;
                        let (class, word) = badge(pull);
                        let name = escape(&format!(
                            "{word}: {} #{}, {}",
                            pull.repository, pull.number, pull.title
                        ));
                        format!(
                            "<a class=\"hex {class}\" href=\"{}\" title=\"{name}\" aria-label=\"{name}\">{}<b>#{}</b></a>",
                            escape(&pull.url),
                            icon(class),
                            pull.number
                        )
                    }
                })
                .collect();
            format!("<div class=\"line\">{cells}</div>")
        })
        .collect();
    let places = CELLS.iter().flat_map(|row| row.iter()).flatten().count();
    let newest = if pulls.len() > places {
        format!("<span>The newest {places}</span>")
    } else {
        String::new()
    };
    format!("<div class=\"comb\">{rows}<p class=\"key\"><span class=\"merged\"><i></i>Merged</span><span class=\"closed\"><i></i>Closed</span><span class=\"open\"><i></i>Open</span>{newest}</p></div>")
}

fn tiles(counts: &Counts) -> String {
    let tile = |class: &str, number: usize, one: &str, many: &str| {
        let words = if number == 1 { one } else { many };
        format!("<div class=\"{class}\"><dt><i></i>{words}</dt><dd>{number}</dd></div>")
    };
    format!(
        "<dl class=\"stats\">{}{}{}{}</dl>\n<p class=\"note\">In other people's repositories. <a href=\"/statistics\">Our own are counted apart.</a></p>",
        tile("merged", counts.merged, "Fix merged", "Fixes merged"),
        tile("helped", counts.repositories_helped, "Project helped", "Projects helped"),
        tile("open", counts.open, "Waiting for an answer", "Waiting for an answer"),
        tile("closed", counts.closed_without_merge, "Closed without merging", "Closed without merging"),
    )
}

fn activity(view: &View) -> Response {
    let mut text = if view.pull_requests.is_empty() {
        "<p class=\"panel\">There is nothing to show yet.</p>".to_string()
    } else {
        format!(
            "<section class=\"panel list\">{}</section>",
            list(view.pull_requests.iter().take(SHOWN))
        )
    };
    if view.pull_requests.len() > SHOWN {
        text += &format!("<p class=\"note\">These are the newest {SHOWN}. <a href=\"/v1/public/contributions\">The data</a> has all of them.</p>");
    }
    if view.not_named > 0 {
        text += &format!(
            "<p class=\"note\">{} more in repositories that opted out. They are counted and not named.</p>",
            view.not_named
        );
    }
    text += &freshness(view);
    let lead = "Every public pull request that RepoReaper opened, newest first.";
    page(StatusCode::OK, "/activity", "Activity", lead, &text)
}

fn list<'a>(pulls: impl Iterator<Item = &'a Shown>) -> String {
    let rows: String = pulls
        .map(|shown| {
            let pull = &shown.pull;
            let (class, word) = badge(pull);
            let own = if shown.own_repository {
                " · our own repository"
            } else {
                ""
            };
            format!(
                "<li><a class=\"item {class}\" href=\"{}\"><span class=\"tile\">{}</span><span class=\"what\">{}<small>{} #{}{own} · {}</small></span><span class=\"status\"><i></i>{word}</span></a></li>\n",
                escape(&pull.url),
                icon(class),
                escape(&pull.title),
                escape(&pull.repository),
                pull.number,
                history(shown),
            )
        })
        .collect();
    format!("<ul class=\"items\">\n{rows}</ul>")
}

/// The name of its color and icon, and the word for people.
fn badge(pull: &PullRequest) -> (&'static str, &'static str) {
    match pull.outcome {
        Outcome::Merged => ("merged", "Merged"),
        Outcome::ClosedWithoutMerge => ("closed", "Closed"),
        Outcome::Open if pull.draft => ("draft", "Draft"),
        Outcome::Open => ("open", "Open"),
    }
}

fn history(shown: &Shown) -> String {
    let pull = &shown.pull;
    let opened = format!("opened {}", day(&pull.opened_at));
    let Some(finished) = &pull.finished_at else {
        return opened;
    };
    match pull.outcome {
        Outcome::Open => opened,
        Outcome::Merged => format!("{opened}, merged {}{}", day(finished), afterwards(shown)),
        Outcome::ClosedWithoutMerge => format!("{opened}, closed {}", day(finished)),
    }
}

fn afterwards(shown: &Shown) -> String {
    let Some(later) = &shown.later else {
        return String::new();
    };
    if let Some(change) = &later.change {
        let what = if change.reverts {
            "reverted"
        } else {
            "changed again"
        };
        return format!(", {what} {}", day(&change.at));
    }
    match later.checks.last_key_value() {
        Some((days, Fate::StillThere)) => format!(", still there after {days} days"),
        _ => String::new(),
    }
}

/// Only fixes in other people's repositories.
fn later_table(view: &View) -> String {
    let rows: String = view
        .others
        .later
        .iter()
        .map(|counts| {
            format!(
                "<tr><th scope=\"row\">After {} days</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                counts.days, counts.still_there, counts.changed, counts.reverted, counts.waiting + counts.cannot_tell
            )
        })
        .collect();
    let unclear: usize = view
        .others
        .later
        .iter()
        .map(|counts| counts.cannot_tell)
        .sum();
    let unclear = if unclear == 0 {
        ""
    } else {
        " Some can't be told, such as when a file is too large to read."
    };
    format!(
        "<section class=\"panel\"><h2>Is the fix still there?</h2><table class=\"later\">
<thead><tr><th scope=\"col\">Merged fixes</th><th scope=\"col\">Still there</th><th scope=\"col\">Changed</th><th scope=\"col\">Reverted</th><th scope=\"col\">Not known</th></tr></thead>
<tbody>
{rows}</tbody></table>
<p>Changed means that someone edited or removed a line of the fix. That can have nothing to do with the fix, so it isn't counted as a failure. A fix that isn't old enough yet counts as not known.{unclear} Only other people's repositories are in this table.</p></section>"
    )
}

fn statistics(view: &View) -> Response {
    let row = |class: &str, name: &str, number: fn(&Counts) -> usize| {
        format!(
            "<tr class=\"{class}\"><th scope=\"row\"><i></i>{name}</th><td>{}</td><td>{}</td></tr>\n",
            number(&view.others),
            number(&view.own)
        )
    };
    let finished = view.others.merged + view.others.closed_without_merge;
    let share = match view.others.merged_percent {
        Some(percent) => format!("Of the {finished} finished pull requests in other people's repositories, {percent}% were merged."),
        None => format!("A percentage appears here once {ENOUGH_FOR_A_SHARE} pull requests in other people's repositories are finished. So far it's {finished}, and a share of so few would mean little."),
    };
    let account = view
        .account
        .as_deref()
        .map_or("the watched account".into(), |name| {
            let name = escape(name);
            format!("<a href=\"https://github.com/{name}\">{name}</a>")
        });
    let body = format!(
        "<section class=\"panel\"><table>
<thead><tr><th scope=\"col\">Pull requests</th><th scope=\"col\">Other people's repositories</th><th scope=\"col\">Our own</th></tr></thead>
<tbody>
{}{}{}{}{}</tbody></table>
<p>{share}</p></section>
{}
<section class=\"panel\"><h2>How this is counted</h2>
<ul>
<li>The registry asks GitHub every hour. No install reports its own numbers, so you can check each one on the <a href=\"/activity\">activity page</a>.</li>
<li>A pull request counts for RepoReaper when it comes from {account}, from a branch that RepoReaper named, with RepoReaper's signature. Anything else that account opens is left out.</li>
<li>One that was closed without merging stays in the count.</li>
<li>Merged means that a maintainer accepted it.</li>
<li>After 30, 60 and 90 days the registry looks for the fix's lines in the project. When one is gone, it finds the commit that changed it. A line that moved to another file counts as changed.</li>
<li>Reverted means that the commit itself says so.</li>
<li>If a repository is deleted or becomes private, its pull requests go from here as well, because nobody can check them anymore.</li>
<li>Only this account is counted. Other people's installs can't join yet, and there will be no ranking of installs or people.</li>
</ul>
<p>The same numbers as <a href=\"/v1/public/contributions\">data</a>.</p></section>
{}",
        row("helped", "Opened", |counts| counts.opened),
        row("merged", "Merged", |counts| counts.merged),
        row("closed", "Closed without merging", |counts| counts.closed_without_merge),
        row("open", "Still open", |counts| counts.open),
        row("helped", "Repositories with a merged fix", |counts| counts.repositories_helped),
        later_table(view),
        freshness(view),
    );
    let lead = "RepoReaper's public pull requests, counted from GitHub.";
    page(StatusCode::OK, "/statistics", "Statistics", lead, &body)
}

/// Shown only while GitHub says that it was merged.
fn first_merge(view: &View) -> Option<&PullRequest> {
    view.pull_requests
        .iter()
        .map(|shown| &shown.pull)
        .find(|pull| {
            pull.repository.eq_ignore_ascii_case("VIAME/VIAME")
                && pull.number == 264
                && pull.outcome == Outcome::Merged
        })
}

fn first_merge_story(pull: &PullRequest, before: &str) -> String {
    let merged = pull.finished_at.as_deref().map_or(String::new(), day);
    let who = pull
        .merged_by
        .as_deref()
        .map_or("a maintainer".into(), |name| {
            let name = escape(name);
            format!("<a href=\"https://github.com/{name}\">{name}</a>")
        });
    format!(
        "<p class=\"label\">{before}{merged}</p>
<h2>RepoReaper's first merged fix</h2>
<p>A pipeline for finding Arctic seals crashed on a misspelled filter name. RepoReaper corrected the one line, and {who} merged it in <a href=\"{}\">{} #{}</a>.</p>",
        escape(&pull.url),
        escape(&pull.repository),
        pull.number
    )
}

const FIRST_MERGE_AFTERWARDS: &str = "On 1 September the maintainer <a href=\"https://github.com/VIAME/VIAME/commit/17533356184ca04104f1b2f11aa0034e62a0c6b0\">changed the line again</a>, because the filter had been renamed elsewhere in the project. The same commit corrected the original misspelling in a second file, which RepoReaper had missed.";

fn milestones(view: &View) -> Response {
    let body = first_merge(view).map_or(
        "<p class=\"panel\">There is nothing to show yet.</p>".into(),
        |pull| {
            let merged = pull.finished_at.as_deref().map_or(String::new(), day);
            format!(
                "<section class=\"panel first\">{}
<ol class=\"timeline\">
<li><b>21 April 2026</b>Someone reports the crash in an <a href=\"https://github.com/VIAME/VIAME/issues/245\">issue</a>.</li>
<li><b>{}</b>RepoReaper opens its pull request. It had not run the project's tests, and says so.</li>
<li><b>{merged}</b>The fix is merged. The issue is closed as completed one second later.</li>
<li><b>Afterwards</b>{FIRST_MERGE_AFTERWARDS}</li>
</ol></section>",
                first_merge_story(pull, ""),
                day(&pull.opened_at)
            )
        },
    );
    let lead = "Firsts worth remembering. Each one links to its proof.";
    let body = format!("{body}\n{}", freshness(view));
    page(StatusCode::OK, "/milestones", "Milestones", lead, &body)
}

fn freshness(view: &View) -> String {
    let text = match &view.checked_at {
        _ if view.account.is_none() => {
            "This registry isn't set up to read pull requests from GitHub.".into()
        }
        None => "GitHub hasn't been read completely yet, so numbers may be missing.".into(),
        Some(at) => {
            let old = DateTime::parse_from_rfc3339(at)
                .map_or(true, |at| Utc::now() - at.to_utc() > TimeDelta::hours(24));
            let time = moment(at);
            if old {
                format!("<b>These numbers are out of date.</b> GitHub was last read {time}.")
            } else {
                format!("Read from GitHub {time}.")
            }
        }
    };
    format!("<p class=\"note\">{text}</p>")
}

fn day(time: &str) -> String {
    written(time, "%-d %B %Y")
}

fn moment(time: &str) -> String {
    written(time, "%-d %B %Y at %H:%M UTC")
}

fn written(time: &str, form: &str) -> String {
    DateTime::parse_from_rfc3339(time).map_or_else(
        |_| "at an unknown time".into(),
        |at| at.to_utc().format(form).to_string(),
    )
}
