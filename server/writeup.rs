use axum::{
    extract::{Form, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use sqlx::SqlitePool;

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Deserialize)]
pub struct WriteupForm {
    pub title: String,
    pub description: String,
    pub content: String,
    pub tag: String,
}

pub async fn create_writeup(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<WriteupForm>,
) -> axum::response::Response {
    let username = match jar.get("username") {
        Some(cookie) => cookie.value().to_string(),
        None => return Redirect::to("/login").into_response(),
    };

    let title = form.title.trim();
    let description = form.description.trim();
    let content = form.content.trim();

    if title.is_empty() || description.is_empty() || content.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            "Uzpildyk viskaaa ngkjjkjllll~.",
        )
            .into_response();
    }

    let tag = match form.tag.as_str() {
        "General" | "Web" | "Crypto" | "Rev" | "Pwn" | "Forensics" | "OSINT" | "Misc" => form.tag.as_str(),
        _ => "Misc",
    };

    let result = sqlx::query(
        "INSERT INTO writeups (username, title, description, content, tag) VALUES (?, ?, ?, ?, ?)"
    )
    .bind(&username)
    .bind(title)
    .bind(description)
    .bind(content)
    .bind(tag)
    .execute(&pool)
    .await;

    match result {
        Ok(_) => Redirect::to("/writeups").into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "oops nepaejo issaugot.",
        )
            .into_response(),
    }
}

pub async fn render_writeups(pool: &SqlitePool) -> String {
    let writeups: Vec<(i64, String, String, String, String, i64)> = sqlx::query_as(
        "SELECT writeups.id, writeups.username, writeups.title, writeups.description,
                COALESCE(writeups.tag, 'Misc'), COALESCE(users.avatar, 1)
         FROM writeups
         LEFT JOIN users ON writeups.username = users.username
         ORDER BY writeups.id DESC"
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    let mut html = String::new();
    for (id, author, title, description, tag, avatar) in writeups {
        let avatar_src = format!("../res/avatars/pic{}.png", avatar);
        let safe_tag = escape_html(&tag);

        html.push_str(&format!(
            r#"<section class="post-box">
                <div class="post-user">
                    <img src="{}" alt="avatar" class="post-avatar">
                    <span>@{}</span>
                    <span class="post-tag {}">{}</span>
                </div>
                <h2 class="writeup-title">{}</h2>
                <p class="post-content">{}</p>
                <div class="writeup-footer">
                    <a href="/writeup/{}" class="btn read-more-btn">Read more</a>
                </div>
            </section>"#,
            avatar_src,
            escape_html(&author),
            safe_tag,
            safe_tag,
            escape_html(&title),
            escape_html(&description),
            id
        ));
    }

    if html.is_empty() {
        html = "<p>Nieko ner :P</p>".to_string();
    }

    html
}

pub async fn render_single_writeup(pool: &SqlitePool, writeup_id: i64) -> Option<String> {
    let row: Option<(String, String, String, String, String, i64)> = sqlx::query_as(
        "SELECT writeups.username, writeups.title, writeups.description, writeups.content,
                COALESCE(writeups.tag, 'Misc'), COALESCE(users.avatar, 1)
         FROM writeups
         LEFT JOIN users ON writeups.username = users.username
         WHERE writeups.id = ?"
    )
    .bind(writeup_id)
    .fetch_optional(pool)
    .await
    .unwrap_or(None);

    row.map(|(author, title, description, content, tag, avatar)| {
        let avatar_src = format!("../res/avatars/pic{}.png", avatar);
        let safe_tag = escape_html(&tag);
        let safe_content = escape_html(&content);

        format!(
            r#"<article class="post-box writeup-full">
                <div class="post-user">
                    <img src="{}" alt="avatar" class="post-avatar">
                    <span>@{}</span>
                    <span class="post-tag {}">{}</span>
                </div>
                <h1 class="writeup-full-title">{}</h1>
                <p class="writeup-full-desc">{}</p>
                <hr class="writeup-divider">
                <div class="writeup-body">{}</div>
                <div class="writeup-footer">
                    <a href="/writeups" class="btn">Back</a>
                </div>
            </article>"#,
            avatar_src,
            escape_html(&author),
            safe_tag,
            safe_tag,
            escape_html(&title),
            escape_html(&description),
            safe_content
        )
    })
}