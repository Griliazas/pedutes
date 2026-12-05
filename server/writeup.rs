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
        None => {
            return (
                StatusCode::UNAUTHORIZED,
                "prisijunk loxas",
            ).into_response();
        }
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
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                "Neteisingas tagas debile lerva",
            ).into_response();
        }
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

pub async fn render_writeups(pool: &SqlitePool, username: Option<&str>) -> String {
    let writeups: Vec<(i64, String, String, String, String, i64, i64, i64)> = sqlx::query_as(
        "SELECT writeups.id, writeups.username, writeups.title, writeups.description,
                COALESCE(writeups.tag, 'Misc'), COALESCE(users.avatar, 1),
                COALESCE((SELECT SUM(vote) FROM writeup_votes
                    WHERE writeup_votes.writeup_id = writeups.id), 0),
                COALESCE((SELECT vote FROM writeup_votes
                    WHERE writeup_votes.writeup_id = writeups.id
                    AND writeup_votes.username = ?), 0)
         FROM writeups
         LEFT JOIN users ON writeups.username = users.username
         ORDER BY writeups.id DESC"
    )
    .bind(username)
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    let mut html = String::new();
    for (id, author, title, description, tag, avatar, score, user_vote) in writeups {
        let avatar_src = format!("../res/avatars/pic{}.png", avatar);
        let safe_tag = escape_html(&tag);
        let upvote_class = if user_vote == 1 { "active" } else { "" };
        let downvote_class = if user_vote == -1 { "active" } else { "" };
        
        let score_class = match user_vote {
            1 => "positive",
            -1 => "negative",
            _ => "",
        };

        html.push_str(&format!(
            r#"<section class="post-box">
                <div class="post-user">
                    <img src="{}" alt="avatar" class="post-avatar">
                    <span>@{}</span>
                </div>

                <div class="writeup-header-row">
                    <h2 class="writeup-title">{}</h2>
                    <span class="post-tag {}">{}</span>
                </div>

                <p class="post-content writeup-description">{}</p>

                <div class="post-actions writeup-actions">
                    <form action="/writeup/vote" method="POST" class="post-votes">
                        <input type="hidden" name="writeup_id" value="{}">
                        <button type="submit" name="vote" value="1"
                            class="vote-btn upvote {}"
                            aria-label="Upvote">
                            <i class="bxf bx-arrow-big-up" aria-hidden="true"></i>
                        </button>
                        
                        <span class="vote-score {}">{score}</span>

                        <button type="submit" name="vote" value="-1"
                            class="vote-btn downvote {}"
                            aria-label="Downvote">
                            <i class="bxf bx-arrow-big-down" aria-hidden="true"></i>
                        </button>
                    </form>

                    <div class="writeup-footer">
                        <a href="/writeup/{}" class="btn read-more-btn">Read more</a>
                    </div>
                </div>
            </section>"#,
            avatar_src,
            escape_html(&author),
            escape_html(&title),
            safe_tag,
            safe_tag,
            escape_html(&description),
            id,
            upvote_class,
            score_class,
            downvote_class,
            id
        ));
    }

    if html.is_empty() {
        html = "<p>Nieko ner :P</p>".to_string();
    }

    html
}

pub async fn render_single_writeup(pool: &SqlitePool, writeup_id: i64, username: Option<&str>) -> Option<String> {
    let row: Option<(String, String, String, String, String, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT writeups.username, writeups.title, writeups.description, writeups.content,
                COALESCE(writeups.tag, 'Misc'), COALESCE(users.avatar, 1),
                writeups.id,
                COALESCE((SELECT SUM(vote) FROM writeup_votes
                    WHERE writeup_votes.writeup_id = writeups.id), 0),
                COALESCE((SELECT vote FROM writeup_votes
                    WHERE writeup_votes.writeup_id = writeups.id
                    AND writeup_votes.username = ?), 0)
         FROM writeups
         LEFT JOIN users ON writeups.username = users.username
         WHERE writeups.id = ?"
    )
    .bind(username)
    .bind(writeup_id)
    .fetch_optional(pool)
    .await
    .unwrap_or(None);

    let (author, title, description, content, tag, avatar, id, score, user_vote) = row?;

    let avatar_src = format!("../res/avatars/pic{}.png", avatar);
    let safe_tag = escape_html(&tag);
    let safe_content = escape_html(&content);

    let upvote_class = if user_vote == 1 { "active" } else { "" };
    let downvote_class = if user_vote == -1 { "active" } else { "" };
    
    let score_class = match user_vote {
        1 => "positive",
        -1 => "negative",
        _ => "",
    };

    // Užkrauname komentarus tam writeup'ui
    let comments: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT writeup_comments.username, writeup_comments.content, COALESCE(users.avatar, 1)
         FROM writeup_comments
         LEFT JOIN users ON writeup_comments.username = users.username
         WHERE writeup_comments.writeup_id = ?
         ORDER BY writeup_comments.id ASC"
    )
    .bind(writeup_id)
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    let comment_count = comments.len();
    let mut comments_html = String::new();
    for (c_author, c_content, c_avatar) in comments {
        comments_html.push_str(&format!(
            r#"<div class="comment-item">
                <img src="../res/avatars/pic{}.png" alt="avatar" class="comment-avatar">
                <div class="comment-body">
                    <span class="comment-author">@{}</span>
                    <p class="comment-text">{}</p>
                </div>
            </div>"#,
            c_avatar,
            escape_html(&c_author),
            escape_html(&c_content)
        ));
    }

    let comment_form_html = if username.is_some() {
        format!(
            r#"<form action="/writeup/comment" method="POST" class="comment-form">
                <input type="hidden" name="writeup_id" value="{id}">
                <input type="text" name="content" placeholder="Add to the discussion moid" maxlength="500" required>
                <button type="submit">Comment</button>
            </form>"#
        )
    } else {
        r#"<p class="comment-login-prompt"><a href="/login">Login</a> to comment</p>"#.to_string()
    };

    Some(format!(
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

            <div class="post-actions">
                <form action="/writeup/vote" method="POST" class="post-votes">
                    <input type="hidden" name="writeup_id" value="{id}">
                    <button type="submit" name="vote" value="1"
                        class="vote-btn upvote {upvote_class}"
                        aria-label="Upvote">
                        <i class="bxf bx-arrow-big-up"></i>
                    </button>
                    
                    <span class="vote-score {score_class}">{score}</span>

                    <button type="submit" name="vote" value="-1"
                        class="vote-btn downvote {downvote_class}"
                        aria-label="Downvote">
                        <i class="bxf bx-arrow-big-down"></i>
                    </button>
                </form>

                <details class="comments-details">
                    <summary class="comments-toggle">
                        <i class="bxf bx-message"></i> {comment_count}
                    </summary>
                    <div class="comments-section">
                        <div class="comments-list">
                            {comments_html}
                        </div>
                        {comment_form_html}
                    </div>
                </details>
            </div>

            <div class="writeup-footer" style="margin-top: 20px;">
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
    ))
}

#[derive(Deserialize)]
pub struct WriteupVoteForm {
    pub writeup_id: i64,
    pub vote: i64,
}

pub async fn vote_writeup(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<WriteupVoteForm>,
) -> axum::response::Response {
    let username = match jar.get("username") {
        Some(cookie) => cookie.value().to_string(),
        None => {
            return Redirect::to("/login").into_response();
        }
    };

    if form.vote != 1 && form.vote != -1 {
        return (
            StatusCode::BAD_REQUEST,
            "Invalidas.",
        ).into_response();
    }

    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(_) => {
            return StatusCode::INTERNAL_SERVER_ERROR
                .into_response();
        }
    };

    let deleted = sqlx::query(
        "DELETE FROM writeup_votes
        WHERE writeup_id = ?
        AND username = ?
        AND vote = ?"
    )
    .bind(form.writeup_id)
    .bind(&username)
    .bind(form.vote)
    .execute(&mut *tx)
    .await;

    match deleted {
        Ok(result) => {
            if result.rows_affected() == 0 {
                let result = sqlx::query(
                    "INSERT INTO writeup_votes (writeup_id, username, vote)
                    VALUES (?, ?, ?)
                    ON CONFLICT(writeup_id, username)
                    DO UPDATE SET vote = excluded.vote"
                )
                .bind(form.writeup_id)
                .bind(&username)
                .bind(form.vote)
                .execute(&mut *tx)
                .await;

                if result.is_err() {
                    return (
                        StatusCode::BAD_REQUEST,
                        "Failed to vote :)",
                    ).into_response();
                }
            }
        }
        Err(_) => {
            return StatusCode::INTERNAL_SERVER_ERROR
                .into_response();
        }
    }

    if tx.commit().await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR
            .into_response();
    }
    Redirect::to(&format!("/writeup/{}", form.writeup_id)).into_response()
}

#[derive(Deserialize)]
pub struct WriteupCommentForm {
    pub writeup_id: i64,
    pub content: String,
}

pub async fn create_writeup_comment(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<WriteupCommentForm>,
) -> axum::response::Response {
    let username = match jar.get("username") {
        Some(cookie) => cookie.value().to_string(),
        None => {
            return Redirect::to("/login").into_response();
        }
    };

    let trimmed = form.content.trim();
    if trimmed.is_empty() || trimmed.len() > 500 {
        return (
            StatusCode::BAD_REQUEST,
            "Ne benai ne jis per didelis",
        )
            .into_response();
    }

    let result = sqlx::query(
        "INSERT INTO writeup_comments (writeup_id, username, content) VALUES (?, ?, ?)"
    )
    .bind(form.writeup_id)
    .bind(&username)
    .bind(trimmed)
    .execute(&pool)
    .await;

    match result {
        Ok(_) => Redirect::to(&format!("/writeup/{}", form.writeup_id)).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Oops kazkas blogai su komentaru",
        )
            .into_response(),
    }
}