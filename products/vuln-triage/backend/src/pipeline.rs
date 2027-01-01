// pipeline.rs - Module hub for VulnTriage

use axum::{http::StatusCode, Json};

pub type ApiError = (StatusCode, Json<serde_json::Value>);
pub type JsonResult<T> = Result<Json<T>, ApiError>;

mod analysis;
mod routes;
mod scoring;
mod utils;

pub use routes::{
    auth_status, capabilities, gen_key, gen_service_token, health, history, history_detail, login,
    overview, rotate_service_token, runs, scan_github_findings, startup_checks_route,
};

#[cfg(test)]
mod tests {
    use super::scoring::{
        code_scanning_reachability, code_scanning_score, dependency_alert_score,
        owner_hint_for_path, recommend, total,
    };

    #[test]
    fn prefers_public_surface_code_paths() {
        assert_eq!(
            code_scanning_reachability("backend/src/api/auth/routes.rs", &[]),
            "public surface"
        );
        assert_eq!(
            code_scanning_reachability("backend/tests/auth_spec.rs", &["test".into()]),
            "test-only"
        );
    }

    #[test]
    fn owner_hints_follow_paths() {
        assert_eq!(
            owner_hint_for_path("frontend/src/app.jsx"),
            "frontend owners"
        );
        assert_eq!(
            owner_hint_for_path(".github/workflows/ci.yml"),
            "platform / CI owners"
        );
    }

    #[test]
    fn high_scoring_findings_get_fix_now() {
        let score = total(&code_scanning_score("high", "public surface", &[]));
        assert_eq!(recommend(score, "high"), "fix_now");
        assert_eq!(recommend(30, "low"), "watch");
    }

    #[test]
    fn a_score_is_the_sum_of_its_parts_and_stops_at_100() {
        let alert = serde_json::from_value(serde_json::json!({
            "security_advisory": { "epss": { "percentage": 0.6 } },
            "security_vulnerability": { "first_patched_version": { "identifier": "2.0.0" } }
        }))
        .expect("alert");
        let points = |severity, reach| -> Vec<i32> {
            dependency_alert_score(&alert, severity, reach)
                .iter()
                .map(|part| part.points)
                .collect()
        };
        assert_eq!(points("medium", "tooling"), [38, 4, 18, 4]);
        assert_eq!(
            total(&dependency_alert_score(
                &alert,
                "critical",
                "runtime dependency"
            )),
            100
        );
        let test_code = code_scanning_score("low", "test-only", &["test".into()]);
        assert_eq!(total(&test_code), 3);
    }
}
