use super::{
    Accounts,
    store::{field, now},
};
use anyhow::{Context, Result, anyhow, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug)]
pub(super) struct KeysUnavailable;
impl std::fmt::Display for KeysUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cannot fetch identity keys")
    }
}

#[derive(Deserialize)]
pub(super) struct Identity {
    pub sub: String,
    iss: String,
    aud: Value,
    azp: Option<String>,
    exp: u64,
    nonce: Option<String>,
    #[serde(rename = "https://api.openai.com/auth")]
    auth: Option<Value>,
}

impl Identity {
    fn intended_for(&self, client: &str) -> bool {
        if self.azp.as_deref().is_some_and(|p| p != client) {
            return false;
        }
        match &self.aud {
            Value::String(aud) => aud == client,
            Value::Array(list) => {
                list.iter().all(Value::is_string)
                    && list.iter().any(|a| a == client)
                    && (list.len() == 1 || self.azp.as_deref() == Some(client))
            }
            _ => false,
        }
    }

    pub fn account_id(&self) -> Option<String> {
        field(self.auth.as_ref()?, "chatgpt_account_id").map(str::to_owned)
    }
}

impl Accounts {
    pub(super) async fn verify(
        &self,
        token: &str,
        client: &str,
        nonce: Option<&str>,
    ) -> Result<Identity> {
        let invalid = || anyhow!("Invalid identity token");
        let (message, signature) = token.rsplit_once('.').ok_or_else(invalid)?;
        let (header, payload) = message.split_once('.').ok_or_else(invalid)?;
        let decode = |s: &str| B64.decode(s).map_err(|_| invalid());
        let header: Value = serde_json::from_slice(&decode(header)?).map_err(|_| invalid())?;
        ensure!(
            header["alg"] == "RS256" && header.get("crit").is_none(),
            "Invalid signing algorithm"
        );
        let kid = field(&header, "kid").ok_or_else(invalid)?;
        let request = self
            .http
            .get(format!("{}/.well-known/jwks.json", self.issuer));
        let keys = super::login::checked(request.send().await)
            .await
            .context(KeysUnavailable)?;
        let keys = keys["keys"]
            .as_array()
            .filter(|keys| keys.iter().any(|k| k["kid"] == kid))
            .context(KeysUnavailable)?;
        let key = keys
            .iter()
            .find(|k| {
                k["kid"] == kid
                    && k["kty"] == "RSA"
                    && k.get("use").is_none_or(|v| v == "sig")
                    && k.get("alg").is_none_or(|v| v == "RS256")
            })
            .ok_or_else(invalid)?;
        let components = RsaPublicKeyComponents {
            n: decode(field(key, "n").ok_or_else(invalid)?)?,
            e: decode(field(key, "e").ok_or_else(invalid)?)?,
        };
        components
            .verify(
                &RSA_PKCS1_2048_8192_SHA256,
                message.as_bytes(),
                &decode(signature)?,
            )
            .map_err(|_| invalid())?;
        let id: Identity = serde_json::from_slice(&decode(payload)?).map_err(|_| invalid())?;
        ensure!(
            id.iss == self.issuer
                && id.intended_for(client)
                && !id.sub.trim().is_empty()
                && id.exp > now()
                && nonce.is_none_or(|n| id.nonce.as_deref() == Some(n)),
            "Identity did not match this sign-in"
        );
        Ok(id)
    }
}
