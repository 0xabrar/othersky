use super::{store::Login, *};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap, fs, io::Write, os::unix::fs::PermissionsExt, process::Command,
    sync::Mutex,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::mpsc,
};
use tokio_util::sync::CancellationToken;

struct Fake {
    accounts: Accounts,
    requests: mpsc::UnboundedReceiver<String>,
    auth: Arc<Mutex<HashMap<String, String>>>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.accounts.dir).unwrap();
    }
}

async fn fake(replies: Vec<(&'static str, Value)>) -> Fake {
    let temp = Command::new("mktemp")
        .args(["-d", "/tmp/task.XXXXXXXX"])
        .output()
        .unwrap();
    assert!(temp.status.success());
    let dir = PathBuf::from(String::from_utf8(temp.stdout).unwrap().trim());
    let mut accounts = Accounts::open(&dir).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    accounts.service = format!("http://{}", listener.local_addr().unwrap());
    accounts.issuer = accounts.service.clone();
    assert_eq!(accounts.callback_ports, [1455, 1457]);
    accounts.callback_ports = [0; 2];

    accounts.http = client(false, Duration::from_secs(3)).unwrap();
    accounts.launch = Arc::new(|_| false);
    let (tx, requests) = mpsc::unbounded_channel();
    let auth = Arc::new(Mutex::new(HashMap::<String, String>::new()));
    let seen = auth.clone();
    let issuer = accounts.issuer.clone();
    tokio::spawn(async move {
        for (status, mut body) in replies {
            let (stream, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                if reader.read_line(&mut headers).await.unwrap() == 0 {
                    return;
                }
            }
            let size = headers
                .to_lowercase()
                .lines()
                .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok())
                .unwrap_or(0);
            let mut bytes = vec![0; size];
            reader.read_exact(&mut bytes).await.unwrap();
            tx.send(headers + &String::from_utf8(bytes).unwrap())
                .unwrap();
            if status == "slow" {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            if status == "truncated" {
                reader
                    .get_mut()
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{")
                    .await
                    .unwrap();
                continue;
            }
            if body["id_token"] == "sign" {
                let mut claims =
                    issuer::claims(&issuer, issuer::CLIENT, &seen.lock().unwrap()["nonce"]);
                if let Some(overrides) = body["claims"].as_object() {
                    for (k, v) in overrides {
                        claims[k] = v.clone();
                    }
                }
                let mut jwt = issuer::signed(&claims);
                if body["tamper"] == true {
                    jwt.push('a');
                }
                body["id_token"] = jwt.into();
            }
            let response = format!(
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.to_string().len()
            );
            let _ = reader.get_mut().write_all(response.as_bytes()).await;
        }
    });
    Fake {
        accounts,
        requests,
        auth,
    }
}

fn fixture() -> Login {
    Login {
        subject: "pretend-user".into(),
        access_token: "fixture-token".into(),
        account_id: Some("fixture-id".into()),
        refresh_token: None,
        expires_at: store::now() + 3600,
    }
}

fn signed_in(a: &Accounts) {
    a.save(Some(&fixture())).unwrap();
}

fn grant() -> Value {
    json!({"access_token":"fixture-token","refresh_token":"rotate","id_token":"sign","expires_in":3600})
}

fn params(url: &Url) -> HashMap<String, String> {
    url.query_pairs().into_owned().collect()
}

fn browser(f: &mut Fake, extra: &'static str) {
    let seen = f.auth.clone();
    f.accounts.launch = Arc::new(move |url| {
        let url = Url::parse(&url).unwrap();
        let p = params(&url);
        assert_eq!(url.path(), "/oauth/authorize");
        assert_eq!(p["code_challenge_method"], "S256");
        assert!(p["redirect_uri"].starts_with("http://localhost:"));
        assert_eq!(p["client_id"], issuer::CLIENT);
        assert_eq!(p["originator"], "othersky");
        assert_eq!(p["codex_cli_simplified_flow"], "true");
        assert_eq!(p["id_token_add_organizations"], "true");
        for key in ["resource", "ext_agent_host_id", "agent_name_hint"] {
            assert!(!p.contains_key(key));
        }
        assert_eq!(p["scope"], issuer::SCOPE);
        assert_ne!(p["nonce"], p["state"]);
        *seen.lock().unwrap() = p.clone();
        let port = Url::parse(&p["redirect_uri"]).unwrap().port().unwrap();
        let state = &p["state"];
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET /auth/callback?state={state}&code=fake-code{extra} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        true
    });
}

#[tokio::test]
async fn sign_in_selects_the_signing_key_when_an_encryption_key_shares_its_id() {
    let mut keys = issuer::jwks();
    keys["keys"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({"kid":"local","kty":"RSA","use":"enc"}));
    let mut f = fake(vec![("200 OK", grant()), ("200 OK", keys)]).await;
    browser(&mut f, "");
    f.accounts
        .sign_in(CancellationToken::new(), |_| {})
        .await
        .unwrap();
}

#[tokio::test]
async fn browser_pkce_and_offer() {
    let answer = json!({"transport":{"sdp":"fake-answer"}});
    let mut f = fake(vec![
        ("200 OK", grant()),
        ("200 OK", issuer::jwks()),
        ("200 OK", answer.clone()),
    ])
    .await;
    browser(&mut f, "");
    let a = &f.accounts;
    a.sign_in(CancellationToken::new(), |_| {}).await.unwrap();
    let request = f.requests.recv().await.unwrap();
    assert!(request.starts_with("POST /oauth/token "));
    let form = params(
        &Url::parse(&format!(
            "http://localhost/?{}",
            request.split_once("\r\n\r\n").unwrap().1
        ))
        .unwrap(),
    );
    assert_eq!(form["code"], "fake-code");
    assert_eq!(form["client_id"], issuer::CLIENT);
    assert_eq!(form["redirect_uri"], f.auth.lock().unwrap()["redirect_uri"]);
    assert!(!form.contains_key("resource"));
    assert!(
        f.requests
            .recv()
            .await
            .unwrap()
            .starts_with("GET /.well-known/jwks.json ")
    );
    assert_eq!(
        URL_SAFE_NO_PAD.encode(Sha256::digest(form["code_verifier"].as_bytes())),
        f.auth.lock().unwrap()["code_challenge"]
    );
    let mode = fs::metadata(a.dir.join("auth.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let body = json!({"session":{"type":"skydive"},"transport":{"type":"webrtc","dcid":0,"sdp":"fake-offer"}});
    assert_eq!(a.offer(&body).await.unwrap(), answer);
    let request = f.requests.recv().await.unwrap();
    let (headers, data) = request.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with("POST /realtime/sd "));
    for header in [
        "authorization: Bearer fixture-token",
        "chatgpt-account-id: fixture-id",
        "accept: application/json",
        concat!(
            "user-agent: Othersky/",
            env!("CARGO_PKG_VERSION"),
            " (linux) SkydiveEvents/1"
        ),
    ] {
        assert!(headers.lines().any(|line| line == header));
    }
    assert!(!headers.contains("oai-client-version"));
    assert_eq!(serde_json::from_str::<Value>(data).unwrap(), body);
}

#[tokio::test]
async fn stale_tabs_do_not_interrupt_a_new_sign_in() {
    let mut f = fake(vec![("200 OK", grant()), ("200 OK", issuer::jwks())]).await;
    browser(&mut f, "");
    let launch = f.accounts.launch.clone();
    f.accounts.launch = Arc::new(move |url| {
        use std::io::Read;
        let params = params(&Url::parse(&url).unwrap());
        let port = Url::parse(&params["redirect_uri"]).unwrap().port().unwrap();
        for query in [
            "code=bad",
            "state=old&code=bad",
            "state=old&state=other&code=bad",
        ] {
            let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(stream, "GET /auth/callback?{query} HTTP/1.1\r\n\r\n").unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert!(response.starts_with("HTTP/1.1 400"));
        }
        launch(url)
    });
    tokio::time::timeout(
        Duration::from_secs(4),
        f.accounts.sign_in(CancellationToken::new(), |_| {}),
    )
    .await
    .unwrap()
    .unwrap();
    let request = f.requests.recv().await.unwrap();
    assert!(request.contains("code=fake-code"));
}

#[tokio::test]
async fn busy_first_port_uses_the_second_redirect_for_authorization_and_exchange() {
    let mut f = fake(vec![("200 OK", grant()), ("200 OK", issuer::jwks())]).await;
    let busy = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let first = busy.local_addr().unwrap().port();
    f.accounts.callback_ports = [first, 0];
    browser(&mut f, "");
    f.accounts
        .sign_in(CancellationToken::new(), |_| {})
        .await
        .unwrap();
    let request = f.requests.recv().await.unwrap();
    let form = params(
        &Url::parse(&format!(
            "http://localhost/?{}",
            request.split_once("\r\n\r\n").unwrap().1
        ))
        .unwrap(),
    );
    let redirect = &form["redirect_uri"];
    assert_eq!(redirect, &f.auth.lock().unwrap()["redirect_uri"]);
    let selected = Url::parse(redirect).unwrap().port().unwrap();
    assert_ne!(selected, first);
    assert_ne!(selected, 0);
}

#[tokio::test]
async fn a_replacement_sign_in_reuses_the_cancelled_listener_port() {
    let mut f = fake(vec![("200 OK", grant()), ("200 OK", issuer::jwks())]).await;
    let mut first = f.accounts.clone();
    let (launched, mut listener) = mpsc::unbounded_channel();
    first.launch = Arc::new(move |url| {
        let redirect = &params(&Url::parse(&url).unwrap())["redirect_uri"];
        launched
            .send(Url::parse(redirect).unwrap().port().unwrap())
            .is_ok()
    });
    let stop = CancellationToken::new();
    let pending = first.sign_in(stop.clone(), |_| {});
    tokio::pin!(pending);
    let port = tokio::select! {
        port = listener.recv() => port.unwrap(),
        result = &mut pending => panic!("unexpected first sign-in result: {result:?}"),
    };
    f.accounts.callback_ports = [port; 2];
    browser(&mut f, "");
    stop.cancel();
    let (replacement, cancelled) = tokio::join!(biased;
        f.accounts.sign_in(CancellationToken::new(), |_| {}),
        pending,
    );
    assert!(cancelled.is_err());
    replacement.unwrap();
}

#[tokio::test]
async fn both_ports_busy_and_cancellation_leave_us_signed_out() {
    let mut f = fake(vec![]).await;
    let busy = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let other = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    f.accounts.callback_ports = [
        busy.local_addr().unwrap().port(),
        other.local_addr().unwrap().port(),
    ];
    let a = &f.accounts;
    let err = a
        .sign_in(CancellationToken::new(), |_| {})
        .await
        .unwrap_err();
    assert_eq!(
        err.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::AddrInUse
    );
    let stop = CancellationToken::new();
    stop.cancel();
    assert!(a.sign_in(stop, |_| panic!()).await.is_err());
    assert_eq!(a.status().await, Account::SignedOut);
}

#[tokio::test]
async fn rejected_callbacks_never_exchange_codes() {
    for extra in [
        "&code=duplicate",
        "&client_id=unexpected",
        "&client_id=x&error=access_denied",
        "&client_id=x&client_id=y",
    ] {
        let mut f = fake(vec![]).await;
        browser(&mut f, extra);
        assert!(
            f.accounts
                .sign_in(CancellationToken::new(), |_| {})
                .await
                .is_err()
        );
        assert!(f.requests.try_recv().is_err());
        assert_eq!(f.accounts.status().await, Account::SignedOut);
    }
}

#[tokio::test]
async fn untrusted_or_expired_grants_never_replace_the_active_login() {
    for invalid in [
        json!({"claims":{"iss":"other"}}),
        json!({"claims":{"nonce":"wrong"}}),
        json!({"claims":{"aud":"other"}}),
        json!({"claims":{"aud":[issuer::CLIENT,"second"]}}),
        json!({"claims":{"aud":[issuer::CLIENT],"azp":"second"}}),
        json!({"claims":{"exp":1}}),
        json!({"claims":{"sub":""}}),
        json!({"tamper":true}),
        json!({"expires_in":0}),
    ] {
        let mut data = grant();
        data.as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        data["access_token"] = "invalid".into();
        let mut f = fake(vec![("200 OK", data), ("200 OK", issuer::jwks())]).await;
        browser(&mut f, "");
        signed_in(&f.accounts);
        assert!(
            f.accounts
                .sign_in(CancellationToken::new(), |_| {})
                .await
                .is_err()
        );
        assert_eq!(
            f.accounts.token().await.unwrap().access_token(),
            "fixture-token"
        );
    }
}

#[tokio::test]
async fn sign_out_revokes_and_next_sign_in_uses_fresh_proof() {
    let mut f = fake(vec![
        ("200 OK", grant()),
        ("200 OK", issuer::jwks()),
        ("200 OK", Value::Null),
        ("200 OK", grant()),
        ("200 OK", issuer::jwks()),
    ])
    .await;
    browser(&mut f, "");
    f.accounts
        .sign_in(CancellationToken::new(), |_| {})
        .await
        .unwrap();
    let initial = f.auth.lock().unwrap().clone();
    assert!(!f.accounts.dir.join("registration.json").exists());
    assert!(f.accounts.sign_out().await.unwrap());
    assert_eq!(fs::read(f.accounts.dir.join("auth.json")).unwrap(), b"null");
    assert_eq!(f.accounts.status().await, Account::SignedOut);
    f.requests.recv().await.unwrap();
    f.requests.recv().await.unwrap();
    let revoke = f.requests.recv().await.unwrap();
    assert!(revoke.starts_with("POST /oauth/revoke "));
    assert!(
        revoke.contains("token=rotate")
            && revoke.contains(&format!("client_id={}", issuer::CLIENT))
    );
    browser(&mut f, "&client_id=another");
    assert!(
        f.accounts
            .sign_in(CancellationToken::new(), |_| {})
            .await
            .is_err()
    );
    browser(&mut f, "");
    f.accounts
        .sign_in(CancellationToken::new(), |_| {})
        .await
        .unwrap();
    let next = f.auth.lock().unwrap().clone();
    assert_eq!(next["client_id"], issuer::CLIENT);
    assert!(!next.contains_key("agent_name_hint"));
    for key in ["nonce", "state", "code_challenge"] {
        assert_ne!(next[key], initial[key]);
    }
}

#[tokio::test]
async fn no_browser_never_uses_codex_and_legacy_tokens_are_ignored() {
    let mut f = fake(vec![]).await;
    let a = &f.accounts;
    fs::write(
        a.dir.join("auth.json"),
        br#"{"access_token":"old","refresh_token":"old"}"#,
    )
    .unwrap();
    assert_eq!(a.token().await.unwrap_err(), Refusal::SignIn);
    assert!(a.sign_in(CancellationToken::new(), |_| {}).await.is_err());
    assert!(f.requests.try_recv().is_err());
}

#[tokio::test]
async fn independent_clients_share_one_refresh() {
    let mut f = fake(vec![(
        "200 OK",
        json!({"access_token":"rotated","expires_in":60}),
    )])
    .await;
    let a = &f.accounts;

    a.save(Some(&Login {
        expires_at: 1,
        refresh_token: Some("rotation".into()),
        ..fixture()
    }))
    .unwrap();
    let mut b = Accounts::open(&a.dir).unwrap();
    b.issuer = a.issuer.clone();
    b.http = a.http.clone();
    let (left, right) = tokio::join!(a.token(), b.token());
    for token in [left.unwrap(), right.unwrap()] {
        assert_eq!(token.access_token(), "rotated");
        assert_eq!(token.account_id(), Some("fixture-id"));
        assert_eq!(format!("{token:?}"), "Token([redacted])");
    }
    let request = f.requests.recv().await.unwrap();
    assert!(request.starts_with("POST /oauth/token "));
    let body: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(
        body,
        json!({"grant_type":"refresh_token","client_id":issuer::CLIENT,"refresh_token":"rotation"})
    );
    assert!(f.requests.try_recv().is_err());
    assert_eq!(
        a.login().unwrap().refresh_token.as_deref(),
        Some("rotation")
    );
}

#[tokio::test]
async fn expired_login_without_a_refresh_token_needs_sign_in() {
    let f = fake(vec![]).await;
    let a = &f.accounts;
    let login = Login {
        expires_at: 1,
        ..fixture()
    };
    a.save(Some(&login)).unwrap();
    assert_eq!(a.status().await, Account::Expired);
    assert_eq!(a.token().await.unwrap_err(), Refusal::Expired);
}

#[tokio::test]
async fn only_otherskys_own_sign_in_survives_reopening() {
    let f = fake(vec![]).await;
    let a = &f.accounts;
    let path = a.dir.join("auth.json");
    assert_eq!(fs::read(&path).unwrap(), b"null");
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(a.status().await, Account::SignedOut);
    assert_eq!(a.token().await.unwrap_err(), Refusal::SignIn);

    signed_in(a);
    let reopened = Accounts::open(&a.dir).unwrap();
    assert_eq!(
        reopened.status().await,
        Account::SignedIn("Signed in".into())
    );
    assert_eq!(
        reopened.token().await.unwrap().access_token(),
        "fixture-token"
    );
    reopened.sign_out().await.unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"null");
    assert_eq!(
        Accounts::open(&a.dir).unwrap().status().await,
        Account::SignedOut
    );
}

#[tokio::test]
async fn missing_or_invalid_sign_in_stays_signed_out() {
    let f = fake(vec![]).await;
    let a = &f.accounts;
    let path = a.dir.join("auth.json");
    fs::remove_file(&path).unwrap();
    assert_eq!(a.status().await, Account::SignedOut);
    assert_eq!(a.token().await.unwrap_err(), Refusal::SignIn);
    Accounts::open(&a.dir).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"null");

    for invalid in ["", "{", r#"{"tokens":{"access_token":"other"}}"#] {
        fs::write(&path, invalid).unwrap();
        assert_eq!(a.status().await, Account::SignedOut);
        assert_eq!(a.token().await.unwrap_err(), Refusal::SignIn);
    }
}

#[tokio::test]
async fn skydive_reports_a_limit_directly() {
    let f = fake(vec![("429 Limited", json!({}))]).await;
    let a = &f.accounts;
    signed_in(a);
    assert_eq!(a.offer(&Value::Null).await, Err(Refusal::AllowanceUsedUp));
}

#[tokio::test]
async fn refusals_never_echo_credentials_or_follow_redirects() {
    let f = fake(vec![
        (
            "403 Denied",
            json!({"detail":{"message":"fixture-token fixture-id"}}),
        ),
        ("400 Bad", json!({"error":{"message":" Not\n available "}})),
        (
            "429 Challenge\r\ncf-mitigated: challenge",
            json!({"message":"challenge"}),
        ),
        ("302 Found\r\nLocation: /other", json!({})),
        ("401 Unauthorized", json!({})),
        ("403 Denied", json!({"message":"x".repeat(17000)})),
    ])
    .await;
    let a = &f.accounts;
    signed_in(a);
    for expected in [
        Refusal::Refused(None),
        Refusal::Refused(Some("Not available".into())),
        Refusal::Refused(None),
        Refusal::Refused(None),
        Refusal::Expired,
        Refusal::Refused(None),
    ] {
        let err = a.offer(&Value::Null).await.unwrap_err();
        assert!(!format!("{err:?}").contains("fixture"));
        assert_eq!(err, expected);
    }
}

#[tokio::test]
async fn slow_offer_times_out() {
    let mut f = fake(vec![("slow", Value::Null)]).await;
    let a = &mut f.accounts;
    a.http = client(false, Duration::from_millis(100)).unwrap();
    signed_in(a);
    assert_eq!(a.offer(&Value::Null).await, Err(Refusal::Offline));
}

#[tokio::test]
async fn failed_refresh_reports_expiry_without_private_details() {
    let f = fake(vec![(
        "400 Bad Request",
        json!({"error":"private-rotation"}),
    )])
    .await;
    let a = &f.accounts;
    let login = Login {
        expires_at: 1,
        refresh_token: Some("private-rotation".into()),
        ..fixture()
    };
    a.save(Some(&login)).unwrap();
    assert_eq!(a.status().await, Account::Expired);
}

#[tokio::test]
async fn an_interrupted_refresh_can_be_retried_without_signing_in() {
    let f = fake(vec![
        ("truncated", Value::Null),
        (
            "200 OK",
            json!({"access_token":"recovered","expires_in":3600}),
        ),
    ])
    .await;
    let a = &f.accounts;
    a.save(Some(&Login {
        expires_at: 1,
        refresh_token: Some("first".into()),
        ..fixture()
    }))
    .unwrap();
    assert_eq!(a.status().await, Account::Unavailable);
    assert!(matches!(a.status().await, Account::SignedIn(_)));
}

#[tokio::test]
async fn refresh_rejects_a_changed_subject() {
    let mut changed = grant();
    changed["claims"] = json!({"sub":"other"});
    let f = fake(vec![("200 OK", changed), ("200 OK", issuer::jwks())]).await;
    f.auth
        .lock()
        .unwrap()
        .insert("nonce".into(), "fixture".into());
    let a = &f.accounts;
    a.save(Some(&Login {
        refresh_token: Some("first".into()),
        expires_at: 1,
        ..fixture()
    }))
    .unwrap();
    assert_eq!(a.token().await.unwrap_err(), Refusal::Expired);
    assert_eq!(a.login().unwrap().refresh_token.as_deref(), Some("first"));
}

#[tokio::test]
async fn sign_out_clears_local_credentials_when_revocation_cannot_be_confirmed() {
    let f = fake(vec![
        ("503 Unavailable", Value::Null),
        ("503 Unavailable", Value::Null),
    ])
    .await;
    let a = &f.accounts;
    a.save(Some(&Login {
        refresh_token: Some("refresh".into()),
        ..fixture()
    }))
    .unwrap();
    assert!(!a.sign_out().await.unwrap());
    assert_eq!(a.status().await, Account::SignedOut);
}

#[tokio::test]
async fn an_invalid_grant_restarts_with_the_same_client_and_an_array_audience() {
    let mut reply = grant();
    reply["claims"] = json!({"aud":[issuer::CLIENT]});
    let mut f = fake(vec![
        ("400 Bad Request", json!({"error":"invalid_grant"})),
        ("200 OK", reply),
        ("200 OK", issuer::jwks()),
    ])
    .await;
    browser(&mut f, "");
    f.accounts
        .sign_in(CancellationToken::new(), |_| {})
        .await
        .unwrap();
    assert_eq!(f.auth.lock().unwrap()["client_id"], issuer::CLIENT);
    assert_eq!(
        f.accounts.token().await.unwrap().access_token(),
        "fixture-token"
    );
}

#[tokio::test]
async fn key_outage_during_refresh_keeps_rotation_without_accepting_unverified_access() {
    for keys in [
        ("503 Down", Value::Null),
        ("200 OK", json!({"keys":[]})),
        ("200 OK", json!({"keys":[{"kid":"previous"}]})),
    ] {
        let mut f = fake(vec![
            ("200 OK", grant()),
            keys,
            (
                "200 OK",
                json!({"access_token":"verified","expires_in":3600}),
            ),
        ])
        .await;
        f.auth
            .lock()
            .unwrap()
            .insert("nonce".into(), "fixture".into());
        let a = &f.accounts;
        a.save(Some(&Login {
            expires_at: 1,
            refresh_token: Some("initial".into()),
            ..fixture()
        }))
        .unwrap();
        let (first, waiting) = tokio::join!(biased; a.token(), a.token());
        assert_eq!(first.unwrap_err(), Refusal::Offline);
        assert_eq!(waiting.unwrap().access_token(), "verified");
        assert_eq!(a.login().unwrap().refresh_token.as_deref(), Some("rotate"));
        f.requests.recv().await.unwrap();
        f.requests.recv().await.unwrap();
        let request = f.requests.recv().await.unwrap();
        let body: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["refresh_token"], "rotate");
    }
}

#[tokio::test]
async fn dynamic_registration_cannot_authorize_or_refresh_a_skydive_session() {
    let mut f = fake(vec![("200 OK", grant()), ("200 OK", issuer::jwks())]).await;
    let path = f.accounts.dir.join("auth.json");
    for expires_at in [1, store::now() + 3600] {
        let old = json!({"registration":{"client_id":"oaiapp_test","subject":"user"},
            "access_token":"old","refresh_token":"old","id_token":"old",
            "scope":"resource.invoke chatgpt.tokens.use.direct","expires_at":expires_at});
        fs::write(&path, old.to_string()).unwrap();
        assert_eq!(f.accounts.status().await, Account::SignedOut);
        assert_eq!(f.accounts.token().await.unwrap_err(), Refusal::SignIn);
        assert!(f.requests.try_recv().is_err());
    }
    browser(&mut f, "");
    f.accounts
        .sign_in(CancellationToken::new(), |_| {})
        .await
        .unwrap();
    assert_eq!(
        f.accounts.token().await.unwrap().access_token(),
        "fixture-token"
    );
}

#[tokio::test]
async fn access_token_expiry_can_schedule_refresh_without_expires_in() {
    let expires_at = store::now() + 600;
    let payload = URL_SAFE_NO_PAD.encode(json!({"exp":expires_at}).to_string());
    let body = json!({"access_token":format!("local.{payload}.local"),"id_token":"sign"});
    let mut f = fake(vec![("200 OK", body), ("200 OK", issuer::jwks())]).await;
    browser(&mut f, "");
    f.accounts
        .sign_in(CancellationToken::new(), |_| {})
        .await
        .unwrap();
    assert_eq!(f.accounts.login().unwrap().expires_at, expires_at);
}
