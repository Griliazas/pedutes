use crate::user::SessionUser;
use crate::writeup::WriteupFilterQuery;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{Html, IntoResponse, Redirect},
};
use axum_extra::extract::cookie::{Cookie, CookieJar};
use sqlx::SqlitePool;
use std::fs;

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

fn apply_tag_selection(mut html: String, current_tag: &str) -> String {
    let tags = ["all", "General", "Web", "Crypto", "Rev", "Pwn", "Forensics", "OSINT", "Misc"];
    for tag in tags {
        let placeholder = format!("{{{{SELECTED_{tag}}}}}");
        let value = if tag == current_tag { "selected" } else { "" };
        html = html.replace(&placeholder, value);
    }
    html
}

async fn render_page(
    file_path: &str,
    session: Option<&SessionUser>,
    pool: &SqlitePool,
) -> Html<String> {
    let html_content = fs::read_to_string(file_path)
        .unwrap_or_else(|_| "<h1>Page not found</h1>".to_string());

    let (user_html, auth_nav_html, csrf_token) = if let Some(s) = session {
        let safe_name = escape_html(&s.username);
        let admin_badge = if s.is_admin() {
            r#" <span class="admin-badge">ADMIN</span>"#
        } else {
            ""
        };

        let profile = fs::read_to_string("static/profile.html")
            .unwrap_or_default()
            .replace("{{AVATAR}}", &s.avatar.to_string())
            .replace("{{USERNAME}}", &format!("{safe_name}{admin_badge}"));

        let nav = format!(
            r#"<a href="/history">History</a>
               <a href="/settings">Settings</a>
               <form action="/logout" method="POST" class="logout-form">
                   <input type="hidden" name="csrf_token" value="{}">
                   <button type="submit" class="nav-btn">Log out</button>
               </form>"#,
            s.csrf_token
        );

        (profile, nav, s.csrf_token.as_str())
    } else {
        (
            String::new(),
            r#"<a href="/register">Register</a>
               <a href="/login">Log in</a>"#
                .to_string(),
            "",
        )
    };

    let leaderboard_html = crate::report::render_leaderboard(pool).await;
    let popular_posts_html = crate::leaderboard::render_popular_posts(pool).await;

    let rendered = html_content
        .replace("{{USER_SECTION}}", &user_html)
        .replace("{{AUTH_NAV}}", &auth_nav_html)
        .replace("{{CSRF_TOKEN}}", csrf_token)
        .replace("{{LEADERBOARD_SECTION}}", &leaderboard_html)
        .replace("{{POPULAR_POSTS_SECTION}}", &popular_posts_html);

    Html(rendered)
}

pub async fn index_handler(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    render_page("static/index.html", session.as_ref(), &pool).await
}

pub async fn about_page(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    render_page("static/about.html", session.as_ref(), &pool).await
}

pub async fn changelog_page(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    render_page("static/changelog.html", session.as_ref(), &pool).await
}   

pub async fn settings_page(jar: CookieJar, State(pool): State<SqlitePool>) -> axum::response::Response {
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };
    render_page("static/settings.html", Some(&session), &pool)
        .await
        .into_response()
}

pub async fn report_page(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    let report_html = crate::report::render_report_content(&pool).await;
    let mut page = render_page("static/report.html", session.as_ref(), &pool).await.0;
    page = page.replace("{{REPORT_CONTENT}}", &report_html);
    Html(page)
}

pub async fn recs_page(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    let posts_html = crate::posts::render_posts(&pool, session.as_ref()).await;
    let mut page = render_page("static/recs.html", session.as_ref(), &pool).await.0;
    page = page.replace("{{POSTS_SECTION}}", &posts_html);
    Html(page)
}

pub async fn edit_post_page(
    Path(id): Path<i64>,
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> axum::response::Response {
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    let Some((author, content, tag)) = crate::posts::get_post_by_id(&pool, id).await else {
        return (StatusCode::NOT_FOUND, "Recommendation not found.").into_response();
    };

    if !session.can_manage(&author) {
        return (StatusCode::FORBIDDEN, "You are not authorized to edit this post.")
            .into_response();
    }

    let mut page = render_page("static/edit_post.html", Some(&session), &pool).await.0;
    page = page
        .replace("{{POST_ID}}", &id.to_string())
        .replace("{{CONTENT}}", &escape_html(&content));
    page = apply_tag_selection(page, &tag);
    Html(page).into_response()
}

pub async fn writeups_page(
    Query(filter): Query<WriteupFilterQuery>,
    mut jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> impl IntoResponse {
    let session = crate::user::current_session(&jar, &pool).await;

    let q = filter.q.unwrap_or_default();
    let tag = match filter.tag.as_deref() {
        Some(t @ ("General" | "Web" | "Crypto" | "Rev" | "Pwn" | "Forensics" | "OSINT" | "Misc")) => t,
        _ => "all",
    };
    let min_score = filter
        .min_score
        .as_deref()
        .and_then(|s| s.trim().parse::<i64>().ok());

    // Preference cookie: remember sort order ('newest' or 'top') for 30 days
    let sort = if let Some(ref requested_sort) = filter.sort {
        let valid_sort = if requested_sort == "top" { "top" } else { "newest" };
        if let Ok(pref_cookie) = Cookie::parse(format!(
            "pref_sort={valid_sort}; Path=/; Max-Age=2592000; SameSite=Lax"
        )) {
            jar = jar.add(pref_cookie.into_owned());
        }
        valid_sort.to_string()
    } else {
        match jar.get("pref_sort").map(|c| c.value()) {
            Some("top") => "top".to_string(),
            _ => "newest".to_string(),
        }
    };

    let writeups_html = crate::writeup::render_writeups_filtered(
        &pool,
        session.as_ref(),
        &q,
        tag,
        min_score,
        &sort,
    )
    .await;

    let mut page = render_page("static/writeups.html", session.as_ref(), &pool).await.0;
    page = page
        .replace("{{WRITEUPS_SECTION}}", &writeups_html)
        .replace("{{SEARCH_Q}}", &escape_html(&q))
        .replace(
            "{{MIN_SCORE}}",
            &min_score.map(|n| n.to_string()).unwrap_or_default(),
        )
        .replace("{{SORT_NEWEST}}", if sort == "newest" { "selected" } else { "" })
        .replace("{{SORT_TOP}}", if sort == "top" { "selected" } else { "" });
    page = apply_tag_selection(page, tag);

    (jar, Html(page))
}

pub async fn new_writeup_page(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> axum::response::Response {
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };
    render_page("static/new_writeup.html", Some(&session), &pool)
        .await
        .into_response()
}

pub async fn edit_writeup_page(
    Path(id): Path<i64>,
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> axum::response::Response {
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    let Some((author, title, description, content, tag)) =
        crate::writeup::get_writeup_by_id(&pool, id).await
    else {
        return (StatusCode::NOT_FOUND, "Write-up not found.").into_response();
    };

    if !session.can_manage(&author) {
        return (
            StatusCode::FORBIDDEN,
            "You are not authorized to edit this write-up.",
        )
            .into_response();
    }

    let mut page = render_page("static/edit_writeup.html", Some(&session), &pool).await.0;
    page = page
        .replace("{{WRITEUP_ID}}", &id.to_string())
        .replace("{{TITLE}}", &escape_html(&title))
        .replace("{{DESCRIPTION}}", &escape_html(&description))
        .replace("{{CONTENT}}", &escape_html(&content));
    page = apply_tag_selection(page, &tag);
    Html(page).into_response()
}

pub async fn view_writeup_page(
    Path(id): Path<i64>,
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> axum::response::Response {
    let session = crate::user::current_session(&jar, &pool).await;
    match crate::writeup::render_single_writeup(&pool, id, session.as_ref()).await {
        Some(writeup_html) => {
            let mut page = render_page("static/view_writeup.html", session.as_ref(), &pool).await.0;
            page = page.replace("{{WRITEUP_CONTENT}}", &writeup_html);
            Html(page).into_response()
        }
        None => (StatusCode::NOT_FOUND, "Write-up not found.").into_response(),
    }
}

pub async fn history_page(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    let posts_html = if let Some(ref s) = session {
        crate::posts::render_user_posts(&pool, s).await
    } else {
        r#"<p class="empty-state">You must <a href="/login">log in</a> to view your post history.</p>"#.to_string()
    };
    let mut page = render_page("static/history.html", session.as_ref(), &pool).await.0;
    page = page.replace("{{POSTS_SECTION}}", &posts_html);
    Html(page)
}

pub async fn login_page() -> Html<String> {
    let html_content = fs::read_to_string("static/login.html")
        .unwrap_or_else(|_| "<h1>Page not found</h1>".to_string());
    Html(html_content)
}

pub async fn register_page() -> Html<String> {
    let html_content = fs::read_to_string("static/register.html")
        .unwrap_or_else(|_| "<h1>Page not found</h1>".to_string());
    Html(html_content)
}