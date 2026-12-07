#[path = "../server/user.rs"]
mod user;

#[path = "../server/pages.rs"]
mod pages;

#[path = "../server/posts.rs"]
mod posts;

#[path = "../server/writeup.rs"]
mod writeup;

#[path = "../server/report.rs"]
mod report;

#[path = "../server/leaderboard.rs"]
mod leaderboard;

#[path = "../server/ratelimit.rs"]
mod ratelimit;

#[path = "../server/security.rs"]
mod security;

#[path = "../server/admin.rs"]
mod admin;

#[path = "../server/uploads.rs"]
mod uploads;

//rs failu locations ^^^ ir deklaravimas

use axum::{
    extract::DefaultBodyLimit,
    middleware,
    routing::{get, post},
    Router,
};

use tower_http::services::ServeDir;
use sqlx::{SqlitePool, sqlite::SqliteConnectOptions};

#[tokio::main]
async fn main() {

    // APP_DIR
    // naudojamas dabartinis katalogas is kurio paleistas serveris
    if let Ok(dir) = std::env::var("APP_DIR") {
        std::env::set_current_dir(&dir)
            .unwrap_or_else(|e| panic!("Failed to switch to APP_DIR '{dir}': {e}"));
    }

    // jei paleista ne is to katalogo
    for required in ["static", "res"] {
        if !std::path::Path::new(required).is_dir() {
            let cwd = std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "?".to_string());
            panic!(
                "Directory '{required}' not found in '{cwd}'. \
                 Run the server from the project directory or set APP_DIR."
            );
        }
    }

    // aplankas ikeltoms nuotraukoms
    std::fs::create_dir_all(uploads::UPLOAD_DIR)
        .unwrap_or_else(|e| panic!("Failed to create '{}': {e}", uploads::UPLOAD_DIR));

    //cia jungiam duombaze

    let db_path = std::env::var("DATABASE_PATH").unwrap_or_else(|_| "forum.db".to_string());

    let options = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(true)
        .foreign_keys(true);

    let pool = SqlitePool::connect_with(options)
        .await
        .expect("Failed to connect to database");

    //cia musu sql table susikuria

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS writeups (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            username TEXT NOT NULL,
            title TEXT NOT NULL,
            description TEXT NOT NULL,
            content TEXT NOT NULL,
            tag TEXT NOT NULL DEFAULT 'Misc',
            FOREIGN KEY (username) REFERENCES users(username) ON DELETE CASCADE
        )"
    )
    .execute(&pool)
    .await
    .expect("Failed to create writeups table");

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            username TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL
        )"
    )
    .execute(&pool)
    .await
    .expect("Failed to create table");

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS sessions (
            id TEXT PRIMARY KEY,
            username TEXT NOT NULL,
            csrf_token TEXT NOT NULL,
            expires_at TEXT NOT NULL,
            FOREIGN KEY (username) REFERENCES users(username) ON DELETE CASCADE
        )"
    )
    .execute(&pool)
    .await
    .expect("Failed to create sessions table");

    //tikrinam ar avatar column egzistuoja

    let avatar_column_exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('users')
         WHERE name = 'avatar'"
    )
    .fetch_one(&pool)
    .await
    .expect("Failed to check avatar column");

    //jeigu neegzistuoja, pridedam

    if avatar_column_exists == 0 {
        sqlx::query(
            "ALTER TABLE users
             ADD COLUMN avatar INTEGER NOT NULL DEFAULT 1
             CHECK (avatar >= 1)"
        )
        .execute(&pool)
        .await
        .expect("Failed to add avatar column");
    }


    let role_column_exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('users')
         WHERE name = 'role'"
    )
    .fetch_one(&pool)
    .await
    .expect("Failed to check role column");

    if role_column_exists == 0 {
        sqlx::query(
            "ALTER TABLE users
             ADD COLUMN role TEXT NOT NULL DEFAULT 'user'
             CHECK (role IN ('user', 'admin'))"
        )
        .execute(&pool)
        .await
        .expect("Failed to add role column");
    }

    // moderavimas: banned (0/1) ir timeout_until (UTC laikas "YYYY-MM-DD HH:MM:SS", NULL = nera timeout)
    let banned_column_exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('users')
         WHERE name = 'banned'"
    )
    .fetch_one(&pool)
    .await
    .expect("Failed to check banned column");

    if banned_column_exists == 0 {
        sqlx::query(
            "ALTER TABLE users
             ADD COLUMN banned INTEGER NOT NULL DEFAULT 0
             CHECK (banned IN (0, 1))"
        )
        .execute(&pool)
        .await
        .expect("Failed to add banned column");
    }

    let timeout_column_exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('users')
         WHERE name = 'timeout_until'"
    )
    .fetch_one(&pool)
    .await
    .expect("Failed to check timeout_until column");

    if timeout_column_exists == 0 {
        sqlx::query("ALTER TABLE users ADD COLUMN timeout_until TEXT")
            .execute(&pool)
            .await
            .expect("Failed to add timeout_until column");
    }

        //posts table

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS posts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            username TEXT NOT NULL,
            content TEXT NOT NULL,
            tag TEXT NOT NULL DEFAULT 'Misc',
            FOREIGN KEY (username) REFERENCES users(username) ON DELETE CASCADE
        )"
    )
    .execute(&pool)
    .await
    .expect("Failed to create posts table :3");

    //tas pats sudas kaip su komentarais myliu kopijuot koda
    let tag_column_exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('posts')
         WHERE name = 'tag'"
    )
    .fetch_one(&pool)
    .await
    .expect("Failed to check tag column :c");

    sqlx::query(
    "CREATE TABLE IF NOT EXISTS comments (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        post_id INTEGER NOT NULL,
        username TEXT NOT NULL,
        content TEXT NOT NULL,
        FOREIGN KEY(post_id) REFERENCES posts(id) ON DELETE CASCADE
    )"
    )
    .execute(&pool)
    .await
    .expect("Failed to create comments table :(");

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS writeup_votes (
            writeup_id INTEGER NOT NULL,
            username TEXT NOT NULL,
            vote INTEGER NOT NULL CHECK (vote IN (-1, 1)),
            PRIMARY KEY (writeup_id, username),
            FOREIGN KEY (writeup_id) REFERENCES writeups(id) ON DELETE CASCADE,
            FOREIGN KEY(username) REFERENCES users(username) ON DELETE CASCADE
        )"
    )
    .execute(&pool)
    .await
    .expect("Failed to create writeup_votes table");

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS writeup_comments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            writeup_id INTEGER NOT NULL,
            username TEXT NOT NULL,
            content TEXT NOT NULL,
            FOREIGN KEY(writeup_id) REFERENCES writeups(id) ON DELETE CASCADE,
            FOREIGN KEY(username) REFERENCES users(username) ON DELETE CASCADE
        )"
    )
    .execute(&pool)
    .await
    .expect("Failed to create writeup_comments table");

    // writeup nuotraukos: vienas writeupas turi iki 3 (apribojimas tikrinamas serveryje)
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS writeup_images (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            writeup_id INTEGER NOT NULL,
            filename TEXT NOT NULL UNIQUE,
            FOREIGN KEY(writeup_id) REFERENCES writeups(id) ON DELETE CASCADE
        )"
    )
    .execute(&pool)
    .await
    .expect("Failed to create writeup_images table");

    if tag_column_exists == 0 {
        sqlx::query(
            "ALTER TABLE posts
             ADD COLUMN tag TEXT NOT NULL DEFAULT 'tag1'"
        )
        .execute(&pool)
        .await
        .expect("Failed to add tag column");
    }

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS votes (
            post_id INTEGER NOT NULL,
            username TEXT NOT NULL,
            vote INTEGER NOT NULL CHECK (vote IN (-1, 1)),
            PRIMARY KEY (post_id, username),
            FOREIGN KEY (post_id) REFERENCES posts(id)
                ON DELETE CASCADE,
            FOREIGN KEY(username) REFERENCES users(username)
                ON DELETE CASCADE
        )"
    )
    .execute(&pool)
    .await
    .expect("Failed to create votes table");

    // ADMIN_USERNAMES
    // $env:ADMIN_USERNAMES="griliazas"; cargo run arba pro db
    if let Ok(list) = std::env::var("ADMIN_USERNAMES") {
        for name in list.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            let result = sqlx::query("UPDATE users SET role = 'admin' WHERE username = ?")
                .bind(name)
                .execute(&pool)
                .await;

            match result {
                Ok(r) if r.rows_affected() > 0 => println!("Admin role granted: {name}"),
                Ok(_) => println!(
                    "ADMIN_USERNAMES: user '{name}' not found (register first, then restart)"
                ),
                Err(e) => println!("ADMIN_USERNAMES: failed for '{name}': {e}"),
            }
        }
    }

    println!("Database connected");

    // prideta del daug psl username ir uhh dabar nav kitaip rasomi jo
    //sitame gali paziet kaip callinamos funkcijos is kitu failu :p
let app = Router::new()
    .route("/", get(pages::index_handler))
    .route("/post", post(posts::create_post))
    .route("/post/{id}/edit", get(pages::edit_post_page).post(posts::update_post))
    .route("/post/{id}/delete", post(posts::delete_post))
    .route("/writeup/{id}/edit", get(pages::edit_writeup_page).post(writeup::update_writeup))
    .route("/writeup/{id}/delete", post(writeup::delete_writeup))
    .route("/vote", post(posts::vote_post))
    .route("/about", get(pages::about_page))
    .route("/changelog", get(pages::changelog_page))
    .route("/recs", get(pages::recs_page))
    .route("/writeups", get(pages::writeups_page))
    .route("/writeups/new", get(pages::new_writeup_page).post(writeup::create_writeup))
    .route("/writeup/{id}", get(pages::view_writeup_page))
    .route("/writeup/vote", post(writeup::vote_writeup))
    .route("/writeup/comment", post(writeup::create_writeup_comment))
    .route("/history",get(pages::history_page))
    .route("/login", get(pages::login_page).post(user::login_user))
    .route("/register", get(pages::register_page).post(user::register_user))
    .route("/logout", post(user::logout_user))
    .route("/avatar", post(user::change_avatar))
    .route("/comment", post(posts::create_comment))
    .route("/report", get(pages::report_page))
    .route("/static/report.html", get(pages::report_page))
    .route("/settings", get(pages::settings_page))
    .route("/settings/username", post(user::update_username))
    .route("/settings/password", post(user::update_password))
    .route("/settings/delete", post(user::delete_account))
    .route("/admin", get(pages::admin_page))
    .route("/admin/timeout", post(admin::timeout_user))
    .route("/admin/timeout/clear", post(admin::clear_timeout))
    .route("/admin/ban", post(admin::ban_user))
    .route("/admin/unban", post(admin::unban_user))
    .route(
        "/upload",
        post(uploads::upload_image).layer(DefaultBodyLimit::max(uploads::MAX_UPLOAD_BYTES + 1024)),
    )
    .nest_service("/uploads", ServeDir::new(uploads::UPLOAD_DIR))
    .nest_service("/static", ServeDir::new("static"))
    .nest_service("/res", ServeDir::new("res"))
    .with_state(pool)
    .layer(middleware::from_fn(ratelimit::limit_auth))
    .layer(middleware::from_fn(security::add_security_headers));

    // adresas ir portas is env: HOST (default 127.0.0.1) ir PORT (default 3000)
    // docker/PaaS: HOST=0.0.0.0
    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".to_string());
    let addr = format!("{host}:{port}");

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| panic!("Failed to bind {addr}: {e}"));

    println!("http://{addr}");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
        .unwrap();
}