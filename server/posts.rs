// postu failas, cia visa recs logika, nedejau writeups nu nes jie biski kitokie kad ir panasus
use crate::user::{char_len, SessionUser};
use axum::{
    extract::{Form, Path, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use sqlx::SqlitePool;
use std::collections::HashMap;

// forma naujam postui ir redagavimui
#[derive(Deserialize)]
pub struct PostForm {
    pub content: String,
    pub tag: String,
    pub csrf_token: Option<String>,
}

// forma kai reikia tik CSRF (pvz delete)
#[derive(Deserialize)]
pub struct CsrfOnlyForm {
    pub csrf_token: Option<String>,
}

// balsavimas
#[derive(Deserialize)]
pub struct VoteForm {
    pub post_id: i64,
    pub vote: i64,
    pub csrf_token: Option<String>,
}

// komentaro forma
#[derive(Deserialize)]
pub struct CommentForm {
    pub post_id: i64,
    pub content: String,
    pub csrf_token: Option<String>,
}

// Pakeicia pavojingus simbolius!
// XSS apsauga bim bim bam bam
fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
        .replace('{', "&#123;")
        .replace('}', "&#125;")
}

// tagas tik is saraso
fn valid_tag(tag: &str) -> Option<&'static str> {
    match tag {
        "General" => Some("General"),
        "Web" => Some("Web"),
        "Crypto" => Some("Crypto"),
        "Rev" => Some("Rev"),
        "Pwn" => Some("Pwn"),
        "Forensics" => Some("Forensics"),
        "OSINT" => Some("OSINT"),
        "Misc" => Some("Misc"),
        _ => None,
    }
}

// randa posta pagal id: autorius, turinys, tagas (jei tago nera tai Misc)
pub async fn get_post_by_id(pool: &SqlitePool, id: i64) -> Option<(String, String, String)> {
    sqlx::query_as("SELECT username, content, COALESCE(tag, 'Misc') FROM posts WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .unwrap_or(None)
}

// naujas postas
pub async fn create_post(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<PostForm>,
) -> axum::response::Response {
    // ar prisijunges?
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "Log in to post.").into_response();
    };

    // ar zetonelis geras
    if !crate::user::valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // timeoutinti negali postint (amelija sedi kampe)
    if let Some(denied) = crate::user::deny_if_timed_out(&session) {
        return denied;
    }

    // turinys 1-1000 simboliu
    let trimmed = form.content.trim();
    if trimmed.is_empty() || char_len(trimmed) > 1000 {
        return (
            StatusCode::BAD_REQUEST,
            "Post content must be between 1 and 1000 characters.",
        )
            .into_response();
    }

    // tagas tik is saraso
    let Some(tag) = valid_tag(&form.tag) else {
        return (StatusCode::BAD_REQUEST, "Invalid category tag.").into_response();
    };

    // spam apsauga: 1 postas per minute
    if let Err(wait) = crate::ratelimit::check_cooldown(
        "post",
        &session.username,
        crate::ratelimit::POST_COOLDOWN,
    ) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            format!("Slow down! You can post again in {wait}s."),
        )
            .into_response();
    }

    // irasom i db
    let result = sqlx::query("INSERT INTO posts (username, content, tag) VALUES (?, ?, ?)")
        .bind(&session.username)
        .bind(trimmed)
        .bind(tag)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => Redirect::to("/recs").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to save post.").into_response(),
    }
}

// posto redagavimas
pub async fn update_post(
    Path(id): Path<i64>,
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<PostForm>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    // CSRF
    if !crate::user::valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // timeout tikrinam ir cia
    if let Some(denied) = crate::user::deny_if_timed_out(&session) {
        return denied;
    }

    // ieskom posto, jei nera tai 404
    let Some((author, _, _)) = get_post_by_id(&pool, id).await else {
        return (StatusCode::NOT_FOUND, "Recommendation not found.").into_response();
    };

    // redaguoti gali autorius arba adminas
    if !session.can_manage(&author) {
        return (StatusCode::FORBIDDEN, "You are not authorized to edit this post.")
            .into_response();
    }

    // tos pacios patikros kaip kuriant
    let trimmed = form.content.trim();
    if trimmed.is_empty() || char_len(trimmed) > 1000 {
        return (
            StatusCode::BAD_REQUEST,
            "Post content must be between 1 and 1000 characters.",
        )
            .into_response();
    }

    let Some(tag) = valid_tag(&form.tag) else {
        return (StatusCode::BAD_REQUEST, "Invalid category tag.").into_response();
    };

    // atnaujinam
    let result = sqlx::query("UPDATE posts SET content = ?, tag = ? WHERE id = ?")
        .bind(trimmed)
        .bind(tag)
        .bind(id)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => Redirect::to("/recs").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to update post.").into_response(),
    }
}

// posto trynimas
// timeout tikrinimo nera tai timeoutintas gali istrinti sava posta deja
pub async fn delete_post(
    Path(id): Path<i64>,
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<CsrfOnlyForm>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    // CSRF
    if !crate::user::valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // ieskom posto
    let Some((author, _, _)) = get_post_by_id(&pool, id).await else {
        return (StatusCode::NOT_FOUND, "Recommendation not found.").into_response();
    };

    // trinti gali autorius arba adminas
    if !session.can_manage(&author) {
        return (
            StatusCode::FORBIDDEN,
            "You are not authorized to delete this post.",
        )
            .into_response();
    }

    let result = sqlx::query("DELETE FROM posts WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => Redirect::to("/recs").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete post.").into_response(),
    }
}

// balsavimas up/down reddit moment
//kind stranger thank you for the gold
pub async fn vote_post(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<VoteForm>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    // CSRF
    if !crate::user::valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // timeoutintas negali balsuoti
    if let Some(denied) = crate::user::deny_if_timed_out(&session) {
        return denied;
    }

    //+1 arba -1 :P man rodos aisku kodel
    if form.vote != 1 && form.vote != -1 {
        return (StatusCode::BAD_REQUEST, "Invalid vote.").into_response();
    }

    //arba abu arba nei vieno
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    // jei spaudzia tuo pati balsa antra karta, jis nuimamas kaip reddite
    let deleted = sqlx::query(
        "DELETE FROM votes WHERE post_id = ? AND username = ? AND vote = ?",
    )
    .bind(form.post_id)
    .bind(&session.username)
    .bind(form.vote)
    .execute(&mut *tx)
    .await;

    match deleted {
        Ok(result) => {
            // nieko neistrinta = tokio balso nebuvo, tai idedam nauja arba pakeiciam sena
            if result.rows_affected() == 0 {
                let result = sqlx::query(
                    "INSERT INTO votes (post_id, username, vote)
                     VALUES (?, ?, ?)
                     ON CONFLICT(post_id, username)
                     DO UPDATE SET vote = excluded.vote",
                )
                .bind(form.post_id)
                .bind(&session.username)
                .bind(form.vote)
                .execute(&mut *tx)
                .await;

                if result.is_err() {
                    return (StatusCode::BAD_REQUEST, "Failed to vote.").into_response();
                }
            }
        }
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }

    // patvirtinam viska
    if tx.commit().await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    Redirect::to("/recs").into_response()
}

// komentaro rasymas
pub async fn create_comment(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<CommentForm>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    // CSRF
    if !crate::user::valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // timeoutintas negali komentuoti
    if let Some(denied) = crate::user::deny_if_timed_out(&session) {
        return denied;
    }

    // komentaras 1-500 chars
    let trimmed = form.content.trim();
    if trimmed.is_empty() || char_len(trimmed) > 500 {
        return (
            StatusCode::BAD_REQUEST,
            "Comment must be between 1 and 500 characters.",
        )
            .into_response();
    }

    // spam apsauga: 1 komentaras per 15s
    if let Err(wait) = crate::ratelimit::check_cooldown(
        "comment",
        &session.username,
        crate::ratelimit::COMMENT_COOLDOWN,
    ) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            format!("Slow down! You can comment again in {wait}s."),
        )
            .into_response();
    }

    let result = sqlx::query(
        "INSERT INTO comments (post_id, username, content) VALUES (?, ?, ?)",
    )
    .bind(form.post_id)
    .bind(&session.username)
    .bind(trimmed)
    .execute(&pool)
    .await;

    match result {
        Ok(_) => Redirect::to("/recs").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to save comment.").into_response(),
    }
}

// edit ir delete mygtukai, rodomi tik autoriui arba adminui
fn render_owner_actions(id: i64, author: &str, session: Option<&SessionUser>) -> String {
    // sveciui nieko
    let Some(s) = session else {
        return String::new();
    };
    // ne tavo postas ir ne adminas, tai nieko negausi >:(
    if !s.can_manage(author) {
        return String::new();
    }

    // delete su patvirtinimu, kad netyciom nenuspaustu
    format!(
        r#"<div class="owner-actions">
            <a href="/post/{id}/edit" class="btn">Edit</a>
            <details class="delete-confirm">
                <summary class="btn btn-danger">Delete</summary>
                <div class="delete-confirm-box">
                    <span>Delete this post?</span>
                    <form action="/post/{id}/delete" method="POST" class="inline-form">
                        <input type="hidden" name="csrf_token" value="{}">
                        <button type="submit" class="btn btn-danger">Confirm</button>
                    </form>
                </div>
            </details>
        </div>"#,
        s.csrf_token
    )
}

// visi postai /recs puslapiui su balsais ir komentarais
pub async fn render_posts(pool: &SqlitePool, session: Option<&SessionUser>) -> String {
    // guest username nera, o csrf tuscias
    let username = session.map(|s| s.username.as_str());
    let csrf_token = session.map(|s| s.csrf_token.as_str()).unwrap_or("");

    // postai + avataras + balsu suma + ar balsavo current user (1, -1 arba 0)
    // naujausi virsuje
    let posts: Vec<(String, String, String, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT posts.username, posts.content, COALESCE(posts.tag, 'Misc'), COALESCE(users.avatar, 1),
         posts.id,
         COALESCE((SELECT SUM(vote) FROM votes WHERE votes.post_id = posts.id), 0),
         COALESCE((SELECT vote FROM votes WHERE votes.post_id = posts.id AND votes.username = ?), 0)
         FROM posts
         LEFT JOIN users ON posts.username = users.username
         ORDER BY posts.id DESC",
    )
    .bind(username)
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    // visi komentarai viena uzklausa, ne po viena kiekvienam postui
    let all_comments: Vec<(i64, String, String, i64)> = sqlx::query_as(
        "SELECT comments.post_id, comments.username, comments.content, COALESCE(users.avatar, 1)
         FROM comments
         LEFT JOIN users ON comments.username = users.username
         ORDER BY comments.id ASC",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    // sugrupuojam komentarus pagal posta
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

        // pazymim mygtuka kuri nuspaudem :p
        let upvote_class = if user_vote == 1 { "active" } else { "" };
        let downvote_class = if user_vote == -1 { "active" } else { "" };

        // skaiciaus spalva pagal mano bals
        let score_class = match user_vote {
            1 => "positive",
            -1 => "negative",
            _ => "",
        };

        // komentaru html ir ju skaicius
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

        // komentaro forma tik prisijungusiem, sveciui nuoroda i login
        let comment_form_html = if session.is_some() {
            format!(
                r#"<form action="/comment" method="POST" class="comment-form">
                    <input type="hidden" name="csrf_token" value="{csrf_token}">
                    <input type="hidden" name="post_id" value="{id}">
                    <input type="text" name="content" placeholder="Add a comment..." maxlength="500" required>
                    <button type="submit">Comment</button>
                </form>"#
            )
        } else {
            r#"<p class="comment-login-prompt"><a href="/login">Login</a> to comment</p>"#.to_string()
        };

        // edit/delete (jei tavo post)
        let owner_actions_html = render_owner_actions(id, &author, session);

        // post thing
        //autorius, tagas, turinys, balsai, komentarai
        posts_html.push_str(&format!(
            r#"<section class="post-box" id="post-{id}">
                <div class="post-user">
                    <img src="{}" alt="avatar" class="post-avatar">
                    <span>@{}</span>
                    <span class="post-tag {}">{}</span>
                    {owner_actions_html}
                </div>
                <p class="post-content">{}</p>

                <div class="post-actions">
                    <form action="/vote" method="POST" class="post-votes">
                        <input type="hidden" name="csrf_token" value="{csrf_token}">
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

// history puslapiui (be balsu ir komentaru)
pub async fn render_user_posts(pool: &SqlitePool, session: &SessionUser) -> String {
    let posts: Vec<(i64, String, String, String, i64)> = sqlx::query_as(
        "SELECT posts.id, posts.username, posts.content, COALESCE(posts.tag, 'Misc'), COALESCE(users.avatar, 1)
         FROM posts
         LEFT JOIN users ON posts.username = users.username
         WHERE posts.username = ?
         ORDER BY posts.id DESC",
    )
    .bind(&session.username)
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    let mut posts_html = String::new();
    for (id, author, content, tag, avatar) in posts {
        let avatar_src = format!("/res/avatars/pic{}.png", avatar);
        let safe_tag = escape_html(&tag);
        let owner_actions_html = render_owner_actions(id, &author, Some(session));

        // supaprastintas postas, tik autorius, tagas ir turinys
        posts_html.push_str(&format!(
            r#"<section class="post-box">
                <div class="post-user">
                    <img src="{}" alt="avatar" class="post-avatar">
                    <span>@{}</span>
                    <span class="post-tag {}">{}</span>
                    {owner_actions_html}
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

    // jei nieko nera, rodom zinute
    if posts_html.is_empty() {
        posts_html = "<p class=\"empty-state\">You haven't posted anything.</p>".to_string();
    }

    posts_html
}