//leaderboard, top irasai
use sqlx::SqlitePool;

// Pakeicia pavojingus simbolius!
// XSS apsauga bam bam bam bam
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

// top 12 sarasas, writeups ir posts sudedam i viena duobe
pub async fn render_popular_posts(pool: &SqlitePool) -> String {
    // UNION ALL sujungia abi lenteles, balsu suma, jei balsu nera tai 0 :p
    // paskui rikiuojam pagal taskus ir imam 12
    let query = "
        SELECT title, url, score FROM (
            SELECT title AS title, '/writeup/' || id AS url, 
                   COALESCE((SELECT SUM(vote) FROM writeup_votes WHERE writeup_votes.writeup_id = writeups.id), 0) AS score
            FROM writeups
            UNION ALL
            SELECT SUBSTR(content, 1, 30) || '...' AS title, '/recs#post-' || id AS url,
                   COALESCE((SELECT SUM(vote) FROM votes WHERE votes.post_id = posts.id), 0) AS score
            FROM posts
        )
        ORDER BY score DESC
        LIMIT 12;
    ";

    // jei klaida tai tuscias sarasas, nieko tokio visi mes grybai
    let items: Vec<(String, String, i64)> = sqlx::query_as(query)
        .fetch_all(pool)
        .await
        .unwrap_or_default();

    let mut html = String::new();

    // enumerate duoda vieta, bet pradeda nuo 0 tai +1 :O
    for (i, (title, url, score)) in items.into_iter().enumerate() {
        let rank = i + 1;

        // pavadinimas apsaugomas nuo XSS
        let safe_title = escape_html(&title);

        // viena saraso eilute
        html.push_str(&format!(
            r#"<li><a href="{}">{}. {} (<span>{}</span> pts)</a></li>"#,
            url, rank, safe_title, score
        ));
    }

    // jei nieko nera, rodom zinute
    if html.is_empty() {
        html = "<li><span>Nėra įrašų</span></li>".to_string();
    }

    html
}