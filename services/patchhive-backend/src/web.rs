//! Built web pages, served beside the API so one image needs one port and no web server.

use std::path::Path;

use axum::{
    extract::Request,
    http::{header, HeaderName, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Router,
};
use tower_http::services::{ServeDir, ServeFile};

/// The page at `/` belongs to the image's main product. In the suite, every other
/// product's page is under `/apps/<slug>/`.
pub fn pages(dir: &Path) -> Router {
    // A product page may use its own paths, such as TrustGate's /history/<id>.
    let page = ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html")));
    Router::new()
        .fallback_service(page)
        .layer(middleware::from_fn(guard))
}

async fn guard(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    // An unknown API path or a missing asset must fail, not return a web page.
    let page_path = !path.starts_with("/api/") && !path.contains("/assets/");
    let mut response = next.run(request).await;
    let is_html = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().starts_with(b"text/html"));
    if is_html && !page_path {
        return StatusCode::NOT_FOUND.into_response();
    }
    // The same policy the product nginx images send, limited to this origin.
    for (name, value) in [
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "same-origin"),
        // A page kept from before an update would ask for scripts that are gone.
        (header::CACHE_CONTROL, "no-cache"),
        (
            HeaderName::from_static("content-security-policy"),
            "default-src 'self'; connect-src 'self'; img-src 'self' data:; \
             style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; \
             script-src 'self' 'unsafe-inline'; \
             font-src 'self' data: https://fonts.gstatic.com; frame-ancestors 'none'",
        ),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::pages;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    #[tokio::test]
    async fn pages_fall_back_to_the_front_page_but_api_paths_do_not() {
        let dir = std::env::temp_dir().join(format!("patchhive-web-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("apps/merge-keeper")).unwrap();
        std::fs::write(dir.join("index.html"), "home").unwrap();
        std::fs::write(dir.join("apps/merge-keeper/index.html"), "merge").unwrap();
        for (path, status, body) in [
            ("/", 200, "home"),
            ("/history/7", 200, "home"),
            ("/apps/merge-keeper/", 200, "merge"),
            ("/api/nope", 404, ""),
            ("/assets/gone.js", 404, ""),
        ] {
            let request = Request::builder().uri(path).body(Body::empty()).unwrap();
            let response = pages(&dir).oneshot(request).await.unwrap();
            assert_eq!(response.status(), status, "{path}");
            if status == 200 {
                assert_eq!(response.headers()["x-frame-options"], "DENY");
            }
            let bytes = axum::body::to_bytes(response.into_body(), 1024)
                .await
                .unwrap();
            assert_eq!(bytes, body.as_bytes(), "{path}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
