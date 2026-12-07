// rate limit failas, apsauga nuo spamo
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

// Plimitatorius yra toks
//max uzklausu per langa kiekvienam raktui (veiksmas + IP).
// Perkrovus serveri skaitikliai nusinulina gaila

// login: 10 bandymu per 5 min
const LOGIN_MAX: usize = 10;
const LOGIN_WINDOW: Duration = Duration::from_secs(5 * 60);
// register: 5 per valanda
const REGISTER_MAX: usize = 5;
const REGISTER_WINDOW: Duration = Duration::from_secs(60 * 60);
// valymo nustatymai
const PRUNE_AFTER: Duration = Duration::from_secs(60 * 60); // = ilgiausias langas
const PRUNE_THRESHOLD: usize = 10_000;

// raktas (veiksmas + IP) > kada buvo uzklausos
struct Limiter {
    hits: Mutex<HashMap<String, Vec<Instant>>>,
}

// vienas limitatorius visam serveriui nes neiperkam daugiau
static LIMITER: LazyLock<Limiter> = LazyLock::new(|| Limiter {
    hits: Mutex::new(HashMap::new()),
});

impl Limiter {
    // true = leidziam
    // false = per daug uzklausu
    fn allow(&self, key: String, max: usize, window: Duration) -> bool {
        let now = Instant::now();
        // jei mutex uzsipoisonino vis tiek imam duomenis ir tesiam ka jau bedarysim
        let mut map = self.hits.lock().unwrap_or_else(|e| e.into_inner());

        // valom senus
        //ar blogai kad valom svetaine dazniau nei as savo buta?
        if map.len() > PRUNE_THRESHOLD {
            map.retain(|_, v| {
                v.last()
                    .is_some_and(|t| now.duration_since(*t) < PRUNE_AFTER)
            });
        }

        // metam lauk uzklausas kurios jau nebe lange
        let entry = map.entry(key).or_default();
        entry.retain(|t| now.duration_since(*t) < window);

        // per daug tai nebeleidziam
        if entry.len() >= max {
            return false;
        }

        // kitaip uzsirasom si bandyma ir leidziam
        entry.push(now);
        true
    }
}

// Tikras IP
// Naudojama tik jeiTRUST_PROXY=true imamas desinys irasas
// kairieji gali but suklastoti ar kazka
fn client_ip(req: &Request) -> String {
    // ar tikim proxy antrastem?
    let trust_proxy = matches!(
        std::env::var("TRUST_PROXY").as_deref(),
        Ok("true") | Ok("1")
    );

    if trust_proxy {
        // imam paskutini IP is X-Forwarded-For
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

    // be proxy imam tiesiogini prisijungimo IP jei nera tai unknown mmmmbbbbbbbbbb
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

// middleware
pub async fn limit_auth(req: Request, next: Next) -> Response {
    if *req.method() == Method::POST {
        // kuri taisykle taikom pagal kelia
        let rule = match req.uri().path() {
            "/login" => Some(("login", LOGIN_MAX, LOGIN_WINDOW)),
            "/register" => Some(("register", REGISTER_MAX, REGISTER_WINDOW)),
            _ => None,
        };

        if let Some((name, max, window)) = rule {
            // raktas = veiksmas + IP, pvz "login:1.2.3.4"
            let key = format!("{name}:{}", client_ip(&req));
            // per daug bandymu, 429
            if !LIMITER.allow(key, max, window) {
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    "Too many attempts. Please try again later.",
                )
                    .into_response();
            }
        }
    }

    // viskas gera tai planas toks
    next.run(req).await
}

// Cooldown'ai: kiek reikia palaukti tarp dvieju veiksmu (postas, komentaras)
// Raktas = veiksmas + username, perkrovus serveri nusinulina kaip ir kiti skaitikliai
pub const POST_COOLDOWN: Duration = Duration::from_secs(60);
pub const COMMENT_COOLDOWN: Duration = Duration::from_secs(15);

// veiksmas + username > kada paskutini karta leista
static COOLDOWNS: LazyLock<Mutex<HashMap<String, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

// Ok(()) = leidziam ir vienu metu uzsirasom nauja laika
// Err(sek) = per anksti, tiek sekundziu dar laukt
// tikrinimas ir irasymas vyksta po vienu mutex'u, tai du vienu metu atsiusti
// requestai negali abu praeiti
pub fn check_cooldown(action: &str, username: &str, cooldown: Duration) -> Result<(), u64> {
    let now = Instant::now();
    let mut map = COOLDOWNS.lock().unwrap_or_else(|e| e.into_inner());

    // valom senus kad zemelapis neauga be galo
    if map.len() > PRUNE_THRESHOLD {
        map.retain(|_, t| now.duration_since(*t) < cooldown.max(POST_COOLDOWN));
    }

    let key = format!("{action}:{username}");
    if let Some(last) = map.get(&key) {
        let elapsed = now.duration_since(*last);
        if elapsed < cooldown {
            // apvalinam i virsu, kad niekada nerodytu "0s"
            return Err((cooldown - elapsed).as_secs() + 1);
        }
    }

    map.insert(key, now);
    Ok(())
}