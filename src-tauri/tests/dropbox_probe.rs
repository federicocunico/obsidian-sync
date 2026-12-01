//! Network probe of the real Dropbox app registration (no account needed). Skipped unless
//! `OM_DROPBOX_PROBE_KEY` is set: `OM_DROPBOX_PROBE_KEY=<app key> cargo test --test dropbox_probe`.
//! It checks with the app's own code that Dropbox knows the key, accepts the loopback redirect
//! URI and treats the app as a public PKCE client (token requests without a secret).

use om_lib::accounts::pkce::{self, Provider};

fn key() -> Option<String> {
    std::env::var("OM_DROPBOX_PROBE_KEY")
        .ok()
        .filter(|k| !k.is_empty())
}

#[tokio::test]
async fn dropbox_registration_accepts_our_pkce_requests() {
    let Some(key) = key() else {
        eprintln!("OM_DROPBOX_PROBE_KEY not set: skipped");
        return;
    };
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let (verifier, challenge) = pkce::pkce_pair();

    // Consent page: a registered key and redirect URI give the authorization page itself, an
    // unknown key or a wrong redirect URI a redirect to /oauth2/authorize_error.
    let url = pkce::authorize_url(Provider::Dropbox, &key, &challenge, "probe");
    let r = client.get(&url).send().await.unwrap();
    let location = r
        .headers()
        .get("location")
        .map(|v| v.to_str().unwrap_or("").to_string());
    assert_eq!(r.status(), 200, "authorize redirected to {location:?}");
    let page = r.text().await.unwrap();
    assert!(
        page.contains("API Request Authorization"),
        "unexpected page"
    );

    let bad = pkce::authorize_url(Provider::Dropbox, "zzzzzzzzzzzzzzz", &challenge, "probe");
    let r = client.get(&bad).send().await.unwrap();
    assert!(r.status().is_redirection());

    // Code exchange without a secret: a bad code is the only error (not the client).
    let e = pkce::exchange_code(Provider::Dropbox, &key, "FAKECODE", &verifier)
        .await
        .unwrap_err();
    assert!(e.contains("code doesn't exist or has expired"), "{e}");
    let e = pkce::exchange_code(Provider::Dropbox, "zzzzzzzzzzzzzzz", "FAKECODE", &verifier)
        .await
        .unwrap_err();
    assert!(e.contains("invalid_client"), "{e}");

    // Refresh without a secret: again only the (fake) token is refused.
    let fake = r#"{"access_token":"x","refresh_token":"FAKE","expiry":"2000-01-01T00:00:00Z"}"#;
    let e = pkce::refresh(Provider::Dropbox, &key, fake)
        .await
        .unwrap_err();
    assert!(e.contains("refresh token is invalid or revoked"), "{e}");
}
