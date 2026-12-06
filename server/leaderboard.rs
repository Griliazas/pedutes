use sqlx::SqlitePool;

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

pub async fn render_popular_posts(pool: &SqlitePool) -> String {
    let query = "
        SELECT title, url, score FROM (
            SELECT title AS title, '/writeup/' || id AS url, 
                   COALESCE((SELECT SUM(vote) FROM writeup_votes WHERE writeup_votes.writeup_id = writeups.id), 0) AS score
            FROM writeups
            UNION ALL
            SELECT SUBSTR(content, 1, 30) || '...' AS title, '/recs' AS url,
                   COALESCE((SELECT SUM(vote) FROM votes WHERE votes.post_id = posts.id), 0) AS score
            FROM posts
        )
        ORDER BY score DESC
        LIMIT 12;
    ";

    let items: Vec<(String, String, i64)> = sqlx::query_as(query)
        .fetch_all(pool)
        .await
        .unwrap_or_default();

    let mut html = String::new();
    for (i, (title, url, score)) in items.into_iter().enumerate() {
        let rank = i + 1;
        let safe_title = escape_html(&title);
        html.push_str(&format!(
            r#"<li><a href="{}">{}. {} (<span>{}</span> pts)</a></li>"#,
            url, rank, safe_title, score
        ));
    }

    if html.is_empty() {
        html = "<li><span>Nėra įrašų</span></li>".to_string();
    }

    html
}