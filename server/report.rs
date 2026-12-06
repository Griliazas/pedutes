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

// Aura formula: (Write-ups * 10) + (Recommendations * 5) + net votes received
pub async fn render_leaderboard(pool: &SqlitePool) -> String {
    let leaders: Vec<(String, i64)> = sqlx::query_as(
        "SELECT
            u.username,
            (
                (SELECT COUNT(*) FROM writeups w WHERE w.username = u.username) * 10
                + (SELECT COUNT(*) FROM posts p WHERE p.username = u.username) * 5
                + COALESCE((
                    SELECT SUM(wv.vote)
                    FROM writeup_votes wv
                    JOIN writeups w ON wv.writeup_id = w.id
                    WHERE w.username = u.username
                ), 0)
                + COALESCE((
                    SELECT SUM(v.vote)
                    FROM votes v
                    JOIN posts p ON v.post_id = p.id
                    WHERE p.username = u.username
                ), 0)
            ) AS aura
         FROM users u
         ORDER BY aura DESC, u.username ASC
         LIMIT 8",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    if leaders.is_empty() {
        return "<li><span>No users yet</span><span>0 aura</span></li>".to_string();
    }

    let mut html = String::new();
    for (idx, (username, aura)) in leaders.iter().enumerate() {
        html.push_str(&format!(
            "<li><span>{}. {}</span><span>{} aura points</span></li>",
            idx + 1,
            escape_html(username),
            aura
        ));
    }
    html
}

pub async fn render_report_content(pool: &SqlitePool) -> String {
    let total_users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .unwrap_or(0);

    let total_posts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts")
        .fetch_one(pool)
        .await
        .unwrap_or(0);

    let total_writeups: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM writeups")
        .fetch_one(pool)
        .await
        .unwrap_or(0);

    let total_comments: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM comments) + (SELECT COUNT(*) FROM writeup_comments)",
    )
    .fetch_one(pool)
    .await
    .unwrap_or(0);

    let total_votes: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM votes) + (SELECT COUNT(*) FROM writeup_votes)",
    )
    .fetch_one(pool)
    .await
    .unwrap_or(0);

    let avg_writeup_score: f64 = sqlx::query_scalar(
        "SELECT COALESCE(AVG(score), 0.0) FROM (
            SELECT COALESCE((SELECT SUM(vote) FROM writeup_votes wv WHERE wv.writeup_id = w.id), 0) AS score
            FROM writeups w
        )",
    )
    .fetch_one(pool)
    .await
    .unwrap_or(0.0);

    let generated_at: String = sqlx::query_scalar("SELECT datetime('now')")
        .fetch_one(pool)
        .await
        .unwrap_or_else(|_| "unknown".to_string());

    let tags = ["General", "Web", "Crypto", "Rev", "Pwn", "Forensics", "OSINT", "Misc"];
    let mut category_rows = String::new();
    for tag in tags {
        let rec_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts WHERE tag = ?")
            .bind(tag)
            .fetch_one(pool)
            .await
            .unwrap_or(0);

        let wu_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM writeups WHERE tag = ?")
            .bind(tag)
            .fetch_one(pool)
            .await
            .unwrap_or(0);

        let net_votes: i64 = sqlx::query_scalar(
            "SELECT
                COALESCE((SELECT SUM(v.vote) FROM votes v JOIN posts p ON v.post_id = p.id WHERE p.tag = ?), 0)
                + COALESCE((SELECT SUM(wv.vote) FROM writeup_votes wv JOIN writeups w ON wv.writeup_id = w.id WHERE w.tag = ?), 0)",
        )
        .bind(tag)
        .bind(tag)
        .fetch_one(pool)
        .await
        .unwrap_or(0);

        category_rows.push_str(&format!(
            "<tr>
                <td>{}</td>
                <td>{}</td>
                <td>{}</td>
                <td>{}</td>
            </tr>",
            tag, rec_count, wu_count, net_votes
        ));
    }

    let contributors: Vec<(String, String, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT
            u.username,
            u.role,
            (SELECT COUNT(*) FROM posts p WHERE p.username = u.username) AS rec_count,
            (SELECT COUNT(*) FROM writeups w WHERE w.username = u.username) AS wu_count,
            (
                COALESCE((SELECT SUM(v.vote) FROM votes v JOIN posts p ON v.post_id = p.id WHERE p.username = u.username), 0)
                + COALESCE((SELECT SUM(wv.vote) FROM writeup_votes wv JOIN writeups w ON wv.writeup_id = w.id WHERE w.username = u.username), 0)
            ) AS net_votes,
            (
                (SELECT COUNT(*) FROM writeups w WHERE w.username = u.username) * 10
                + (SELECT COUNT(*) FROM posts p WHERE p.username = u.username) * 5
                + COALESCE((SELECT SUM(v.vote) FROM votes v JOIN posts p ON v.post_id = p.id WHERE p.username = u.username), 0)
                + COALESCE((SELECT SUM(wv.vote) FROM writeup_votes wv JOIN writeups w ON wv.writeup_id = w.id WHERE w.username = u.username), 0)
            ) AS aura
         FROM users u
         ORDER BY aura DESC, u.username ASC
         LIMIT 15",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    let mut contributor_rows = String::new();
    for (idx, (uname, role, recs, wus, votes, aura)) in contributors.iter().enumerate() {
        contributor_rows.push_str(&format!(
            "<tr>
                <td>{}</td>
                <td>@{}</td>
                <td>{}</td>
                <td>{}</td>
                <td>{}</td>
                <td>{}</td>
                <td><strong>{}</strong></td>
            </tr>",
            idx + 1,
            escape_html(uname),
            escape_html(role),
            recs,
            wus,
            votes,
            aura
        ));
    }

    if contributor_rows.is_empty() {
        contributor_rows = "<tr><td colspan=\"7\">No registered users yet.</td></tr>".to_string();
    }

    format!(
        r#"<div class="report-header">
            <div>
                <h1>CTFai Platform Summary Report</h1>
                <p class="report-meta">Generated at: {generated_at} UTC</p>
            </div>
            <button type="button" id="print-btn" class="btn no-print">Print / Save PDF</button>
        </div>

        <section class="report-stats-grid">
            <div class="stat-card"><span>Users</span><strong>{total_users}</strong></div>
            <div class="stat-card"><span>Recommendations</span><strong>{total_posts}</strong></div>
            <div class="stat-card"><span>Write-ups</span><strong>{total_writeups}</strong></div>
            <div class="stat-card"><span>Comments</span><strong>{total_comments}</strong></div>
            <div class="stat-card"><span>Total Votes</span><strong>{total_votes}</strong></div>
            <div class="stat-card"><span>Avg Write-up Score</span><strong>{avg_writeup_score:.2}</strong></div>
        </section>

        <section class="report-section">
            <h2>Activity by Category</h2>
            <table class="report-table">
                <thead>
                    <tr>
                        <th>Category</th>
                        <th>Recommendations</th>
                        <th>Write-ups</th>
                        <th>Net Votes</th>
                    </tr>
                </thead>
                <tbody>
                    {category_rows}
                </tbody>
            </table>
        </section>

        <section class="report-section">
            <h2>Top Contributors &amp; Aura Calculation</h2>
            <p class="report-formula">
                Formula: <code>Aura = (Write-ups &times; 10) + (Recommendations &times; 5) + Net Votes Received</code>
            </p>
            <table class="report-table">
                <thead>
                    <tr>
                        <th>#</th>
                        <th>Username</th>
                        <th>Role</th>
                        <th>Recommendations</th>
                        <th>Write-ups</th>
                        <th>Net Votes</th>
                        <th>Aura Points</th>
                    </tr>
                </thead>
                <tbody>
                    {contributor_rows}
                </tbody>
            </table>
        </section>"#
    )
}