// nuotrauku ikelimas write-up'ams
// failas siunciamas kaip "raw" body (be multipart), tipas nustatomas pagal failo turini
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect},
};
use axum_extra::extract::cookie::CookieJar;
use rand_core::{OsRng, RngCore};
use sqlx::SqlitePool;

// aplankas kur saugom failus (kuriamas paleidziant serveri)
pub const UPLOAD_DIR: &str = "uploads";
// max 2 MB vienam paveikslui
pub const MAX_UPLOAD_BYTES: usize = 2 * 1024 * 1024;

// tipas pagal pirmus baitus (magic bytes), o ne pagal kliento siunciama varda ar Content-Type
// SVG sąmoningai neleidziam, nes jame gali buti scriptu
fn detect_image_ext(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("gif")
    } else if data.len() > 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

// ar failo vardas toks kokį mes patys sugeneruojam (32 hex + leistinas pletinys)
// naudojama ir upload'e ir atvaizduojant, kad niekas neidetu savo kelio
pub fn valid_upload_name(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else {
        return false;
    };
    stem.len() == 32
        && stem.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && matches!(ext, "png" | "jpg" | "gif" | "webp")
}

// POST /upload, body = paveikslo baitai, antraste X-CSRF-Token
// atsakymas: nuotraukos URL pvz /uploads/<hex>.png
pub async fn upload_image(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    // CSRF per antraste
    let token = headers.get("x-csrf-token").and_then(|v| v.to_str().ok());
    if !crate::user::valid_csrf(&session.csrf_token, token) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // timeoutintas negali
    if let Some(denied) = crate::user::deny_if_timed_out(&session) {
        return denied;
    }

    // dydis
    if body.is_empty() {
        return (StatusCode::BAD_REQUEST, "No file received.").into_response();
    }
    if body.len() > MAX_UPLOAD_BYTES {
        return (StatusCode::PAYLOAD_TOO_LARGE, "Image must be 2 MB or smaller.").into_response();
    }

    // tipas
    let Some(ext) = detect_image_ext(&body) else {
        return (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Only PNG, JPEG, GIF and WebP images are allowed.",
        )
            .into_response();
    };

    // spam apsauga: 1 nuotrauka per 5s
    if let Err(wait) = crate::ratelimit::check_cooldown(
        "upload",
        &session.username,
        std::time::Duration::from_secs(5),
    ) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            format!("Slow down! You can upload again in {wait}s."),
        )
            .into_response();
    }

    // serverio sugeneruotas vardas, kliento vardas niekur nenaudojamas
    let mut raw = [0u8; 16];
    OsRng.fill_bytes(&mut raw);
    let stem: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let name = format!("{stem}.{ext}");

    let path = std::path::Path::new(UPLOAD_DIR).join(&name);
    if tokio::fs::write(&path, &body).await.is_err() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to save image.").into_response();
    }

    (StatusCode::CREATED, format!("/uploads/{name}")).into_response()
}

// failas triname tik jei jo nebenaudoja jokia writeup_images eilute
pub async fn remove_if_unreferenced(pool: &SqlitePool, name: &str) {
    if !valid_upload_name(name) {
        return;
    }

    let uses: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM writeup_images WHERE filename = ?")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap_or(1);

    if uses == 0 {
        let _ = tokio::fs::remove_file(std::path::Path::new(UPLOAD_DIR).join(name)).await;
    }
}