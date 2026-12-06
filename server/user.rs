// vartotoju failas
//sesijos, registracija, login, nustatymai
//siaip jis isejo labai ilgas aciu dievui nerasem visko i main.rs
use axum::{
    extract::{Form, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Deserialize;
use sqlx::SqlitePool;

use argon2::{
    password_hash::{
        rand_core::OsRng,
        PasswordHash,
        PasswordHasher,
        PasswordVerifier,
        SaltString,
    },
    Argon2,
};

// kas yra prisijunges
// vardas, zetonas, avataras, role ir ar sedi kampe
#[derive(Clone, Debug)]
pub struct SessionUser {
    pub username: String,
    pub csrf_token: String,
    pub avatar: i64,
    pub role: String,
    pub timed_out: bool,
}

impl SessionUser {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }

    // redaguot ir trint gali savininkas arba adminas
    pub fn can_manage(&self, owner: &str) -> bool {
        self.username == owner || self.is_admin()
    }

    // timeout adminams negalioja, adminai per kieti mmmmmmmmm
    pub fn is_timed_out(&self) -> bool {
        self.timed_out && !self.is_admin()
    }
}

// jei sedi kampe tai 403
// naudojam postinant/redaguojant/balsuojant/komentuojant
pub fn deny_if_timed_out(session: &SessionUser) -> Option<axum::response::Response> {
    if session.is_timed_out() {
        Some(
            (
                StatusCode::FORBIDDEN,
                "You are timed out and cannot post, comment or vote right now.",
            )
                .into_response(),
        )
    } else {
        None
    }
}

// ieskom sesijos pagal slapuka, jei nera arba pasibaigus tai None
pub async fn current_session(
    jar: &CookieJar,
    pool: &SqlitePool,
) -> Option<SessionUser> {
    let session_id = jar.get("session_id")?.value();

    // banned = 0, uzbanintas laikomas neprisijungusiu
    // CASE gale tikrina ar timeout dar galioja (1 arba 0)
    let row: Option<(String, String, i64, String, i64)> = sqlx::query_as(
        "SELECT s.username, s.csrf_token, u.avatar, u.role,
                CASE WHEN u.timeout_until IS NOT NULL
                          AND u.timeout_until > datetime('now')
                     THEN 1 ELSE 0 END
         FROM sessions s
         JOIN users u ON s.username = u.username
         WHERE s.id = ? AND s.expires_at > datetime('now') AND u.banned = 0",
    )
    .bind(session_id)
    .fetch_optional(pool)
    .await
    .unwrap_or(None);

    row.map(|(username, csrf_token, avatar, role, timed_out)| SessionUser {
        username,
        csrf_token,
        avatar,
        role,
        timed_out: timed_out != 0,
    })
}

// ar zetonelis sutampa su tuo kas sesijoj
pub fn valid_csrf(expected: &str, submitted: Option<&str>) -> bool {
    submitted == Some(expected)
}

// ilgis simboliais o ne baitais jo paaiskinimas bus velesniam komentare
pub fn char_len(s: &str) -> usize {
    s.replace("\r\n", "\n").chars().count()
}

// argon2 valgo daug CPU tai metam i atskira gija
// argon2 toks storas
async fn hash_password_blocking(password: String) -> Option<String> {
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        let hashed = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|h| h.to_string());
        hashed.ok()
    })
    .await
    .ok()
    .flatten()
}

// Some(true/false) = patikrinta, None = kazkas sugedo
async fn verify_password_blocking(stored_hash: String, password: String) -> Option<bool> {
    tokio::task::spawn_blocking(move || {
        let parsed = PasswordHash::new(&stored_hash).ok()?;
        let ok = Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok();
        Some(ok)
    })
    .await
    .ok()
    .flatten()
}

// logout forma, tik CSRF
#[derive(Deserialize)]
pub struct LogoutForm {
    csrf_token: Option<String>,
}

// atsijungimas
pub async fn logout_user(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<LogoutForm>,
) -> axum::response::Response {
    // jei turim sesija tai tikrinam zetona
    if let Some(session) = current_session(&jar, &pool).await {
        if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
            return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
        }
    }

    // trinam sesija is db
    if let Some(cookie) = jar.get("session_id") {
        let _ = sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(cookie.value())
            .execute(&pool)
            .await;
    }

    // ir slapuka is narsykles, tada namo
    let mut cookie = Cookie::from("session_id");
    cookie.set_path("/");
    (jar.remove(cookie), Redirect::to("/")).into_response()
}

// login ir register forma
#[derive(Deserialize)]
pub struct UserForm {
    username: String,
    password: String,
}

// registracija
pub async fn register_user(
    State(pool): State<SqlitePool>,
    Form(form): Form<UserForm>,
) -> axum::response::Response {
    // vardas 1-32, slaptazodis 8-128 jo dar pakeitem kad pagal chars ziuretu nes priestai zmogutis galejo irasyt 4 lietuviskas raides
    let username = form.username.trim();
    if username.is_empty()
        || char_len(username) > 32
        || char_len(&form.password) < 8
        || char_len(&form.password) > 128
    {
        return (
            StatusCode::BAD_REQUEST,
            "Invalid username or password.",
        )
            .into_response();
    }

    // hashinam slaptazodi, niekada nelaikom tekstu kas mes tokie bezdziones?
    let Some(password_hash) = hash_password_blocking(form.password.clone()).await else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not process registration.",
        )
            .into_response();
    };

    // irasom, jei vardas uzimtas tai 409
    let result = sqlx::query(
        "INSERT INTO users (username, password_hash)
         VALUES (?, ?)",
    )
    .bind(username)
    .bind(&password_hash)
    .execute(&pool)
    .await;

    match result {
        Ok(_) => (StatusCode::CREATED, "Registration successful!").into_response(),
        Err(sqlx::Error::Database(err)) if err.is_unique_violation() => {
            (StatusCode::CONFLICT, "Username already exists.").into_response()
        }
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Database error.").into_response(),
    }
}

// prisijungimas
pub async fn login_user(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<UserForm>,
) -> axum::response::Response {
    let username = form.username.trim();

    // imam hasha ir ar uzbanintas
    let result: Result<Option<(String, i64)>, _> = sqlx::query_as(
        "SELECT password_hash, banned FROM users
         WHERE username = ?",
    )
    .bind(username)
    .fetch_optional(&pool)
    .await;

    // nera tokio vartotojo tai ta pati zinute kaip ir blogam slaptazodziui
    let (stored_hash, banned) = match result {
        Ok(Some((hash, banned))) => (hash, banned != 0),
        Ok(None) => {
            return (StatusCode::UNAUTHORIZED, "Invalid username or password.").into_response();
        }
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "Database error.").into_response();
        }
    };

    // tikrinam slaptazodi
    let Some(password_correct) =
        verify_password_blocking(stored_hash, form.password.clone()).await
    else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Password verification error.",
        )
            .into_response();
    };

    // banas sakomas tik tam kas zino teisinga slaptazodi
    if password_correct && banned {
        return (StatusCode::FORBIDDEN, "This account is banned :(").into_response();
    }

    if password_correct {
        // sena sesija LAUK
        if let Some(old_cookie) = jar.get("session_id") {
            let _ = sqlx::query("DELETE FROM sessions WHERE id = ?")
                .bind(old_cookie.value())
                .execute(&pool)
                .await;
        }

        // ir visas pasibaigusias, kad nesikauptu
        let _ = sqlx::query("DELETE FROM sessions WHERE expires_at <= datetime('now')")
            .execute(&pool)
            .await;

        // nauji random id ir CSRF zetonas
        let session_id = SaltString::generate(&mut OsRng).to_string();
        let csrf_token = SaltString::generate(&mut OsRng).to_string();

        // sesija galioja 1 diena siaip ilgai gan
        if sqlx::query(
            "INSERT INTO sessions (id, username, csrf_token, expires_at)
             VALUES (?, ?, ?, datetime('now', '+1 day'))",
        )
        .bind(&session_id)
        .bind(username)
        .bind(&csrf_token)
        .execute(&pool)
        .await
        .is_err()
        {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create session.",
            )
                .into_response();
        }

        // slapukas http_only SameSite Lax, secure pagal env
        let mut cookie = Cookie::new("session_id", session_id);
        cookie.set_path("/");
        cookie.set_http_only(true);
        cookie.set_same_site(SameSite::Lax);
        cookie.set_secure(cookie_secure());

        (jar.add(cookie), Redirect::to("/")).into_response()
    } else {
        (StatusCode::UNAUTHORIZED, "Invalid username or password.").into_response()
    }
}

// avataro keitimo forma
#[derive(Deserialize)]
pub struct AvatarForm {
    avatar: i64,
    csrf_token: Option<String>,
}

// avataro keitimas
pub async fn change_avatar(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<AvatarForm>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "You must be logged in.").into_response();
    };

    // CSRF
    if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // avataras turi buti realus failas,
    let avatar_path = format!("res/avatars/pic{}.png", form.avatar);
    if form.avatar < 1 || !std::path::Path::new(&avatar_path).is_file() {
        return (StatusCode::BAD_REQUEST, "Invalid avatar selection.").into_response();
    }

    let result = sqlx::query(
        "UPDATE users SET avatar = ?
         WHERE username = ?",
    )
    .bind(form.avatar)
    .bind(&session.username)
    .execute(&pool)
    .await;

    match result {
        Ok(result) if result.rows_affected() > 0 => {
            (StatusCode::OK, "Profile picture updated!").into_response()
        }
        Ok(_) => (StatusCode::UNAUTHORIZED, "User not found.").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Database error.").into_response(),
    }
}

// nustatymu formos
#[derive(Deserialize)]
pub struct UpdateUsernameForm {
    new_username: String,
    csrf_token: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdatePasswordForm {
    current_password: String,
    new_password: String,
    csrf_token: Option<String>,
}

#[derive(Deserialize)]
pub struct DeleteAccountForm {
    csrf_token: Option<String>,
}

// user keitimas
pub async fn update_username(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<UpdateUsernameForm>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "You must be logged in.").into_response();
    };

    // CSRF
    if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // vardas
    let new_username = form.new_username.trim();
    if new_username.is_empty() || char_len(new_username) > 32 {
        return (StatusCode::BAD_REQUEST, "Invalid username.").into_response();
    }

    // rename_user pakeicia visur, nebentr jei kazkas kitas turi user tada rodos nieko nerodo bet gal susipras
    match rename_user(&pool, &session.username, new_username).await {
        Ok(()) => Redirect::to("/settings?success=username_updated").into_response(),
        Err(_) => Redirect::to("/settings?error=update_failed").into_response(),
    }
}

//slaptiko keitimas
pub async fn update_password(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<UpdatePasswordForm>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "You must be logged in.").into_response();
    };

    // CSRF
    if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // naujas slaptazodis 8-128
    if char_len(&form.new_password) < 8 || char_len(&form.new_password) > 128 {
        return (StatusCode::BAD_REQUEST, "Password must be at least 8 characters long.").into_response();
    }

    // imam sena hasha, nes reikia patikrinti ar zmogus zino sena slaptazodi
    let stored_hash: Option<(String,)> = sqlx::query_as(
        "SELECT password_hash FROM users WHERE username = ?"
    )
    .bind(&session.username)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);

    let Some((hash,)) = stored_hash else {
        return (StatusCode::UNAUTHORIZED, "User not found.").into_response();
    };

    // ar sena slaptazodi ivede teisingai
    let Some(password_correct) =
        verify_password_blocking(hash, form.current_password.clone()).await
    else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Password error.").into_response();
    };

    if !password_correct {
        return Redirect::to("/settings?error=invalid_current_password").into_response();
    }

    // hashinam nauja
    let Some(new_password_hash) = hash_password_blocking(form.new_password.clone()).await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Could not hash password.").into_response();
    };

    // irasom i db
    let result = sqlx::query("UPDATE users SET password_hash = ? WHERE username = ?")
        .bind(&new_password_hash)
        .bind(&session.username)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => {
            //paliekam tik sita sesija
            let current_id = jar
                .get("session_id")
                .map(|c| c.value().to_string())
                .unwrap_or_default();

            let _ = sqlx::query("DELETE FROM sessions WHERE username = ? AND id != ?")
                .bind(&session.username)
                .bind(&current_id)
                .execute(&pool)
                .await;

            Redirect::to("/settings?success=password_updated").into_response()
        }
        Err(_) => Redirect::to("/settings?error=password_failed").into_response(),
    }
}

// bombinam paskyra
pub async fn delete_account(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<DeleteAccountForm>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "You must be logged in.").into_response();
    };

    // CSRF
    if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // trinam useri postu neber
    let result = sqlx::query("DELETE FROM users WHERE username = ?")
        .bind(&session.username)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => {
            // slapuka irgi lauk
            let mut cookie = Cookie::from("session_id");
            cookie.set_path("/");
            (jar.remove(cookie), Redirect::to("/login?success=account_deleted")).into_response()
        }
        Err(_) => Redirect::to("/settings?error=delete_failed").into_response(),
    }
}

// ar slapukas secure (tik https), isjungiam su COOKIE_SECURE=false
fn cookie_secure() -> bool {
    !matches!(
        std::env::var("COOKIE_SECURE").as_deref(),
        Ok("false") | Ok("0")
    )
}

// pervadina useri visur kur jis minimas
async fn rename_user(pool: &SqlitePool, old: &str, new: &str) -> Result<(), sqlx::Error> {
    // visos lenteles kur reikia pakeisti varda
    const CHILD_UPDATES: [&str; 7] = [
        "UPDATE sessions         SET username = ? WHERE username = ?",
        "UPDATE posts            SET username = ? WHERE username = ?",
        "UPDATE comments         SET username = ? WHERE username = ?",
        "UPDATE votes            SET username = ? WHERE username = ?",
        "UPDATE writeups         SET username = ? WHERE username = ?",
        "UPDATE writeup_votes    SET username = ? WHERE username = ?",
        "UPDATE writeup_comments SET username = ? WHERE username = ?",
    ];

    //arba viskas pasikeicia arba nieko
    let mut tx = pool.begin().await?;

    // foreign key patikra atidedam iki commit, kitaip nei viena lentele nesutiks pirma keistis
    // po commit pati issijungia
    sqlx::query("PRAGMA defer_foreign_keys = ON")
        .execute(&mut *tx)
        .await?;

    // pirma users
    sqlx::query("UPDATE users SET username = ? WHERE username = ?")
        .bind(new)
        .bind(old)
        .execute(&mut *tx)
        .await?;

    // tada visa kita
    for sql in CHILD_UPDATES {
        sqlx::query(sql)
            .bind(new)
            .bind(old)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await
}