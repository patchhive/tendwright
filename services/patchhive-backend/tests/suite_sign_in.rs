#![cfg(feature = "suite")]
//! Tendwright's key and its pages' sessions open every product. A product's own key still
//! opens that product and no other (#157).

use axum::{
    body::Body,
    http::{header, HeaderMap, Request},
    Router,
};
use patchhive_product_core::suite_sign_in::{close_session, enable, open_session, SESSION_HEADER};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const HOST: &str = "localhost:8100";

async fn status(router: &Router, headers: &[(&str, &str)]) -> u16 {
    let request = headers
        .iter()
        .fold(Request::get("/history"), |request, (name, value)| {
            request.header(*name, *value)
        })
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
    router
        .clone()
        .oneshot(request)
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn one_sign_in_opens_every_product_and_scoped_keys_stay_scoped() {
    let db = std::env::temp_dir().join(format!("suite-sign-in-{}.db", std::process::id()));
    std::env::set_var("PATCHHIVE_DB_PATH", &db);
    let hash = |key: &str| -> String {
        let digest = Sha256::digest(key.as_bytes());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    };
    std::env::set_var("PATCHHIVE_SUITE_API_KEY_HASH", hash("suite"));
    std::env::set_var("TRUST_API_KEY_HASH", hash("trust-only"));
    std::env::remove_var("MERGE_KEEPER_API_KEY_HASH");

    let (trust, merge) = (trust_gate::router(), merge_keeper::router());
    trust_gate::init_runtime().await.unwrap();
    merge_keeper::init_runtime().await.unwrap();

    // Before Tendwright turns it on, a product knows only its own key.
    assert_eq!(status(&trust, &[("X-API-Key", "suite")]).await, 401);
    assert!(!merge_keeper::auth::auth_enabled());
    assert!(open_session(&HeaderMap::new()).is_none());

    enable("PATCHHIVE_SUITE_API_KEY_HASH");
    assert!(merge_keeper::auth::auth_enabled());
    for product in [&trust, &merge] {
        assert_eq!(status(product, &[("X-API-Key", "suite")]).await, 200);
        assert_eq!(status(product, &[]).await, 401);
    }
    assert_eq!(status(&trust, &[("X-API-Key", "trust-only")]).await, 200);
    assert_eq!(status(&merge, &[("X-API-Key", "trust-only")]).await, 401);

    let mut page = HeaderMap::new();
    page.insert(header::HOST, HOST.parse().unwrap());
    let cookie = open_session(&page).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let session = [("Cookie", cookie), (SESSION_HEADER, "1")];
    for product in [&trust, &merge] {
        assert_eq!(status(product, &session).await, 200);
        // What another site can make a browser send.
        assert_eq!(status(product, &[("Cookie", cookie)]).await, 401);
    }
    let wrong_key = [session[0], session[1], ("X-API-Key", "wrong")];
    assert_eq!(status(&trust, &wrong_key).await, 401);

    page.insert(header::COOKIE, cookie.parse().unwrap());
    page.insert(SESSION_HEADER, "1".parse().unwrap());
    assert!(close_session(&page).contains("Max-Age=0"));
    assert_eq!(status(&trust, &session).await, 401);
    let _ = std::fs::remove_file(db);
}
