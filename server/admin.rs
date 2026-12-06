//failas for all things admin :)
use crate::user::{current_session, valid_csrf, SessionUser};
use axum::{
    extract::{Form, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use sqlx::SqlitePool;

// Pakeicia pavojingus simbolius!
// XSS apsauga bam bam bam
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

// Formos data for timeout
// Yra vardas trukme ir CSRF zetonas
#[derive(Deserialize)]
pub struct TimeoutForm {
    username: String,
    duration: String,
    csrf_token: Option<String>,
}

// Formos duomenys kitiems veiksmams
// Trukmes nereik
#[derive(Deserialize)]
pub struct UserActionForm {
    username: String,
    csrf_token: Option<String>,
}

// Bendra patikra visiems mod veiksmams!
async fn authorize(
    jar: &CookieJar,
    pool: &SqlitePool,
    csrf_token: Option<&str>,
    target: &str,
) -> Result<SessionUser, Response> {
    // ar prisijunges?
    let Some(session) = current_session(jar, pool).await else {
        return Err((StatusCode::UNAUTHORIZED, "You must be logged in.").into_response());
    };

    // ar admin?
    if !session.is_admin() {
        return Err((StatusCode::FORBIDDEN, "Admins only.").into_response());
    }

    // ar zetonelis geras
    if !valid_csrf(&session.csrf_token, csrf_token) {
        return Err((StatusCode::FORBIDDEN, "Invalid CSRF token.").into_response());
    }

    // sau negalima naughty naughty
    let target = target.trim();
    if target == session.username {
        return Err((StatusCode::BAD_REQUEST, "You cannot moderate yourself.").into_response());
    }

    // surandame aukos role db
    let role: Option<(String,)> = sqlx::query_as("SELECT role FROM users WHERE username = ?")
        .bind(target)
        .fetch_optional(pool)
        .await
        .unwrap_or(None);

    // nera vartotojo arba jis adminas
    match role {
        None => Err((StatusCode::NOT_FOUND, "User not found.").into_response()),
        Some((role,)) if role == "admin" => {
            Err((StatusCode::FORBIDDEN, "You cannot moderate another admin.").into_response())
        }
        Some(_) => Ok(session),
    }
}

// Timeout specialiai skirtas musu nuostabiai draugei is 2 pogrupio amelijai
// gali but 1 valanda, 6 valandos, 1 diena.
pub async fn timeout_user(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<TimeoutForm>,
) -> Response {
    // Tikrinam teises
    if let Err(resp) = authorize(&jar, &pool, form.csrf_token.as_deref(), &form.username).await {
        return resp;
    }

    // Trukme imame tik is saraso!
    // Vartotojo tekstas niekada nepatenka i SQL ziurejau gerardo blogo prezentacija
    let modifier = match form.duration.as_str() {
        "1h" => "+1 hours",
        "6h" => "+6 hours",
        "1d" => "+1 days",
        _ => return (StatusCode::BAD_REQUEST, "Invalid timeout duration.").into_response(),
    };

    // Nustatom timeout pabaigos laika
    let result = sqlx::query("UPDATE users SET timeout_until = datetime('now', ?) WHERE username = ?")
        .bind(modifier)
        .bind(form.username.trim())
        .execute(&pool)
        .await;

    match result {
        Ok(_) => Redirect::to("/admin?success=timeout_set").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to set timeout.").into_response(),
    }
}

// Nuima timeout
pub async fn clear_timeout(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<UserActionForm>,
) -> Response {
    // Pirma tikriname teises!
    if let Err(resp) = authorize(&jar, &pool, form.csrf_token.as_deref(), &form.username).await {
        return resp;
    }

    // Isvalome timeout laika! amelija laisva
    let result = sqlx::query("UPDATE users SET timeout_until = NULL WHERE username = ?")
        .bind(form.username.trim())
        .execute(&pool)
        .await;

    match result {
        Ok(_) => Redirect::to("/admin?success=timeout_cleared").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to clear timeout.").into_response(),
    }
}

// BANINAM 
//irgi skirta mielai draugei amelijai
pub async fn ban_user(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<UserActionForm>,
) -> Response {
    // Pirma tikriname teises.
    if let Err(resp) = authorize(&jar, &pool, form.csrf_token.as_deref(), &form.username).await {
        return resp;
    }

    let target = form.username.trim();

    // arba abu arba nei vbieno
    let Ok(mut tx) = pool.begin().await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Database error.").into_response();
    };

    // zymim bana ate amelija
    let banned = sqlx::query("UPDATE users SET banned = 1 WHERE username = ?")
        .bind(target)
        .execute(&mut *tx)
        .await;

    // atjungiam nuo sesiju
    let sessions = sqlx::query("DELETE FROM sessions WHERE username = ?")
        .bind(target)
        .execute(&mut *tx)
        .await;

    //jei kazkas nepaejo
    if banned.is_err() || sessions.is_err() || tx.commit().await.is_err() {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to ban user.").into_response();
    }

    Redirect::to("/admin?success=user_banned").into_response()
}

// unban!! amelija laisva
// vartotojas turi prisijungt is naujo nes unbanas sesijos neatstato
pub async fn unban_user(
    jar: CookieJar,
    State(pool): State<SqlitePool>,
    Form(form): Form<UserActionForm>,
) -> Response {
    // tikrinam ar turi teises
    if let Err(resp) = authorize(&jar, &pool, form.csrf_token.as_deref(), &form.username).await {
        return resp;
    }

    // Nuimame ban
    let result = sqlx::query("UPDATE users SET banned = 0 WHERE username = ?")
        .bind(form.username.trim())
        .execute(&pool)
        .await;

    match result {
        Ok(_) => Redirect::to("/admin?success=user_unbanned").into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to unban user.").into_response(),
    }
}

// html su vartotoju lentele
pub async fn render_users_table(pool: &SqlitePool, session: &SessionUser) -> String {
    // Paimame visus vartotojus is bazes, surikiuotus pagal varda.
    // Paskutinis stulpelis rodo, ar timeout dar galioja (1 arba 0).
    let users: Vec<(String, String, i64, Option<String>, i64)> = sqlx::query_as(
        "SELECT username, role, banned, timeout_until,
                CASE WHEN timeout_until IS NOT NULL AND timeout_until > datetime('now')
                     THEN 1 ELSE 0 END
         FROM users
         ORDER BY username COLLATE NOCASE ASC",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    // CSRF zetonas i kiekviena forma
    let csrf = &session.csrf_token;
    let mut rows = String::new();

    for (username, role, banned, timeout_until, timed_out) in users {
        // Vardas apsaugomas nuo XSS.
        let safe_name = escape_html(&username);

        // banintas timeout arba normalus busena tipo
        let status = if banned != 0 {
            r#"<span class="status-banned">Banned</span>"#.to_string()
        } else if timed_out != 0 {
            format!(
                r#"<span class="status-timeout">Timed out until {} UTC</span>"#,
                escape_html(timeout_until.as_deref().unwrap_or("?"))
            )
        } else {
            "Active".to_string()
        };

        // adminam ir paciam sau negalima nieko det sori
        let actions = if role == "admin" || username == session.username {
            "&mdash;".to_string()
        } else {
            // ban arba unban
            let ban_form = if banned != 0 {
                format!(
                    r#"<form action="/admin/unban" method="POST" class="inline-form">
                        <input type="hidden" name="csrf_token" value="{csrf}">
                        <input type="hidden" name="username" value="{safe_name}">
                        <button type="submit" class="btn">Unban</button>
                    </form>"#
                )
            } else {
                format!(
                    r#"<form action="/admin/ban" method="POST" class="inline-form">
                        <input type="hidden" name="csrf_token" value="{csrf}">
                        <input type="hidden" name="username" value="{safe_name}">
                        <button type="submit" class="btn btn-danger">Ban</button>
                    </form>"#
                )
            };

            // Remove timeout rodomas tik jei yra timeout.
            let clear_form = if timed_out != 0 {
                format!(
                    r#"<form action="/admin/timeout/clear" method="POST" class="inline-form">
                        <input type="hidden" name="csrf_token" value="{csrf}">
                        <input type="hidden" name="username" value="{safe_name}">
                        <button type="submit" class="btn">Remove timeout</button>
                    </form>"#
                )
            } else {
                String::new()
            };

            //timeout forma su trukmes pasirinkimu, nuemimas ir ban :p
            format!(
                r#"<div class="admin-actions">
                    <form action="/admin/timeout" method="POST" class="inline-form admin-timeout-form">
                        <input type="hidden" name="csrf_token" value="{csrf}">
                        <input type="hidden" name="username" value="{safe_name}">
                        <select name="duration" aria-label="Timeout duration">
                            <option value="1h">1 hour</option>
                            <option value="6h">6 hours</option>
                            <option value="1d">1 day</option>
                        </select>
                        <button type="submit" class="btn">Timeout</button>
                    </form>
                    {clear_form}
                    {ban_form}
                </div>"#
            )
        };

        // Viena lenteles eilute
        rows.push_str(&format!(
            "<tr><td>@{safe_name}</td><td>{}</td><td>{status}</td><td>{actions}</td></tr>",
            escape_html(&role)
        ));
    }

    // Jei vartotoju nera, rodome zinute.
    if rows.is_empty() {
        rows = "<tr><td colspan=\"4\">No users.</td></tr>".to_string();
    }

    // Surenkamas puslapis hahaha kaip beno hello kitty delione
    format!(
        r#"<h1>Admin panel</h1>
        <p>Timeout: the user can still read and log in, but cannot post, comment, vote or edit until it expires.
           Ban: the user is logged out everywhere and cannot log in until unbanned.</p>
        <div class="admin-table-wrap">
        <table class="report-table">
            <thead>
                <tr><th>User</th><th>Role</th><th>Status</th><th>Actions</th></tr>
            </thead>
            <tbody>
                {rows}
            </tbody>
        </table>
        </div>"#
    )
}