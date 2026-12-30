use crate::{Report, Step, peer::Peer, session};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::Request,
    http::{Method, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle, time::sleep};
use url::Url;

#[derive(Clone, Copy)]
pub enum Fault {
    Refuse,
    Expired,
    Used,
    Slow(Duration),
    Gone,
}
#[derive(Clone, Default)]
pub struct Settings {
    pub faults: HashMap<String, Fault>,
    pub short_login: bool,
}
pub struct Server {
    pub base: String,
    pub reports: mpsc::UnboundedReceiver<Report>,
    task: JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
struct Service {
    settings: Settings,
    sessions: Mutex<VecDeque<(Vec<Step>, Duration)>>,
    reports: mpsc::UnboundedSender<Report>,
    live: Option<tokio::sync::broadcast::Sender<String>>,
    issuer: String,
    nonce: Mutex<Option<String>>,
    reviews: AtomicUsize,
}
impl Server {
    pub async fn start(
        settings: Settings,
        sessions: Vec<(Vec<Step>, Duration)>,
    ) -> std::io::Result<Self> {
        Self::serve(settings, sessions, None).await
    }
    pub(crate) async fn serve(
        settings: Settings,
        sessions: Vec<(Vec<Step>, Duration)>,
        live: Option<tokio::sync::broadcast::Sender<String>>,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base = format!("http://{}", listener.local_addr()?);
        let (tx, reports) = mpsc::unbounded_channel();
        let state = Arc::new(Service {
            settings,
            live,
            sessions: Mutex::new(sessions.into()),
            reports: tx,
            issuer: base.clone(),
            nonce: Mutex::new(None),
            reviews: AtomicUsize::new(0),
        });
        let task = tokio::spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                while connections.try_join_next().is_some() {}
                let state = state.clone();
                connections.spawn(async move {
                    let service = service_fn(move |req| {
                        let state = state.clone();
                        async move {
                            match handle(state, req.map(Body::new)).await {
                                // Fail the HTTP service before writing headers to simulate a vanished host.
                                Err(StatusCode::GONE) => {
                                    Err(std::io::Error::from(std::io::ErrorKind::ConnectionAborted))
                                }
                                other => Ok(other.into_response()),
                            }
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Ok(Self {
            base,
            reports,
            task,
        })
    }
}
fn params(bytes: &[u8]) -> HashMap<String, String> {
    url::form_urlencoded::parse(bytes).into_owned().collect()
}
async fn handle(service: Arc<Service>, req: Request) -> Result<Response, StatusCode> {
    use StatusCode as S;
    let (parts, body) = req.into_parts();
    let bytes = to_bytes(body, 8 * 1024 * 1024)
        .await
        .map_err(|_| S::PAYLOAD_TOO_LARGE)?;
    let data: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let path = parts.uri.path();
    let endpoint = match (parts.method, path) {
        (Method::GET, "/oauth/authorize") => "browser",
        (Method::GET, "/.well-known/jwks.json") => "keys",
        (Method::POST, "/oauth/revoke") => "revoke",
        (Method::POST, "/oauth/token") if data["grant_type"] == "refresh_token" => "refresh",
        (Method::POST, "/oauth/token") => "exchange",
        (Method::POST, "/realtime/sd") => "offer",
        (Method::POST, "/backend-api/codex/responses") => "planner",
        _ => return Err(S::NOT_FOUND),
    };
    let fault = service.settings.faults.get(endpoint).copied();
    match fault {
        Some(Fault::Gone) => return Err(S::GONE),
        Some(Fault::Slow(delay)) => sleep(delay).await,
        Some(Fault::Refuse | Fault::Expired) if endpoint == "browser" => {}
        Some(Fault::Refuse) => return Err(S::FORBIDDEN),
        Some(Fault::Expired) => return Err(S::UNAUTHORIZED),
        Some(Fault::Used) => return Err(S::TOO_MANY_REQUESTS),
        _ => {}
    }
    let result = match endpoint {
        "browser" => {
            let query = params(parts.uri.query().unwrap_or_default().as_bytes());
            let mut redirect = Url::parse(query.get("redirect_uri").ok_or(S::BAD_REQUEST)?)
                .map_err(|_| S::BAD_REQUEST)?;
            if redirect.scheme() != "http"
                || redirect.host_str() != Some("localhost")
                || redirect.path() != "/auth/callback"
            {
                return Err(S::BAD_REQUEST);
            }
            if query
                .get("client_id")
                .is_none_or(|id| id != crate::issuer::CLIENT)
                || query.get("scope").is_none_or(|s| s != crate::issuer::SCOPE)
            {
                return Err(S::BAD_REQUEST);
            }
            *service.nonce.lock().unwrap() =
                Some(query.get("nonce").ok_or(S::BAD_REQUEST)?.clone());
            let (key, value) = match fault {
                Some(Fault::Refuse) => ("error", "access_denied"),
                Some(Fault::Expired) => ("error", "expired_token"),
                _ => ("code", "local"),
            };
            redirect
                .query_pairs_mut()
                .append_pair("state", query.get("state").ok_or(S::BAD_REQUEST)?)
                .append_pair(key, value);
            return Ok(Redirect::to(redirect.as_str()).into_response());
        }
        "keys" => crate::issuer::jwks(),
        "revoke" => return Ok(S::OK.into_response()),
        "exchange" | "refresh" => {
            let grant_request = if endpoint == "exchange" {
                json!(params(&bytes))
            } else {
                data
            };
            if grant_request["client_id"] != crate::issuer::CLIENT
                || grant_request.get("resource").is_some()
                || endpoint == "exchange" && grant_request["code"] != "local"
                || endpoint == "refresh" && grant_request["refresh_token"] != "pretend-refresh"
            {
                return Err(S::UNAUTHORIZED);
            }
            let mut grant = json!({"access_token":"pretend-access","refresh_token":"pretend-refresh","expires_in":if endpoint=="exchange" && service.settings.short_login{30}else{3600}});
            if endpoint == "exchange" {
                let nonce = service
                    .nonce
                    .lock()
                    .unwrap()
                    .take()
                    .ok_or(S::UNAUTHORIZED)?;
                let claims = crate::issuer::claims(&service.issuer, crate::issuer::CLIENT, &nonce);
                grant["id_token"] = crate::issuer::signed(&claims).into();
            }
            grant
        }
        "planner" => {
            let turn = service.reviews.fetch_add(1, Ordering::Relaxed);
            let name = if turn == 0 {
                "set_directive"
            } else {
                "finish_task"
            };
            let item = json!({"type":"function_call","name":name,"call_id":format!("call_{turn}"),"arguments":json!({"memory":"","text":"Check the field"}).to_string(),"status":"completed"});
            let done = json!({"type":"response.output_item.done","item":item});
            let end = json!({"type":"response.completed","response":{"status":"completed","output":[item]}});
            return Ok(([("content-type","text/event-stream")],format!("event: response.output_item.done\ndata: {done}\n\nevent: response.completed\ndata: {end}\n\n")).into_response());
        }
        _ => {
            let transport = &data["transport"];
            if transport["type"] != "webrtc"
                || transport["dcid"] != 0
                || data["session"]["type"] != "skydive"
            {
                return Err(S::BAD_REQUEST);
            }
            let offer = transport["sdp"].as_str().ok_or(S::BAD_REQUEST)?;
            let peer = Peer::new().await.map_err(|_| S::INTERNAL_SERVER_ERROR)?;
            let (sdp, audio) = peer.answer(offer).await.map_err(|_| S::BAD_REQUEST)?;
            if let Some(tx) = &service.live {
                peer.media.live.get_or_init(Default::default);
                tokio::spawn(crate::live::run(peer, tx.clone()));
            } else {
                let (steps, limit) = service
                    .sessions
                    .lock()
                    .unwrap()
                    .pop_front()
                    .ok_or(S::CONFLICT)?;
                let reports = service.reports.clone();
                tokio::spawn(async move {
                    let _ = reports.send(session::run(peer, audio, steps, limit).await);
                });
            }
            json!({"transport":{"type":"webrtc","dcid":0,"sdp":sdp}})
        }
    };
    Ok(Json(result).into_response())
}
