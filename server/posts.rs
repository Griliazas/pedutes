use axum::{
    extract::{Form, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use sqlx::SqlitePool;
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct PostForm {
    pub content: String,
    pub tag: String,
}

#[derive(Deserialize)]
pub struct VoteForm {
    pub post_id: i64,
    pub vote: i64,
}

//as parasysiu komentartus kita komita
fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub async fn create_post(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<PostForm>,
) -> axum::response::Response {
    let username = match jar.get("username") {
        Some(cookie) => cookie.value().to_string(),
        None => {
            return (
                StatusCode::UNAUTHORIZED,
                "Log in to post.",
            ).into_response();
        }
    };

    let trimmed = form.content.trim();
    if trimmed.len() > 1000 {
        return (
            StatusCode::BAD_REQUEST,
            "Post cannot exceed 1000 characters.",
        ).into_response();
    }
    else if trimmed.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            "Post content cannot be empty.",
        ).into_response();
    }

    let tag = match form.tag.as_str() {
        "General" | "Web" | "Crypto" | "Rev" | "Pwn" | "Forensics" | "OSINT" | "Misc" => form.tag.as_str(),
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                "Invalid category tag",
            ).into_response();
        }
    };

    let result = sqlx::query("INSERT INTO posts (username, content, tag) VALUES (?, ?, ?)")
        .bind(&username)
        .bind(trimmed)
        .bind(tag)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => Redirect::to("/recs").into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save post.",
        ).into_response(),
    }
}

pub async fn vote_post(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<VoteForm>,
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
            "Invalid.",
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
        "DELETE FROM votes
        WHERE post_id = ?
        AND username = ?
        AND vote = ?"
    )
    .bind(form.post_id)
    .bind(&username)
    .bind(form.vote)
    .execute(&mut *tx)
    .await;

    match deleted {
        Ok(result) => {
            if result.rows_affected() == 0 {
                let result = sqlx::query(
                    "INSERT INTO votes (post_id, username, vote)
                    VALUES (?, ?, ?)
                    ON CONFLICT(post_id, username)
                    DO UPDATE SET vote = excluded.vote"
                )
                .bind(form.post_id)
                .bind(&username)
                .bind(form.vote)
                .execute(&mut *tx)
                .await;

                if result.is_err() {
                    return (
                        StatusCode::BAD_REQUEST,
                        "Failed to vote",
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
    Redirect::to("/recs").into_response()
}

#[derive(Deserialize)]
pub struct CommentForm {
    pub post_id: i64,
    pub content: String,
}

pub async fn create_comment(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<CommentForm>,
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
        "INSERT INTO comments (post_id, username, content) VALUES (?, ?, ?)"
    )
    .bind(form.post_id)
    .bind(&username)
    .bind(trimmed)
    .execute(&pool)
    .await;

    match result {
        Ok(_) => Redirect::to("/recs").into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Oops kazkas blogai su komentaru",
        )
            .into_response(),
    }
}

pub async fn render_posts(pool: &SqlitePool, username: Option<&str>) -> String {
    let posts: Vec<(String, String, String, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT posts.username, posts.content, COALESCE(posts.tag, 'Misc'), COALESCE(users.avatar, 1),
        posts.id,
        COALESCE((SELECT SUM(vote) FROM votes
            WHERE votes.post_id = posts.id), 0),
        COALESCE((SELECT vote FROM votes
            WHERE votes.post_id = posts.id
            AND votes.username = ?), 0)
        FROM posts 
        LEFT JOIN users ON posts.username = users.username 
        ORDER BY posts.id DESC"
    )
    .bind(username)
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    // paemam VISUS komentarus uh jo
    let all_comments: Vec<(i64, String, String, i64)> = sqlx::query_as(
        "SELECT comments.post_id, comments.username, comments.content, COALESCE(users.avatar, 1)
         FROM comments
         LEFT JOIN users ON comments.username = users.username
         ORDER BY comments.id ASC"
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    // grupuojam komentarus
    let mut comments_by_post: HashMap<i64, Vec<(String, String, i64)>> = HashMap::new();
    for (post_id, c_author, c_content, c_avatar) in all_comments {
        comments_by_post
            .entry(post_id)
            .or_default()
            .push((c_author, c_content, c_avatar));
    }

    let mut posts_html = String::new();
    for (author, content, tag, avatar, id, score, user_vote) in posts {
        let avatar_src = format!("/res/avatars/pic{}.png", avatar);
        let safe_tag = escape_html(&tag);
        let upvote_class = if user_vote == 1 { "active" } else { "" };
        let downvote_class = if user_vote == -1 { "active" } else { "" };
        
        let score_class = match user_vote {
            1 => "positive",
            -1 => "negative",
            _ => "",
        };

        // html komentarams
        let mut comments_html = String::new();
        let comment_count = if let Some(post_comments) = comments_by_post.get(&id) {
            for (c_author, c_content, c_avatar) in post_comments {
                comments_html.push_str(&format!(
                    r#"<div class="comment-item">
                        <img src="/res/avatars/pic{}.png" alt="avatar" class="comment-avatar">
                        <div class="comment-body">
                            <span class="comment-author">@{}</span>
                            <p class="comment-text">{}</p>
                        </div>
                    </div>"#,
                    c_avatar,
                    escape_html(c_author),
                    escape_html(c_content)
                ));
            }
            post_comments.len()
        } else {
            0
        };

        // leidzia komentuot jei prisijunges :p
        let comment_form_html = if username.is_some() {
            format!(
                r#"<form action="/comment" method="POST" class="comment-form">
                    <input type="hidden" name="post_id" value="{id}">
                    <input type="text" name="content" placeholder="Add to the discussion moid" maxlength="500" required>
                    <button type="submit">Comment</button>
                </form>"#
            )
        } else {
            r#"<p class="comment-login-prompt"><a href="/login">Login</a> to comment</p>"#.to_string()
        };

        posts_html.push_str(&format!(
            r#"<section class="post-box">
                <div class="post-user">
                    <img src="{}" alt="avatar" class="post-avatar">
                    <span>@{}</span>
                    <span class="post-tag {}">{}</span>
                </div>
                <p class="post-content">{}</p>

                <div class="post-actions">
                    <form action="/vote" method="POST" class="post-votes">
                        <input type="hidden" name="post_id" value="{id}">
                        <button type="submit" name="vote" value="1"
                            class="vote-btn upvote {upvote_class}"
                            aria-label="Upvote">
                            <i class="bxf bx-arrow-big-up" aria-hidden="true"></i>
                        </button>
                        
                        <span class="vote-score {score_class}">{score}</span>

                        <button type="submit" name="vote" value="-1"
                            class="vote-btn downvote {downvote_class}"
                            aria-label="Downvote">
                            <i class="bxf bx-arrow-big-down" aria-hidden="true"></i>
                        </button>
                    </form>

                    <details class="comments-details">
                        <summary class="comments-toggle">
                            <i class="bxf bx-message" aria-hidden="true"></i> {comment_count}
                        </summary>
                        <div class="comments-section">
                            <div class="comments-list">
                                {comments_html}
                            </div>
                            {comment_form_html}
                        </div>
                    </details>
                </div>
            </section>"#,
            avatar_src,
            escape_html(&author),
            safe_tag,
            safe_tag,
            escape_html(&content)
        ));
    }

    posts_html
}

pub async fn render_user_posts(pool: &SqlitePool, username: &str) -> String {
    let posts: Vec<(String, String, String, i64)> = sqlx::query_as(
        "SELECT posts.username, posts.content, COALESCE(posts.tag, 'tag1'), COALESCE(users.avatar, 1)
         FROM posts
         LEFT JOIN users ON posts.username = users.username
         WHERE posts.username = ?
         ORDER BY posts.id DESC"
    )
    .bind(username)
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    let mut posts_html = String::new();
    for (author, content, tag, avatar) in posts {
        let avatar_src = format!("/res/avatars/pic{}.png", avatar);
        let safe_tag = escape_html(&tag);

        posts_html.push_str(&format!(
            r#"<section class="post-box">
                <div class="post-user">
                    <img src="{}" alt="avatar" class="post-avatar">
                    <span>@{}</span>
                    <span class="post-tag {}">{}</span>
                </div>
                <p class="post-content">{}</p>
            </section>"#,
            avatar_src,
            escape_html(&author),
            safe_tag,
            safe_tag,
            escape_html(&content)
        ));
    }

    if posts_html.is_empty() {
        posts_html = "<p>You haven't posted anything.</p>".to_string();
    }
    
    posts_html
}