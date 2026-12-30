use super::{Accounts, Refusal, Token};
use reqwest::{
    Response, StatusCode,
    header::{ACCEPT, HeaderValue},
};
use serde_json::Value;

impl Accounts {
    pub async fn offer(&self, body: &Value) -> Result<Value, Refusal> {
        // Wire owns both the offer shape and SDP validation. HTTP success isn't readiness.
        let request = self
            .http
            .post(format!("{}/realtime/sd", self.service))
            .json(body);
        let token = self.token().await?;
        let mut request = request
            .bearer_auth(&token.access)
            .header(ACCEPT, "application/json");
        if let Some(account) = &token.account {
            let mut header = HeaderValue::from_str(account).map_err(|_| Refusal::SignIn)?;
            header.set_sensitive(true);
            request = request.header("chatgpt-account-id", header);
        }
        let response = request.send().await.map_err(|_| Refusal::Offline)?;
        if response
            .headers()
            .get("cf-mitigated")
            .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"challenge"))
        {
            return Err(Refusal::Refused(None));
        }
        match response.status() {
            StatusCode::UNAUTHORIZED => Err(Refusal::Expired),
            StatusCode::TOO_MANY_REQUESTS => Err(Refusal::AllowanceUsedUp),
            status if status.is_success() => response.json().await.map_err(|e| {
                if e.is_timeout() {
                    Refusal::Offline
                } else {
                    Refusal::Refused(None)
                }
            }),
            _ => Err(Refusal::Refused(reason(response, &token).await)),
        }
    }
}

async fn reason(mut response: Response, token: &Token) -> Option<String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 16 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let data: Value = serde_json::from_slice(&bytes).ok()?;
    let raw = [
        "/detail",
        "/detail/message",
        "/error/message",
        "/message",
        "/error",
        "/detail/code",
        "/error/code",
        "/code",
    ]
    .into_iter()
    .find_map(|path| {
        data.pointer(path)?
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })?;
    let sensitive = |s: &str| {
        s.contains(&token.access) || token.account.as_ref().is_some_and(|id| s.contains(id))
    };
    if sensitive(raw) {
        return None;
    }
    let text: String = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    (!text.is_empty() && !sensitive(&text)).then_some(text)
}
