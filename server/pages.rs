// puslapiu failas, cia renderinam visus html puslapius
//rendering progress :]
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

// Pakeicia pavojingus simbolius!
// XSS apsauga bam bam bim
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

// pazymi dabartini tag dropdowne (selected), o kitiems paliekam tuscia
fn apply_tag_selection(mut html: String, current_tag: &str) -> String {
    let tags = ["all", "General", "Web", "Crypto", "Rev", "Pwn", "Forensics", "OSINT", "Misc"];
    for tag in tags {
        let placeholder = format!("{{{{SELECTED_{tag}}}}}");
        let value = if tag == current_tag { "selected" } else { "" };
        html = html.replace(&placeholder, value);
    }
    html
}

//ima html faila ir sudeda vietoj {{thingamajig}} tikrus duomenis
async fn render_page(
    file_path: &str,
    session: Option<&SessionUser>,
    pool: &SqlitePool,
) -> Html<String> {
    // skaitom faila, jei nera tai klaidos zinute
    let html_content = fs::read_to_string(file_path)
        .unwrap_or_else(|_| "<h1>Page not found</h1>".to_string());

    // prisijunges vartotojas arba sveciuas
    let (user_html, auth_nav_html, csrf_token, report_link) = if let Some(s) = session {
        // vardas apsaugomas nuo XSS
        let safe_name = escape_html(&s.username);

        // adminam dedam ADMIN <3 zenkliuka
        let admin_badge = if s.is_admin() {
            r#" <span class="admin-badge">ADMIN</span>"#
        } else {
            ""
        };

        // profilio blok
        let profile = fs::read_to_string("static/profile.html")
            .unwrap_or_default()
            .replace("{{AVATAR}}", &s.avatar.to_string())
            .replace("{{USERNAME}}", &format!("{safe_name}{admin_badge}"));

        // admin nuorodos rodomos tik adminam
        let admin_link = if s.is_admin() {
            r#"<a href="/admin">Admin</a>"#
        } else {
            ""
        };
        let report_link = if s.is_admin() {
            r#"<a href="/report">Report</a>"#
        } else {
            ""
        };

        // navigacija prisijungusiam ciuveliui, logout su CSRF zetonu
        let nav = format!(
            r#"<a href="/history">History</a>
               <a href="/settings">Settings</a>
               {admin_link}
               <form action="/logout" method="POST" class="logout-form">
                   <input type="hidden" name="csrf_token" value="{}">
                   <button type="submit" class="nav-btn">Log out</button>
               </form>"#,
            s.csrf_token
        );

        (profile, nav, s.csrf_token.as_str(), report_link)
    } else {
        // sveciui tik register ir login, zetono nera :P
        (
            String::new(),
            r#"<a href="/register">Register</a>
               <a href="/login">Log in</a>"#
                .to_string(),
            "",
            "",
        )
    };

    // leaderboardai kiekvienam puslapiui
    let leaderboard_html = crate::report::render_leaderboard(pool).await;
    let popular_posts_html = crate::leaderboard::render_popular_posts(pool).await;

    // kisam viska i vietas
    let rendered = html_content
        .replace("{{USER_SECTION}}", &user_html)
        .replace("{{AUTH_NAV}}", &auth_nav_html)
        .replace("{{REPORT_LINK}}", report_link)
        .replace("{{CSRF_TOKEN}}", csrf_token)
        .replace("{{LEADERBOARD_SECTION}}", &leaderboard_html)
        .replace("{{POPULAR_POSTS_SECTION}}", &popular_posts_html);

    Html(rendered)
}

// pagrindinis puslapis
pub async fn index_handler(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    render_page("static/index.html", session.as_ref(), &pool).await
}

// about
pub async fn about_page(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    render_page("static/about.html", session.as_ref(), &pool).await
}

// changelog
pub async fn changelog_page(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    render_page("static/changelog.html", session.as_ref(), &pool).await
}   

// nustatymai, tik prisijungusiem, kitaip i login
pub async fn settings_page(jar: CookieJar, State(pool): State<SqlitePool>) -> axum::response::Response {
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };
    render_page("static/settings.html", Some(&session), &pool)
        .await
        .into_response()
}

// admin puslapis, tik adminam!!!!!!!!!!!!
pub async fn admin_page(jar: CookieJar, State(pool): State<SqlitePool>) -> axum::response::Response {
    // ar prisijunges?
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    // ar admin?
    if !session.is_admin() {
        return (StatusCode::FORBIDDEN, "Admins only.").into_response();
    }

    // vartotoju lentele idedam i puslapi
    let users_html = crate::admin::render_users_table(&pool, &session).await;
    let mut page = render_page("static/admin.html", Some(&session), &pool).await.0;
    page = page.replace("{{ADMIN_USERS_SECTION}}", &users_html);
    Html(page).into_response()
}

// report puslapis, tik adminam
pub async fn report_page(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> axum::response::Response {
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    if !session.is_admin() {
        return (StatusCode::FORBIDDEN, "Admins only.").into_response();
    }

    let report_html = crate::report::render_report_content(&pool).await;
    let mut page = render_page("static/report.html", Some(&session), &pool).await.0;
    page = page.replace("{{REPORT_CONTENT}}", &report_html);
    Html(page).into_response()
}

// recs puslapis su visais postais
pub async fn recs_page(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;
    let posts_html = crate::posts::render_posts(&pool, session.as_ref()).await;
    let mut page = render_page("static/recs.html", session.as_ref(), &pool).await.0;
    page = page.replace("{{POSTS_SECTION}}", &posts_html);
    Html(page)
}

// posto redagavimas
pub async fn edit_post_page(
    Path(id): Path<i64>,
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    // ieskom posto, jei nera tai 404 :C
    let Some((author, content, tag)) = crate::posts::get_post_by_id(&pool, id).await else {
        return (StatusCode::NOT_FOUND, "Recommendation not found.").into_response();
    };

    // redaguoti gali autorius arba adminas
    if !session.can_manage(&author) {
        return (StatusCode::FORBIDDEN, "You are not authorized to edit this post.")
            .into_response();
    }

    //tagas pazymimas dropdowne
    let mut page = render_page("static/edit_post.html", Some(&session), &pool).await.0;
    page = page
        .replace("{{POST_ID}}", &id.to_string())
        .replace("{{CONTENT}}", &escape_html(&content));
    page = apply_tag_selection(page, &tag);
    Html(page).into_response()
}

// writeupu sarasas su filtrais ir paieska
pub async fn writeups_page(
    Query(filter): Query<WriteupFilterQuery>,
    mut jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> impl IntoResponse {
    let session = crate::user::current_session(&jar, &pool).await;

    // paieskos tekstas
    // apatinis tekstas
    let q = filter.q.unwrap_or_default();

    // tagas tik is saraso kitaip all
    let tag = match filter.tag.as_deref() {
        Some(t @ ("General" | "Web" | "Crypto" | "Rev" | "Pwn" | "Forensics" | "OSINT" | "Misc")) => t,
        _ => "all",
    };

    // min taskai, jei ne skaicius tai ignoruojam
    let min_score = filter
        .min_score
        .as_deref()
        .and_then(|s| s.trim().parse::<i64>().ok());

    // Slapukas nusimena rikiavimo pasirinkima ('newest' arba 'top') 30 dienu tai mes jau po egzu sesijos liudesim kai resettins
    let sort = if let Some(ref requested_sort) = filter.sort {
        // bet kas kitas nei top yra newest
        let valid_sort = if requested_sort == "top" { "top" } else { "newest" };
        if let Ok(pref_cookie) = Cookie::parse(format!(
            "pref_sort={valid_sort}; Path=/; Max-Age=2592000; SameSite=Lax"
        )) {
            jar = jar.add(pref_cookie.into_owned());
        }
        valid_sort.to_string()
    } else {
        // jei nieko nepasirinko, imam is slapuko
        match jar.get("pref_sort").map(|c| c.value()) {
            Some("top") => "top".to_string(),
            _ => "newest".to_string(),
        }
    };

    // surenkam writeupus pagal filtrus
    let writeups_html = crate::writeup::render_writeups_filtered(
        &pool,
        session.as_ref(),
        &q,
        tag,
        min_score,
        &sort,
    )
    .await;

    // viska kisam i puslapi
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

    // grazinam kartu su atnaujintu slapuku
    (jar, Html(page))
}

// naujo writeupo forma, tik prisijungusiem! sveciai dega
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

// writeupo redagavimas
pub async fn edit_writeup_page(
    Path(id): Path<i64>,
    jar: CookieJar,
    State(pool): State<SqlitePool>,
) -> axum::response::Response {
    // reikia prisijungti
    let Some(session) = crate::user::current_session(&jar, &pool).await else {
        return Redirect::to("/login").into_response();
    };

    // ieskom writeupo, jei nera tai 404 :(
    let Some((author, title, description, content, tag)) =
        crate::writeup::get_writeup_by_id(&pool, id).await
    else {
        return (StatusCode::NOT_FOUND, "Write-up not found.").into_response();
    };

    // autorius arba adminas
    if !session.can_manage(&author) {
        return (
            StatusCode::FORBIDDEN,
            "You are not authorized to edit this write-up.",
        )
            .into_response();
    }

    // esamos nuotraukos (failu vardai tik hex, todel saugu)
    let images = crate::writeup::get_writeup_images(&pool, id).await.join(",");

    // viskas apsaugota nuo XSS, tagas pazymimas B-)
    let mut page = render_page("static/edit_writeup.html", Some(&session), &pool).await.0;
    page = page
        .replace("{{EXISTING_IMAGES}}", &images)
        .replace("{{WRITEUP_ID}}", &id.to_string())
        .replace("{{TITLE}}", &escape_html(&title))
        .replace("{{DESCRIPTION}}", &escape_html(&description))
        .replace("{{CONTENT}}", &escape_html(&content));
    page = apply_tag_selection(page, &tag);
    Html(page).into_response()
}

// vieno writeupo perziura, matyt gali visi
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
        // nera tokio writeup'o
        None => (StatusCode::NOT_FOUND, "Write-up not found.").into_response(),
    }
}

// vartotojo postu istorija
pub async fn history_page(jar: CookieJar, State(pool): State<SqlitePool>) -> Html<String> {
    let session = crate::user::current_session(&jar, &pool).await;

    // sveciui rodom zinute kad reikia prisijungti
    let posts_html = if let Some(ref s) = session {
        crate::posts::render_user_posts(&pool, s).await
    } else {
        r#"<p class="empty-state">You must <a href="/login">log in</a> to view your post history.</p>"#.to_string()
    };
    let mut page = render_page("static/history.html", session.as_ref(), &pool).await.0;
    page = page.replace("{{POSTS_SECTION}}", &posts_html);
    Html(page)
}

// login ir register be render_page, nes cia sesijos nereik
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