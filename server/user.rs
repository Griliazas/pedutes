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
        || username.len() > 32
        || form.password.len() < 8
        || form.password.len() > 128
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
        cookie.set_secure(true);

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