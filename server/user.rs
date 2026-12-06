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

#[derive(Clone, Debug)]
pub struct SessionUser {
    pub username: String,
    pub csrf_token: String,
    pub avatar: i64,
    pub role: String,
}

impl SessionUser {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }

    pub fn can_manage(&self, owner: &str) -> bool {
        self.username == owner || self.is_admin()
    }
}

pub async fn current_session(
    jar: &CookieJar,
    pool: &SqlitePool,
) -> Option<SessionUser> {
    let session_id = jar.get("session_id")?.value();

    let row: Option<(String, String, i64, String)> = sqlx::query_as(
        "SELECT s.username, s.csrf_token, u.avatar, u.role
         FROM sessions s
         JOIN users u ON s.username = u.username
         WHERE s.id = ? AND s.expires_at > datetime('now')",
    )
    .bind(session_id)
    .fetch_optional(pool)
    .await
    .unwrap_or(None);

    row.map(|(username, csrf_token, avatar, role)| SessionUser {
        username,
        csrf_token,
        avatar,
        role,
    })
}

pub fn valid_csrf(expected: &str, submitted: Option<&str>) -> bool {
    submitted == Some(expected)
}

pub fn char_len(s: &str) -> usize {
    s.replace("\r\n", "\n").chars().count()
}

#[derive(Deserialize)]
pub struct LogoutForm {
    csrf_token: Option<String>,
}

pub async fn logout_user(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<LogoutForm>,
) -> axum::response::Response {
    if let Some(session) = current_session(&jar, &pool).await {
        if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
            return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
        }
    }

    if let Some(cookie) = jar.get("session_id") {
        let _ = sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(cookie.value())
            .execute(&pool)
            .await;
    }

    let mut cookie = Cookie::from("session_id");
    cookie.set_path("/");
    (jar.remove(cookie), Redirect::to("/")).into_response()
}

#[derive(Deserialize)]
pub struct UserForm {
    username: String,
    password: String,
}

pub async fn register_user(
    State(pool): State<SqlitePool>,
    Form(form): Form<UserForm>,
) -> axum::response::Response {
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

    let salt = SaltString::generate(&mut OsRng);
    let password_hash = match Argon2::default()
        .hash_password(form.password.as_bytes(), &salt)
    {
        Ok(hash) => hash.to_string(),
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not process registration.",
            )
                .into_response();
        }
    };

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

pub async fn login_user(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<UserForm>,
) -> axum::response::Response {
    let username = form.username.trim();

    let result: Result<Option<(String,)>, _> = sqlx::query_as(
        "SELECT password_hash FROM users
         WHERE username = ?",
    )
    .bind(username)
    .fetch_optional(&pool)
    .await;

    let stored_hash = match result {
        Ok(Some((hash,))) => hash,
        Ok(None) => {
            return (StatusCode::UNAUTHORIZED, "Invalid username or password.").into_response();
        }
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "Database error.").into_response();
        }
    };

    let parsed_hash = match PasswordHash::new(&stored_hash) {
        Ok(hash) => hash,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Password verification error.",
            )
                .into_response();
        }
    };

    let password_correct = Argon2::default()
        .verify_password(form.password.as_bytes(), &parsed_hash)
        .is_ok();

    if password_correct {
        if let Some(old_cookie) = jar.get("session_id") {
            let _ = sqlx::query("DELETE FROM sessions WHERE id = ?")
                .bind(old_cookie.value())
                .execute(&pool)
                .await;
        }

        let _ = sqlx::query("DELETE FROM sessions WHERE expires_at <= datetime('now')")
            .execute(&pool)
            .await;

        let session_id = SaltString::generate(&mut OsRng).to_string();
        let csrf_token = SaltString::generate(&mut OsRng).to_string();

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

#[derive(Deserialize)]
pub struct AvatarForm {
    avatar: i64,
    csrf_token: Option<String>,
}

pub async fn change_avatar(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<AvatarForm>,
) -> axum::response::Response {
    let Some(session) = current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "You must be logged in.").into_response();
    };

    if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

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

// 1. Slapyvardžio keitimas
pub async fn update_username(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<UpdateUsernameForm>,
) -> axum::response::Response {
    let Some(session) = current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "You must be logged in.").into_response();
    };

    if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    let new_username = form.new_username.trim();
    if new_username.is_empty() || char_len(new_username) > 32 {
        return (StatusCode::BAD_REQUEST, "Invalid username.").into_response();
    }

    match rename_user(&pool, &session.username, new_username).await {
        Ok(()) => Redirect::to("/settings?success=username_updated").into_response(),
        Err(_) => Redirect::to("/settings?error=update_failed").into_response(),
    }
}

// 2. Slaptažodžio keitimas
pub async fn update_password(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<UpdatePasswordForm>,
) -> axum::response::Response {
    let Some(session) = current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "You must be logged in.").into_response();
    };

    if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    if char_len(&form.new_password) < 8 || char_len(&form.new_password) > 128 {
        return (StatusCode::BAD_REQUEST, "Password must be at least 8 characters long.").into_response();
    }

    // Paimame dabartinį slaptažodžio hash'ą iš duomenų bazės, kad patikrintume seną slaptažodį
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

    let parsed_hash = match PasswordHash::new(&hash) {
        Ok(h) => h,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "Password error.").into_response(),
    };

    // Patikriname ar teisingai įvestas esamas slaptažodis
    let password_correct = Argon2::default()
        .verify_password(form.current_password.as_bytes(), &parsed_hash)
        .is_ok();

    if !password_correct {
        return Redirect::to("/settings?error=invalid_current_password").into_response();
    }

    // Sugeneruojame naują hash'ą naujam slaptažodžiui
    let salt = SaltString::generate(&mut OsRng);
    let new_password_hash = match Argon2::default()
        .hash_password(form.new_password.as_bytes(), &salt)
    {
        Ok(h) => h.to_string(),
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "Could not hash password.").into_response(),
    };

    // Atnaujiname duomenų bazėje
    let result = sqlx::query("UPDATE users SET password_hash = ? WHERE username = ?")
        .bind(&new_password_hash)
        .bind(&session.username)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => Redirect::to("/settings?success=password_updated").into_response(),
        Err(_) => Redirect::to("/settings?error=password_failed").into_response(),
    }
}

// 3. Paskyros ištrynimas
pub async fn delete_account(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<DeleteAccountForm>,
) -> axum::response::Response {
    let Some(session) = current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "You must be logged in.").into_response();
    };

    if !valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // Ištriname vartotoją (CASCADE ištrins sesijas, postus, writeup'us ir t.t.)
    let result = sqlx::query("DELETE FROM users WHERE username = ?")
        .bind(&session.username)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => {
            // Sunaikiname sesijos slapuką
            let mut cookie = Cookie::from("session_id");
            cookie.set_path("/");
            (jar.remove(cookie), Redirect::to("/login?success=account_deleted")).into_response()
        }
        Err(_) => Redirect::to("/settings?error=delete_failed").into_response(),
    }
}

fn cookie_secure() -> bool {
    !matches!(
        std::env::var("COOKIE_SECURE").as_deref(),
        Ok("false") | Ok("0")
    )
}

async fn rename_user(pool: &SqlitePool, old: &str, new: &str) -> Result<(), sqlx::Error> {
    const CHILD_UPDATES: [&str; 7] = [
        "UPDATE sessions         SET username = ? WHERE username = ?",
        "UPDATE posts            SET username = ? WHERE username = ?",
        "UPDATE comments         SET username = ? WHERE username = ?",
        "UPDATE votes            SET username = ? WHERE username = ?",
        "UPDATE writeups         SET username = ? WHERE username = ?",
        "UPDATE writeup_votes    SET username = ? WHERE username = ?",
        "UPDATE writeup_comments SET username = ? WHERE username = ?",
    ];

    let mut tx = pool.begin().await?;

    // FK patikra atidedama iki COMMIT; po commit'o pragma išsijungia pati
    sqlx::query("PRAGMA defer_foreign_keys = ON")
        .execute(&mut *tx)
        .await?;

    sqlx::query("UPDATE users SET username = ? WHERE username = ?")
        .bind(new)
        .bind(old)
        .execute(&mut *tx)
        .await?;

    for sql in CHILD_UPDATES {
        sqlx::query(sql)
            .bind(new)
            .bind(old)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await
}