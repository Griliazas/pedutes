//visa page loadinimo logika
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{Html, IntoResponse, Redirect},
};
use axum_extra::extract::cookie::CookieJar;
use sqlx::SqlitePool;
use std::fs;

//cookieszz.. mnjhjhgggggggguhhh

async fn render_page(
    file_path: &str,
    jar: &CookieJar,
    pool: &SqlitePool,
) -> Html<String> {
    let html_content = fs::read_to_string(file_path)
        .unwrap_or_else(|_| "<h1>Page not found</h1>".to_string());

    let mut is_authenticated = false;

    let user_html = if let Some(cookie) = jar.get("username") {
        let safe_name = cookie
            .value()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;");

        let avatar: Option<i64> = sqlx::query_scalar(
            "SELECT avatar FROM users WHERE username = ?"
        )
        .bind(cookie.value())
        .fetch_optional(pool)
        .await
        .unwrap_or(None);

        if let Some(avatar) = avatar {
            is_authenticated = true;
            fs::read_to_string("static/profile.html")
                .unwrap_or_default()
                .replace("{{AVATAR}}", &avatar.to_string())
                .replace("{{USERNAME}}", &safe_name)
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let auth_nav_html = if is_authenticated {
        r#"<a href="/history">History</a>
           <form action="/logout" method="POST" class="logout-form">
               <button type="submit" class="nav-btn">Log out</button>
           </form>"#
    } else {
        r#"<a href="/register">Register</a>
           <a href="/login">Log in</a>"#
    };

    let rendered = html_content
        .replace("{{USER_SECTION}}", &user_html)
        .replace("{{AUTH_NAV}}", auth_nav_html);

    Html(rendered)
}

pub async fn index_handler(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> Html<String> {
    render_page("static/index.html", &jar, &pool).await
}

pub async fn about_page(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> Html<String> {
    render_page("static/about.html", &jar, &pool).await
}

pub async fn changelog_page(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> Html<String> {
    render_page("static/changelog.html", &jar, &pool).await
}

pub async fn recs_page(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> Html<String> {
    let username = jar.get("username").map(|cookie| cookie.value());
    let posts_html = crate::posts::render_posts(&pool, username).await;
    let mut page = render_page("static/recs.html", &jar, &pool).await.0;
    page = page.replace("{{POSTS_SECTION}}", &posts_html);
    Html(page)
}

pub async fn writeups_page(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> Html<String> {
    let username = jar.get("username").map(|cookie| cookie.value());
    let writeups_html = crate::writeup::render_writeups(&pool, username).await;
    let mut page = render_page("static/writeups.html", &jar, &pool).await.0;
    page = page.replace("{{WRITEUPS_SECTION}}", &writeups_html);
    Html(page)
}

pub async fn new_writeup_page(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> axum::response::Response {
    if jar.get("username").is_none() {
        return Redirect::to("/login").into_response();
    }
    render_page("static/new_writeup.html", &jar, &pool).await.into_response()
}

pub async fn view_writeup_page(
    Path(id): Path<i64>,
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> axum::response::Response {
    let username = jar.get("username").map(|c| c.value());
    match crate::writeup::render_single_writeup(&pool, id, username).await {
        Some(writeup_html) => {
            let mut page = render_page("static/view_writeup.html", &jar, &pool).await.0;
            page = page.replace("{{WRITEUP_CONTENT}}", &writeup_html);
            Html(page).into_response()
        }
        None => (StatusCode::NOT_FOUND, "Writeup nerastas.").into_response(),
    }
}

pub async fn history_page(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> Html<String> {
    let posts_html = if let Some(cookie) = jar.get("username") {
        crate::posts::render_user_posts(&pool, cookie.value()).await
    } else {
        r#"<p class="empty-state">You must <a href="/login">log in</a> to view your post history.</p>"#.to_string()
    };
    let mut page = render_page("static/history.html", &jar, &pool).await.0;
    page = page.replace("{{POSTS_SECTION}}", &posts_html);
    Html(page)
}

pub async fn login_page() -> Html<String>{
    let html_content = fs::read_to_string("static/login.html")
        .unwrap_or_else(|_| "<h1>bleh</h1>".to_string());
    Html(html_content)
}

pub async fn register_page() -> Html<String>{
    let html_content: String = fs::read_to_string("static/register.html")
        .unwrap_or_else(|_| "<h1>bleh</h1>".to_string());
    Html(html_content)
}