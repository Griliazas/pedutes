use axum::{
    extract::{ConnectInfo, Request},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

// Paprastas atmintyje laikomas limitatorius: max uzklausu per langa kiekvienam raktui (veiksmas + IP).
// Perkrovus serveri skaitikliai nusinulina.

const LOGIN_MAX: usize = 10;
const LOGIN_WINDOW: Duration = Duration::from_secs(5 * 60);
const REGISTER_MAX: usize = 5;
const REGISTER_WINDOW: Duration = Duration::from_secs(60 * 60);
const PRUNE_AFTER: Duration = Duration::from_secs(60 * 60); // = ilgiausias langas
const PRUNE_THRESHOLD: usize = 10_000;

struct Limiter {
    hits: Mutex<HashMap<String, Vec<Instant>>>,
}

static LIMITER: LazyLock<Limiter> = LazyLock::new(|| Limiter {
    hits: Mutex::new(HashMap::new()),
});

impl Limiter {
    fn allow(&self, key: String, max: usize, window: Duration) -> bool {
        let now = Instant::now();
        let mut map = self.hits.lock().unwrap_or_else(|e| e.into_inner());

        // kad zemelapis neaugtu be galo
        if map.len() > PRUNE_THRESHOLD {
            map.retain(|_, v| {
                v.last()
                    .is_some_and(|t| now.duration_since(*t) < PRUNE_AFTER)
            });
        }

        let entry = map.entry(key).or_default();
        entry.retain(|t| now.duration_since(*t) < window);

        if entry.len() >= max {
            return false;
        }

        entry.push(now);
        true
    }
}

// Uz reverse proxy (nginx/Caddy) tikrasis IP ateina X-Forwarded-For antrastoje.
// Naudojama TIK jei nustatyta TRUST_PROXY=true, ir imamas DESINIAUSIAS irasas
// (ta, kuri prideda jusu proxy), nes kairieji gali buti suklastoti.
fn client_ip(req: &Request) -> String {
    let trust_proxy = matches!(
        std::env::var("TRUST_PROXY").as_deref(),
        Ok("true") | Ok("1")
    );

    if trust_proxy {
        let forwarded = req
            .headers()
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());

        if let Some(ip) = forwarded {
            return ip.to_string();
        }
    }

    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

pub async fn limit_auth(req: Request, next: Next) -> Response {
    if *req.method() == Method::POST {
        let rule = match req.uri().path() {
            "/login" => Some(("login", LOGIN_MAX, LOGIN_WINDOW)),
            "/register" => Some(("register", REGISTER_MAX, REGISTER_WINDOW)),
            _ => None,
        };

        if let Some((name, max, window)) = rule {
            let key = format!("{name}:{}", client_ip(&req));
            if !LIMITER.allow(key, max, window) {
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    "Too many attempts. Please try again later.",
                )
                    .into_response();
            }
        }
    }

    next.run(req).await
}