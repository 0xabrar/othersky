use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64},
};
use ring::{
    rand::SystemRandom,
    signature::{RSA_PKCS1_SHA256, RsaKeyPair},
};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

pub const CLIENT: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
pub const SCOPE: &str = "openid profile email offline_access";

fn key() -> &'static (RsaKeyPair, String) {
    static KEY: OnceLock<(RsaKeyPair, String)> = OnceLock::new();
    KEY.get_or_init(|| {
        let pem = Command::new("openssl")
            .args(["genrsa", "-traditional", "2048"])
            .output()
            .unwrap();
        assert!(pem.status.success());
        let mut cmd = Command::new("openssl")
            .args(["rsa", "-noout", "-modulus"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        cmd.stdin.take().unwrap().write_all(&pem.stdout).unwrap();
        let output = cmd.wait_with_output().unwrap();
        assert!(output.status.success());
        let text = std::str::from_utf8(&output.stdout)
            .unwrap()
            .trim()
            .strip_prefix("Modulus=")
            .unwrap();
        let modulus = (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect::<Vec<_>>();
        let encoded = std::str::from_utf8(&pem.stdout)
            .unwrap()
            .lines()
            .filter(|s| !s.starts_with('-'))
            .collect::<String>();
        let pair = RsaKeyPair::from_der(&STANDARD.decode(encoded).unwrap()).unwrap();
        (pair, B64.encode(modulus))
    })
}

pub fn jwks() -> Value {
    json!({"keys":[{"kid":"local","alg":"RS256","kty":"RSA","use":"sig","n":key().1,"e":"AQAB"}]})
}

pub fn claims(issuer: &str, client: &str, nonce: &str) -> Value {
    let exp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600;
    json!({"iss":issuer,"aud":client,"exp":exp,"nonce":nonce,"sub":"pretend-user",
        "https://api.openai.com/auth":{"chatgpt_account_id":"fixture-id"}})
}

pub fn signed(claims: &Value) -> String {
    let header = B64.encode(br#"{"alg":"RS256","kid":"local"}"#);
    let body = B64.encode(claims.to_string());
    let message = format!("{header}.{body}");
    let pair = &key().0;
    let mut sig = vec![0; pair.public().modulus_len()];
    pair.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        message.as_bytes(),
        &mut sig,
    )
    .unwrap();
    format!("{message}.{}", B64.encode(sig))
}
