// writeupu failas, cia visa writeup logika
//atleiskit kad realiai dauguma sito failo atitinka postunu bet techniskai 2 skirtingi dalykai tai jo...
use crate::user::{char_len, SessionUser};
use axum::{
    extract::{Form, Path, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use sqlx::SqlitePool;

// Pakeicia pavojingus simbolius!
// XSS apsauga bam bam bim bim bam bam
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

// forma naujam writeupui ir redagavimui
#[derive(Deserialize)]
pub struct WriteupForm {
    pub title: String,
    pub description: String,
    pub content: String,
    pub tag: String,
    // iki 3 nuotrauku (serverio sugeneruoti failu vardai is /upload)
    #[serde(default)]
    pub image1: Option<String>,
    #[serde(default)]
    pub image2: Option<String>,
    #[serde(default)]
    pub image3: Option<String>,
    pub csrf_token: Option<String>,
}

// surenka ir patikrina nuotrauku vardus: tik musu sugeneruoti, esantys diske, be pasikartojimu
fn collect_images(form: &WriteupForm) -> Result<Vec<String>, axum::response::Response> {
    let mut names: Vec<String> = Vec::new();

    for raw in [&form.image1, &form.image2, &form.image3].into_iter().flatten() {
        let name = raw.trim();
        if name.is_empty() || names.iter().any(|n| n == name) {
            continue;
        }
        let exists = std::path::Path::new(crate::uploads::UPLOAD_DIR).join(name).is_file();
        if !crate::uploads::valid_upload_name(name) || !exists {
            return Err((StatusCode::BAD_REQUEST, "Invalid image.").into_response());
        }
        names.push(name.to_string());
    }

    Ok(names)
}

// writeupo nuotraukos pagal ikelimo eile
pub async fn get_writeup_images(pool: &SqlitePool, writeup_id: i64) -> Vec<String> {
    sqlx::query_scalar("SELECT filename FROM writeup_images WHERE writeup_id = ? ORDER BY id ASC")
        .bind(writeup_id)
        .fetch_all(pool)
        .await
        .unwrap_or_default()
}

// forma kai reikia tik CSRF (pvz delete)
#[derive(Deserialize)]
pub struct CsrfOnlyForm {
    pub csrf_token: Option<String>,
}

// balsavimas
#[derive(Deserialize)]
pub struct WriteupVoteForm {
    pub writeup_id: i64,
    pub vote: i64,
    pub csrf_token: Option<String>,
}

// komentaro forma
#[derive(Deserialize)]
pub struct WriteupCommentForm {
    pub writeup_id: i64,
    pub content: String,
    pub csrf_token: Option<String>,
}

// paieskos ir filtru parametrai is URL 
#[derive(Deserialize)]
pub struct WriteupFilterQuery {
    pub q: Option<String>,
    pub tag: Option<String>,
    pub min_score: Option<String>,
    pub sort: Option<String>,
}

// randa writeupa pagal id
pub async fn get_writeup_by_id(
    pool: &SqlitePool,
    id: i64,
) -> Option<(String, String, String, String, String)> {
    sqlx::query_as(
        "SELECT username, title, description, content, COALESCE(tag, 'Misc')
         FROM writeups WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .unwrap_or(None)
}

// naujas writeupas
pub async fn create_writeup(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<WriteupForm>,
) -> axum::response::Response {
    // ar prisijunges?
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return (StatusCode::UNAUTHORIZED, "Please log in to create a write-up.").into_response();
    };

    // ar zetonelis geras
    if !crate::user::valid_csrf(&session.csrf_token, form.csrf_token.as_deref()) {
        return (StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response();
    }

    // timeoutinti negali rasyt (amelija)
    if let Some(denied) = crate::user::deny_if_timed_out(&session) {
        return denied;
    }

    // nukerpam tarpus is krastu
    let title = form.title.trim();
    let description = form.description.trim();
    let content = form.content.trim();

    // visi laukai privalomi
    if title.is_empty() || description.is_empty() || content.is_empty() {
        return (StatusCode::BAD_REQUEST, "Please fill in all fields.").into_response();
    }

    // limitai: pavadinimas 150, aprasymas 400, turinys 20000 as visdar pykstu kad buvo istrinta ne benai ne jis per didelis
    if char_len(title) > 150 || char_len(description) > 400 || char_len(content) > 20000 {
        return (
            StatusCode::BAD_REQUEST,
            "Write-up field exceeds maximum allowed length.",
        )
            .into_response();
    }

    // tagas tik is saraso
    let Some(tag) = valid_tag(&form.tag) else {
        return (StatusCode::BAD_REQUEST, "Invalid category tag.").into_response();
    };

    // nuotraukos (iki 3)
    let images = match collect_images(&form) {
        Ok(images) => images,
        Err(resp) => return resp,
    };

    // writeupas ir jo nuotraukos viena transakcija: arba viskas, arba nieko
    let saved: Result<(), sqlx::Error> = async {
        let mut tx = pool.begin().await?;

        let id = sqlx::query(
            "INSERT INTO writeups (username, title, description, content, tag) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&session.username)
        .bind(title)
        .bind(description)
        .bind(content)
        .bind(tag)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();

        for name in &images {
            sqlx::query("INSERT INTO writeup_images (writeup_id, filename) VALUES (?, ?)")
                .bind(id)
                .bind(name)
                .execute(&mut *tx)
                .await?;
        }

        tx.commit().await
    }
    .await;

    match saved {
        Ok(()) => Redirect::to("/writeups").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to save write-up.").into_response(),
    }
}

// writeupo redagavimas
pub async fn update_writeup(
    Path(id): Path<i64>,
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<WriteupForm>,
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

    // ieskom writeupo, jei nera tai 404
    let Some((author, _, _, _, _)) = get_writeup_by_id(&pool, id).await else {
        return (StatusCode::NOT_FOUND, "Write-up not found.").into_response();
    };

    // redaguoti gali autorius arba adminas
    if !session.can_manage(&author) {
        return (
            StatusCode::FORBIDDEN,
            "You are not authorized to edit this write-up.",
        )
            .into_response();
    }

    // tos pacios patikros kaip kuriant
    let title = form.title.trim();
    let description = form.description.trim();
    let content = form.content.trim();

    if title.is_empty() || description.is_empty() || content.is_empty() {
        return (StatusCode::BAD_REQUEST, "Please fill in all fields.").into_response();
    }

    if char_len(title) > 150 || char_len(description) > 400 || char_len(content) > 20000 {
        return (
            StatusCode::BAD_REQUEST,
            "Write-up field exceeds maximum allowed length.",
        )
            .into_response();
    }

    let Some(tag) = valid_tag(&form.tag) else {
        return (StatusCode::BAD_REQUEST, "Invalid category tag.").into_response();
    };

    // nuotraukos (iki 3)
    let images = match collect_images(&form) {
        Ok(images) => images,
        Err(resp) => return resp,
    };
    let old_images = get_writeup_images(&pool, id).await;

    // atnaujinam tekstus ir nuotrauku sarasa vienoje transakcijoje
    let result: Result<(), sqlx::Error> = async {
        let mut tx = pool.begin().await?;

        sqlx::query(
            "UPDATE writeups SET title = ?, description = ?, content = ?, tag = ? WHERE id = ?",
        )
        .bind(title)
        .bind(description)
        .bind(content)
        .bind(tag)
        .bind(id)
        .execute(&mut *tx)
        .await?;

        sqlx::query("DELETE FROM writeup_images WHERE writeup_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;

        for name in &images {
            sqlx::query("INSERT INTO writeup_images (writeup_id, filename) VALUES (?, ?)")
                .bind(id)
                .bind(name)
                .execute(&mut *tx)
                .await?;
        }

        tx.commit().await
    }
    .await;

    // po redagavimo griztam i tipa writeupa, ne i sarasa
    match result {
        Ok(()) => {
            // pasalintu nuotrauku failus triname is disko
            for name in old_images.iter().filter(|n| !images.contains(n)) {
                crate::uploads::remove_if_unreferenced(&pool, name).await;
            }
            Redirect::to(&format!("/writeup/{id}")).into_response()
        }
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update write-up.",
        )
            .into_response(),
    }
}

// writeupo trynimas
// timeout tikrinimo nera, tai timeoutintas gali istrinti sava writeupa
pub async fn delete_writeup(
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

    // ieskom writeupo
    let Some((author, _, _, _, _)) = get_writeup_by_id(&pool, id).await else {
        return (StatusCode::NOT_FOUND, "Write-up not found.").into_response();
    };

    // trinti gali autorius arba adminas
    if !session.can_manage(&author) {
        return (
            StatusCode::FORBIDDEN,
            "You are not authorized to delete this write-up.",
        )
            .into_response();
    }

    // nuotrauku vardus pasiimam pries trinant (DB irasai dingsta per CASCADE)
    let old_images = get_writeup_images(&pool, id).await;

    let result = sqlx::query("DELETE FROM writeups WHERE id = ?")
        .bind(id)
        .execute(&pool)
        .await;

    match result {
        Ok(_) => {
            for name in &old_images {
                crate::uploads::remove_if_unreferenced(&pool, name).await;
            }
            Redirect::to("/writeups").into_response()
        }
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete write-up.",
        )
            .into_response(),
    }
}

// edit ir delete mygtukai, rodomi tik autoriui arba adminui
fn render_owner_actions(id: i64, author: &str, session: Option<&SessionUser>) -> String {
    // sveciui nieko
    let Some(s) = session else {
        return String::new();
    };
    // ne tavo writeupas ir ne adminas, tai nieko nebus
    if !s.can_manage(author) {
        return String::new();
    }

    // delete su patvirtinimu
    format!(
        r#"<div class="owner-actions">
            <a href="/writeup/{id}/edit" class="btn">Edit</a>
            <details class="delete-confirm">
                <summary class="btn btn-danger">Delete</summary>
                <div class="delete-confirm-box">
                    <span>Delete this write-up?</span>
                    <form action="/writeup/{id}/delete" method="POST" class="inline-form">
                        <input type="hidden" name="csrf_token" value="{}">
                        <button type="submit" class="btn btn-danger">Confirm</button>
                    </form>
                </div>
            </details>
        </div>"#,
        s.csrf_token
    )
}

// writeupu sarasas writeups.html puslapiui
pub async fn render_writeups_filtered(
    pool: &SqlitePool,
    session: Option<&SessionUser>,
    query: &str,
    tag_filter: &str,
    min_score: Option<i64>,
    sort: &str,
) -> String {
    // sveciui username nera, o csrf tuscias
    let username = session.map(|s| s.username.as_str());
    let csrf_token = session.map(|s| s.csrf_token.as_str()).unwrap_or("");

    // paieska
    let q_trimmed = query.trim();
    let q_like = format!("%{q_trimmed}%");
    // tuscias tagas = visi, o sortas tik top arba newest
    let tag_val = if tag_filter.is_empty() { "all" } else { tag_filter };
    let sort_val = if sort == "top" { "top" } else { "newest" };

    // writeupai + avataras + balsu suma + ar balsuota
    // visi filtrai viena uzklausa, viskas per bind tai SQL injection nera
    // paieska pavadinime, aprasyme ir autoriaus varde
    // jei sort = top tai pagal balus, o lygiosios ir newest pagal id
    let writeups: Vec<(i64, String, String, String, String, i64, i64, i64)> = sqlx::query_as(
        "SELECT writeups.id, writeups.username, writeups.title, writeups.description,
                COALESCE(writeups.tag, 'Misc'), COALESCE(users.avatar, 1),
                COALESCE((SELECT SUM(vote) FROM writeup_votes
                    WHERE writeup_votes.writeup_id = writeups.id), 0) AS score,
                COALESCE((SELECT vote FROM writeup_votes
                    WHERE writeup_votes.writeup_id = writeups.id
                    AND writeup_votes.username = ?), 0) AS user_vote
         FROM writeups
         LEFT JOIN users ON writeups.username = users.username
         WHERE (? = '' OR writeups.title LIKE ? OR writeups.description LIKE ? OR writeups.username LIKE ?)
           AND (? = 'all' OR writeups.tag = ?)
           AND (? IS NULL OR COALESCE((SELECT SUM(vote) FROM writeup_votes WHERE writeup_votes.writeup_id = writeups.id), 0) >= ?)
         ORDER BY
            CASE WHEN ? = 'top' THEN score END DESC,
            writeups.id DESC",
    )
    .bind(username)
    .bind(q_trimmed)
    .bind(&q_like)
    .bind(&q_like)
    .bind(&q_like)
    .bind(tag_val)
    .bind(tag_val)
    .bind(min_score)
    .bind(min_score)
    .bind(sort_val)
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    let mut html = String::new();
    for (id, author, title, description, tag, avatar, score, user_vote) in writeups {
        let avatar_src = format!("/res/avatars/pic{}.png", avatar);
        let safe_tag = escape_html(&tag);

        // pazymim mygtuka
        let upvote_class = if user_vote == 1 { "active" } else { "" };
        let downvote_class = if user_vote == -1 { "active" } else { "" };

        // skaiciaus spalva pagal mano balsa
        let score_class = match user_vote {
            1 => "positive",
            -1 => "negative",
            _ => "",
        };

        // edit/delete mygtukai (jei tavo)
        let owner_actions_html = render_owner_actions(id, &author, session);

        // vienas writeupas sarase
        // autorius, pavadinimas, tagas, aprasymas, balsai, read more
        // viskas kas is vartotojo apsaugota nuo XSS, pilno turinio cia nera
        html.push_str(&format!(
            r#"<section class="post-box">
                <div class="post-user">
                    <img src="{}" alt="avatar" class="post-avatar">
                    <span>@{}</span>
                    {owner_actions_html}
                </div>

                <div class="writeup-header-row">
                    <h2 class="writeup-title">{}</h2>
                    <span class="post-tag {}">{}</span>
                </div>

                <p class="post-content writeup-description">{}</p>

                <div class="post-actions writeup-actions">
                    <form action="/writeup/vote" method="POST" class="post-votes">
                        <input type="hidden" name="csrf_token" value="{csrf_token}">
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

    // jei nieko nerado, rodom zinute
    if html.is_empty() {
        html = r#"<p class="empty-state">No write-ups match your search criteria.</p>"#.to_string();
    }

    html
}

// vienas writeupas su pilnu turiniu, balsais ir komentarais
// None jei tokio nera
pub async fn render_single_writeup(
    pool: &SqlitePool,
    writeup_id: i64,
    session: Option<&SessionUser>,
) -> Option<String> {
    // sveciui username nera, o csrf tuscias
    let username = session.map(|s| s.username.as_str());
    let csrf_token = session.map(|s| s.csrf_token.as_str()).unwrap_or("");

    // writeupas + avataras + balsu suma + ar as jau balsavau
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
         WHERE writeups.id = ?",
    )
    .bind(username)
    .bind(writeup_id)
    .fetch_optional(pool)
    .await
    .unwrap_or(None);

    // ? grazina None jei nerado
    let (author, title, description, content, tag, avatar, id, score, user_vote) = row?;

    let avatar_src = format!("/res/avatars/pic{}.png", avatar);
    let safe_tag = escape_html(&tag);
    // turinys apsaugotas nuo XSS
    let safe_content = escape_html(&content);

    // nuotraukos rodomos po tekstu
    let mut images_html = String::new();
    for (i, name) in get_writeup_images(pool, id).await.iter().enumerate() {
        images_html.push_str(&format!(
            r#"<figure class="writeup-image-item">
                <a href="/uploads/{name}"><img src="/uploads/{name}" alt="Attachment {}" loading="lazy"></a>
            </figure>"#,
            i + 1
        ));
    }
    if !images_html.is_empty() {
        images_html = format!(r#"<div class="writeup-images">{images_html}</div>"#);
    }

    // pazymim mygtuka
    let upvote_class = if user_vote == 1 { "active" } else { "" };
    let downvote_class = if user_vote == -1 { "active" } else { "" };

    // skaiciaus spalva pagal mano balsa
    let score_class = match user_vote {
        1 => "positive",
        -1 => "negative",
        _ => "",
    };

    // komentarai siam writeupui, seniausi virsuje kaip per minde.lol musu dieva
    let comments: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT writeup_comments.username, writeup_comments.content, COALESCE(users.avatar, 1)
         FROM writeup_comments
         LEFT JOIN users ON writeup_comments.username = users.username
         WHERE writeup_comments.writeup_id = ?
         ORDER BY writeup_comments.id ASC",
    )
    .bind(writeup_id)
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    // komentaru skaicius ir html, autorius ir turinys apsaugoti nuo XSS
    let comment_count = comments.len();
    let mut comments_html = String::new();
    for (c_author, c_content, c_avatar) in comments {
        comments_html.push_str(&format!(
            r#"<div class="comment-item">
                <img src="/res/avatars/pic{}.png" alt="avatar" class="comment-avatar">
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

    // komentaro forma tik prisijungusiem, sveciui nuoroda i login
    let comment_form_html = if session.is_some() {
        format!(
            r#"<form action="/writeup/comment" method="POST" class="comment-form">
                <input type="hidden" name="csrf_token" value="{csrf_token}">
                <input type="hidden" name="writeup_id" value="{id}">
                <input type="text" name="content" placeholder="Add a comment..." maxlength="500" required>
                <button type="submit">Comment</button>
            </form>"#
        )
    } else {
        r#"<p class="comment-login-prompt"><a href="/login">Login</a> to comment</p>"#.to_string()
    };

    // edit/delete mygtukai
    let owner_actions_html = render_owner_actions(id, &author, session);

    // visas writeupas
    Some(format!(
        r#"<article class="post-box writeup-full">
            <div class="post-user">
                <img src="{}" alt="avatar" class="post-avatar">
                <span>@{}</span>
                <span class="post-tag {}">{}</span>
                {owner_actions_html}
            </div>
            <h1 class="writeup-full-title">{}</h1>
            <p class="writeup-full-desc">{}</p>
            <hr class="writeup-divider">
            <div class="writeup-body">{}</div>
            {images_html}

            <div class="post-actions">
                <form action="/writeup/vote" method="POST" class="post-votes">
                    <input type="hidden" name="csrf_token" value="{csrf_token}">
                    <input type="hidden" name="writeup_id" value="{id}">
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

            <div class="writeup-footer writeup-footer-spaced">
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

// balsavimas up/down
pub async fn vote_writeup(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<WriteupVoteForm>,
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

    // tik +1 arba -1 tas pats kaip postuose pagaunat esme
    if form.vote != 1 && form.vote != -1 {
        return (StatusCode::BAD_REQUEST, "Invalid vote.").into_response();
    }

    //arba abu arba nei vieno
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    // jei spaudzia tuo pati balsa antra karta, jis nuimamas
    let deleted = sqlx::query(
        "DELETE FROM writeup_votes WHERE writeup_id = ? AND username = ? AND vote = ?",
    )
    .bind(form.writeup_id)
    .bind(&session.username)
    .bind(form.vote)
    .execute(&mut *tx)
    .await;

    match deleted {
        Ok(result) => {
            // nieko neistrinta = tokio balso nebuvo, tai idedam nauja arba pakeiciam sena
            if result.rows_affected() == 0 {
                let result = sqlx::query(
                    "INSERT INTO writeup_votes (writeup_id, username, vote)
                     VALUES (?, ?, ?)
                     ON CONFLICT(writeup_id, username)
                     DO UPDATE SET vote = excluded.vote",
                )
                .bind(form.writeup_id)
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

    // griztam i ta pati writeupa
    Redirect::to(&format!("/writeup/{}", form.writeup_id)).into_response()
}

// komentaro rasymas po writeupu
pub async fn create_writeup_comment(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<WriteupCommentForm>,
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

    // komentaras 1-500 simboliu
    let trimmed = form.content.trim();
    if trimmed.is_empty() || char_len(trimmed) > 500 {
        return (
            StatusCode::BAD_REQUEST,
            "Comment must be between 1 and 500 characters.",
        )
            .into_response();
    }

    // spam apsauga: 1 komentaras per 15s (tas pats skaitiklis kaip recs komentarams)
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
        "INSERT INTO writeup_comments (writeup_id, username, content) VALUES (?, ?, ?)",
    )
    .bind(form.writeup_id)
    .bind(&session.username)
    .bind(trimmed)
    .execute(&pool)
    .await;

    // griztam i ta pati writeupa
    match result {
        Ok(_) => Redirect::to(&format!("/writeup/{}", form.writeup_id)).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to save comment.").into_response(),
    }
}