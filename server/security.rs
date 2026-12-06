// saugumo failas
//opsec level idk
use axum::{
    extract::Request,
    http::{header, HeaderName, HeaderValue},
    middleware::Next,
    response::Response,
};

// Content Security Policy, sako narsyklei is kur galima kelti ka
// viskas tik is musu paciu, isskyrus boxicons ir google fontus, bet juos galima naudot kiek ziurejom tai viskas ok
// script-src tik 'self' tai jokiu inline scriptu
const CSP: &str = "default-src 'self'; \
script-src 'self'; \
style-src 'self' https://cdn.boxicons.com https://fonts.googleapis.com; \
font-src 'self' https://cdn.boxicons.com https://fonts.gstatic.com data:; \
img-src 'self' data:; \
connect-src 'self'; \
object-src 'none'; \
base-uri 'self'; \
form-action 'self'; \
frame-ancestors 'none'";

//pasiima atsakyma ir prideda headerius prie jo
pub async fn add_security_headers(req: Request, next: Next) -> Response {
    // pirma paleidziam uzklausa, tada keiciam atsakyma
    let mut res = next.run(req).await;
    let headers = res.headers_mut();

    // CSP
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    // niekas negali idet musu svetaines i iframe clickjacking thingamajig
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    // narsykle nespelioja failu tipu
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // i kitas svetaines siunciam tik domena
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    // kamera, mikrofonas ir lokacija isjungti, nes mes ne blogieciai
    headers.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );

    res
}