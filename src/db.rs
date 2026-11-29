use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, Result};
use std::sync::{Arc, Mutex};

use crate::markdown::{plain_snippet, render_safe_markdown, slugify};
use crate::models::{
    Category, ForumStats, PostView, ReactionCount, SearchHit, ThreadDetail, ThreadPreview,
    ThreadSummary,
};

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &str) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA synchronous = NORMAL;
            ",
        )?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        db.seed_if_empty()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT NOT NULL UNIQUE,
                initials TEXT NOT NULL,
                avatar_color TEXT NOT NULL,
                role_label TEXT NOT NULL DEFAULT 'Member',
                signature TEXT,
                post_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS categories (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                slug TEXT NOT NULL UNIQUE,
                description TEXT NOT NULL,
                icon TEXT NOT NULL,
                accent_color TEXT NOT NULL,
                sort_order INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS threads (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                category_id INTEGER NOT NULL REFERENCES categories(id),
                author_id INTEGER NOT NULL REFERENCES users(id),
                title TEXT NOT NULL,
                slug TEXT NOT NULL,
                prefix TEXT,
                prefix_color TEXT NOT NULL DEFAULT '#1d5fa7',
                view_count INTEGER NOT NULL DEFAULT 1,
                reply_count INTEGER NOT NULL DEFAULT 0,
                reaction_count INTEGER NOT NULL DEFAULT 0,
                is_pinned INTEGER NOT NULL DEFAULT 0,
                is_wiki INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                last_post_at TEXT NOT NULL,
                last_poster_id INTEGER NOT NULL REFERENCES users(id)
            );

            CREATE TABLE IF NOT EXISTS posts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
                author_id INTEGER NOT NULL REFERENCES users(id),
                post_number INTEGER NOT NULL,
                body_md TEXT NOT NULL,
                body_html TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS post_reactions (
                post_id INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
                kind TEXT NOT NULL,
                count INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (post_id, kind)
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS threads_fts USING fts5(
                thread_id UNINDEXED,
                title,
                body,
                tokenize = 'unicode61'
            );

            CREATE INDEX IF NOT EXISTS idx_threads_cat ON threads(category_id);
            CREATE INDEX IF NOT EXISTS idx_threads_last_post ON threads(last_post_at DESC);
            CREATE INDEX IF NOT EXISTS idx_posts_thread ON posts(thread_id, post_number);
            ",
        )?;
        // Lightweight migration for existing DB files without signature column
        let _ = conn.execute("ALTER TABLE users ADD COLUMN signature TEXT", []);
        Ok(())
    }

    fn seed_if_empty(&self) -> Result<()> {
        let count: i64 = {
            let conn = self.conn.lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM threads", [], |r| r.get(0))?
        };
        if count > 0 {
            return Ok(());
        }

        let conn = self.conn.lock().unwrap();
        let now = Utc::now();

        let users = [
            (
                "karacocukk",
                "VK",
                "#2d5a8c",
                "Contributor",
                Some("14\" M6 MacBook Pro · macOS Golden Gate 27.2 · Building native Mac tools"),
                142,
                520,
            ),
            (
                "rust_async_fan",
                "RA",
                "#8c4a2d",
                "Systems Regular",
                Some("M4 Pro Mac mini 48GB · Rust 1.100 · Arch Linux on ThinkPad X1"),
                89,
                410,
            ),
            (
                "apple_silicon_guy",
                "AS",
                "#2c6e63",
                "68040 Regular",
                Some("M6 Pro 24GB/1TB · M5 Air 13\" · Studio Display · iPhone 18 Pro"),
                114,
                740,
            ),
            (
                "synth_coder",
                "SC",
                "#5b4b8a",
                "Member",
                Some("M5 Max Mac Studio · Dual 27\" 5K · Neovim & Zed"),
                67,
                280,
            ),
            (
                "oblec",
                "OB",
                "#475569",
                "Senior Member",
                Some("16\" M5 Pro · 36GB RAM · 2TB SSD · macOS 27.2"),
                93,
                910,
            ),
            (
                "prompt_crafter",
                "PC",
                "#7c3f58",
                "Member",
                None,
                51,
                190,
            ),
            (
                "mac_switcher",
                "MS",
                "#4b6584",
                "New Member",
                Some("First Mac: 13\" M5 MacBook Air 16GB/512GB"),
                6,
                14,
            ),
        ];

        for (uname, init, color, role, sig, pcount, days_ago) in users {
            conn.execute(
                "INSERT INTO users (username, initials, avatar_color, role_label, signature, post_count, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    uname,
                    init,
                    color,
                    role,
                    sig,
                    pcount,
                    (now - Duration::days(days_ago)).to_rfc3339()
                ],
            )?;
        }

        let categories = [
            (
                "Apple Silicon & Macs",
                "apple-silicon",
                "M5 MacBook Air, M6 MacBook Pro, MacBook Neo, benchmarks, and buying advice.",
                "laptop",
                "#1d5fa7",
                1,
            ),
            (
                "macOS Golden Gate (27)",
                "macos-27",
                "Beta releases, window management, external display issues, and system tweaks.",
                "os",
                "#2c6e63",
                2,
            ),
            (
                "Rust & Systems Dev",
                "rust-systems",
                "Axum, SQLite FTS5, async runtimes, Swift/Rust FFI, and low-overhead web backends.",
                "code",
                "#9a4e1c",
                3,
            ),
            (
                "AI, Agents & Local LLMs",
                "ai-llms",
                "Gemini 4, GPT-6.1 API migrations, local Apple Silicon inference, and coding workflows.",
                "ai",
                "#5b4b8a",
                4,
            ),
            (
                "Mac Apps & Showcases",
                "mac-apps",
                "Indie native Swift software, developer releases, desk setups, and daily utilities.",
                "apps",
                "#336644",
                5,
            ),
        ];
        for (name, slug, desc, icon, color, order) in categories {
            conn.execute(
                "INSERT INTO categories (name, slug, description, icon, accent_color, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![name, slug, desc, icon, color, order],
            )?;
        }

        let insert_thread = |cat_id: i64,
                             author_id: i64,
                             title: &str,
                             prefix: Option<&str>,
                             prefix_color: &str,
                             views: i64,
                             hours_ago: i64,
                             is_pinned: bool,
                             is_wiki: bool,
                             posts: Vec<(i64, &str, i64, i64, i64)>|
         -> Result<()> {
            let created = now - Duration::hours(hours_ago);
            let slug = slugify(title);
            let reply_count = (posts.len() as i64).saturating_sub(1);
            let total_reactions: i64 = posts.iter().map(|p| p.2 + p.3 + p.4).sum();
            let last_poster_id = posts.last().map(|p| p.0).unwrap_or(author_id);
            let last_post_at = if reply_count > 0 {
                now - Duration::minutes((hours_ago * 7).min(180))
            } else {
                created
            };

            conn.execute(
                "INSERT INTO threads (
                    category_id, author_id, title, slug, prefix, prefix_color,
                    view_count, reply_count, reaction_count, is_pinned, is_wiki,
                    created_at, last_post_at, last_poster_id
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    cat_id,
                    author_id,
                    title,
                    slug,
                    prefix,
                    prefix_color,
                    views,
                    reply_count,
                    total_reactions,
                    if is_pinned { 1 } else { 0 },
                    if is_wiki { 1 } else { 0 },
                    created.to_rfc3339(),
                    last_post_at.to_rfc3339(),
                    last_poster_id
                ],
            )?;
            let thread_id = conn.last_insert_rowid();
            let mut combined_body = String::new();

            for (idx, (uid, md, likes, loves, insightful)) in posts.iter().enumerate() {
                let p_num = (idx + 1) as i64;
                let p_time = if idx == 0 {
                    created
                } else {
                    created + Duration::minutes((idx as i64) * 24)
                };
                let safe_html = render_safe_markdown(md);
                conn.execute(
                    "INSERT INTO posts (thread_id, author_id, post_number, body_md, body_html, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![thread_id, uid, p_num, md, safe_html, p_time.to_rfc3339()],
                )?;
                let post_id = conn.last_insert_rowid();
                for (kind, cnt) in [("like", *likes), ("love", *loves), ("insight", *insightful)] {
                    if cnt > 0 {
                        conn.execute(
                            "INSERT INTO post_reactions (post_id, kind, count) VALUES (?1, ?2, ?3)",
                            params![post_id, kind, cnt],
                        )?;
                    }
                }
                combined_body.push_str(md);
                combined_body.push('\n');
            }

            conn.execute(
                "INSERT INTO threads_fts (thread_id, title, body) VALUES (?1, ?2, ?3)",
                params![thread_id, title, combined_body],
            )?;
            Ok(())
        };

        // 1. Pinned Architecture Thread
        insert_thread(
            3,
            1,
            "Building a Classic High-Density Forum Engine from Scratch in Rust (Axum + Askama + SQLite)",
            Some("Rust"),
            "#9a4e1c",
            1240,
            5,
            true,
            true,
            vec![
                (
                    1,
                    "Started building this forum engine as a clean-room experiment in pure **Rust** to see how fast a traditional, readable, high-density community site can feel without megabytes of frontend JavaScript.\n\nCurrent stack:\n- **Axum 0.8** for routing and middleware\n- **Askama** for compile-time checked server-side HTML templates\n- **SQLite (WAL + FTS5)** compiled directly into the binary for instant full-text search\n- **HTMX** strictly for progressive touches (hover previews, reactions, quick replies)\n\nTry hovering any thread title on Trending, clicking **Sort by reaction score** above, or hitting **Quote** on a post below.",
                    18,
                    7,
                    9,
                ),
                (
                    2,
                    "> **karacocukk said:**\n> Started building this forum engine as a clean-room experiment in pure Rust to see how fast a traditional, readable, high-density community site can feel.\n\nSub-millisecond HTML renders with ~15 MB RAM usage feels refreshing after dealing with 800 KB DOM payloads on legacy PHP forums.\n\n```rust\nlet score = (replies * 2.5 + reactions * 1.8 + views * 0.04)\n    / (age_hours + 2.0).powf(1.45);\n```\n\nOnce you get used to compile-time Askama templates plus SQLite WAL, going back to heavy SPA hydration feels noticeably sluggish.",
                    11,
                    4,
                    6,
                ),
                (
                    4,
                    "Surfacing unanswered threads inline inside the Trending list is genuinely one of the best forum UX patterns around. Most boards hide zero-reply questions on page 3 where nobody ever sees them.",
                    7,
                    2,
                    3,
                ),
            ],
        )?;

        // 2. MacBook Neo RAM Thread
        insert_thread(
            1,
            3,
            "I RAM-Tested My $599 Cyber Monday MacBook Neo (8GB vs 16GB M5 Air Real Swap Data)",
            Some("MacBook Neo"),
            "#1d5fa7",
            892,
            3,
            false,
            false,
            vec![
                (
                    3,
                    "Picked up the **$599 MacBook Neo** over the weekend specifically to measure how 8GB of unified memory holds up under **macOS Golden Gate 27.2.1**.\n\n| Workload | Memory Pressure | Swap Used | Feel |\n| :--- | :--- | :---: | :--- |\n| Safari (15 tabs) + Mail + Notes | Green | 0.2 GB | Instant |\n| Chrome (20 tabs) + Slack + Spotify | Yellow | 3.8 GB | Occasional stutter |\n| Xcode + Docker + VS Code | Red | 7.4 GB | Unusable for daily dev |\n\nWith lightweight native Swift apps and Safari, $599 is surprisingly snappy. Stack Electron wrappers and 8GB hits swap fast.",
                    24,
                    8,
                    11,
                ),
                (
                    5,
                    "> **apple_silicon_guy said:**\n> With lightweight native Swift apps and Safari, $599 is surprisingly snappy. Stack Electron wrappers and 8GB hits swap fast.\n\nMoving Slack and Discord to Safari Web Apps alone saved me ~1.4 GB of RAM on my travel laptop. Native utilities make an 8GB Mac feel completely different.",
                    13,
                    5,
                    4,
                ),
                (
                    2,
                    "For anyone compiling Rust or running containers, stepping up to the **$999 M5 MacBook Air (16GB/512GB)** is worth every dollar. `cargo build --release` with LTO will chew through 8GB in ten seconds.",
                    9,
                    2,
                    6,
                ),
            ],
        )?;

        // 3. OpenAI Migration Thread
        insert_thread(
            4,
            6,
            "OpenAI GPT-5 & o3 API Shutdown Dec 11: Live Migration Benchmarks on GPT-6.1 Sol & Terra",
            Some("AI & API"),
            "#5b4b8a",
            640,
            4,
            false,
            true,
            vec![
                (
                    6,
                    "Quick migration sheet for everyone auditing repos before **December 11, 2026** when `gpt-5`, `gpt-5-mini`, `gpt-5-nano`, and `o3` stop responding:\n\n- `gpt-5` / `o3` -> **`gpt-6.1-sol`**\n- `gpt-5-mini` -> **`gpt-6.1-terra`**\n- `gpt-5-nano` -> **`gpt-6-luna`**\n- `gpt-5-pro` / `o3-pro` -> Responses API with `\"reasoning\": {\"mode\": \"pro\"}`\n\nWe measured ~18% lower p95 latency on `gpt-6.1-terra` in structured JSON extraction pipelines.",
                    16,
                    5,
                    9,
                ),
                (
                    4,
                    "Good reminder to check CI secrets and background cron jobs too. Found two forgotten billing scripts still pinned to `gpt-5-mini-2025-08-07`.",
                    8,
                    1,
                    3,
                ),
            ],
        )?;

        // 4. Developer Showcase Thread
        insert_thread(
            5,
            1,
            "[Developer] NeoTiler v2.4.3: Native Swift Window Manager with Live Dock Previews & Snap Zones",
            Some("Developer"),
            "#336644",
            518,
            6,
            false,
            false,
            vec![
                (
                    1,
                    "Just shipped **NeoTiler v2.4.3** for macOS 13 through macOS 27 Golden Gate.\n\nBuilt in pure Swift/AppKit (~25 MB universal binary, no Electron, no telemetry) for anyone missing Windows taskbar hover previews, custom multi-monitor snap zones, and visual Cmd+Tab window switching on Apple Silicon.\n\n- Live Dock window previews on hover\n- Custom magnetic snap zones and saved workspaces\n- Classic SizeUp multi-display shortcuts (`Ctrl+Opt+Cmd+Arrows`) out of the box\n- Permanent offline license verification added in v2.4.3",
                    21,
                    9,
                    5,
                ),
                (
                    3,
                    "The SizeUp multi-display shortcut mapping saved years of muscle memory on my dual Studio Display desk. Zero flicker moving windows across monitors.",
                    10,
                    3,
                    2,
                ),
            ],
        )?;

        // 5. UNANSWERED Thread #1
        insert_thread(
            2,
            7,
            "3rd External Monitor Randomly Drops to 30Hz After Updating to macOS Golden Gate 27.2.1?",
            Some("Bug"),
            "#b91c1c",
            74,
            2,
            false,
            false,
            vec![(
                7,
                "Updated my 14-inch M6 MacBook Pro to **macOS 27.2.1** last night and now my third display over a Thunderbolt 5 dock wakes from sleep locked at 30Hz until I unplug and replug the cable.\n\nHas anyone found a BetterDisplay or `defaults write` workaround without downgrading?",
                3,
                0,
                1,
            )],
        )?;

        // 6. SQLite vs Postgres Thread
        insert_thread(
            3,
            2,
            "SQLite WAL + FTS5 vs PostgreSQL in 2026: How Far Can Single-Node Rust Actually Scale?",
            Some("Benchmarks"),
            "#9a4e1c",
            485,
            8,
            false,
            false,
            vec![
                (
                    2,
                    "Benchmarked an Axum + `rusqlite` WAL server on a single 4-vCPU box with 250,000 forum posts indexed in **FTS5**.\n\n- **p50 full-text search:** 0.8 ms\n- **p99 thread page SSR:** 2.4 ms\n- **RAM footprint under 500 concurrent readers:** 34 MB\n\nUntil you genuinely need multi-region write primaries, SQLite in WAL mode eliminates an entire layer of network latency and ops overhead.",
                    19,
                    6,
                    8,
                ),
                (
                    5,
                    "Litestream continuous replication to object storage basically solved the backup story too. Single-file simplicity with point-in-time recovery.",
                    12,
                    3,
                    3,
                ),
            ],
        )?;

        // 7. RecoveryOS PSA
        insert_thread(
            2,
            5,
            "PSA: macOS Golden Gate 27.2.1 RecoveryOS Blocks Downgrading Back to 27.1 Without DFU",
            Some("PSA"),
            "#b45309",
            412,
            9,
            false,
            false,
            vec![
                (
                    5,
                    "Before installing the **27.2.1** update on a primary work Mac, note that the bundled RecoveryOS firmware update rejects standard USB installer downgrades to 27.1 unless you run a full DFU revive from a second Mac.",
                    14,
                    2,
                    6,
                ),
                (
                    3,
                    "Good heads-up. Always wait 48 hours on production Apple Silicon machines unless there is an active zero-day security patch.",
                    6,
                    1,
                    1,
                ),
            ],
        )?;

        // 8. UNANSWERED Thread #2
        insert_thread(
            3,
            4,
            "Best Pattern for Live SSE Notifications in Axum 0.8 Without Pulling in Redis?",
            Some("Question"),
            "#1d5fa7",
            58,
            1,
            false,
            false,
            vec![(
                4,
                "For a single-binary Rust forum using **Axum 0.8**, is `tokio::sync::broadcast::channel` stored inside `AppState` the cleanest way to push live reply alerts over SSE (`axum::response::Sse`)?\n\nCurious how folks handle `RecvError::Lagged` cleanly when a Safari tab sleeps on macOS.",
                2,
                0,
                2,
            )],
        )?;

        // 9. Advent of Code 2026
        insert_thread(
            3,
            5,
            "Advent of Code 2026 Starts Dec 1 (12-Day Format): Which Language Are You Picking?",
            Some("AoC 2026"),
            "#336644",
            365,
            7,
            false,
            false,
            vec![
                (
                    5,
                    "With Advent of Code sticking to the **12-day format** and private leaderboards only, I am doing all 24 stars in **Rust** this year with AI autocomplete turned off.\n\nDrop your language pick and repo setup below.",
                    15,
                    4,
                    3,
                ),
                (
                    2,
                    "Rust with `criterion` benchmarks for every day. Goal is total runtime under 15ms for all 12 days combined on M6 Pro.",
                    11,
                    3,
                    2,
                ),
            ],
        )?;

        Ok(())
    }

    pub fn get_stats(&self) -> Result<ForumStats> {
        let conn = self.conn.lock().unwrap();
        let total_threads: i64 = conn.query_row("SELECT COUNT(*) FROM threads", [], |r| r.get(0))?;
        let total_posts: i64 = conn.query_row("SELECT COUNT(*) FROM posts", [], |r| r.get(0))?;
        let total_users: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        let unanswered_threads: i64 =
            conn.query_row("SELECT COUNT(*) FROM threads WHERE reply_count = 0", [], |r| r.get(0))?;
        Ok(ForumStats {
            total_threads,
            total_posts,
            total_users,
            unanswered_threads,
        })
    }

    pub fn list_categories(&self) -> Result<Vec<Category>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "
            SELECT
                c.id, c.name, c.slug, c.description, c.icon, c.accent_color,
                (SELECT COUNT(*) FROM threads t WHERE t.category_id = c.id) AS thread_count,
                (SELECT COUNT(*) FROM posts p JOIN threads t ON p.thread_id = t.id WHERE t.category_id = c.id) AS post_count,
                (SELECT t.title FROM threads t WHERE t.category_id = c.id ORDER BY t.last_post_at DESC LIMIT 1) AS latest_title,
                (SELECT t.slug || '.' || t.id FROM threads t WHERE t.category_id = c.id ORDER BY t.last_post_at DESC LIMIT 1) AS latest_slug,
                (SELECT t.last_post_at FROM threads t WHERE t.category_id = c.id ORDER BY t.last_post_at DESC LIMIT 1) AS latest_at,
                (SELECT u.username FROM threads t JOIN users u ON u.id = t.last_poster_id WHERE t.category_id = c.id ORDER BY t.last_post_at DESC LIMIT 1) AS latest_user
            FROM categories c
            ORDER BY c.sort_order ASC, c.id ASC
            ",
        )?;

        let rows = stmt.query_map([], |row| {
            let latest_slug: Option<String> = row.get(9)?;
            let latest_at: Option<String> = row.get(10)?;
            Ok(Category {
                id: row.get(0)?,
                name: row.get(1)?,
                slug: row.get(2)?,
                description: row.get(3)?,
                icon: row.get(4)?,
                accent_color: row.get(5)?,
                thread_count: row.get(6)?,
                post_count: row.get(7)?,
                latest_thread_title: row.get(8)?,
                latest_thread_url: latest_slug.map(|s| format!("/threads/{}/", s)),
                latest_post_ago: latest_at.map(|ts| format_ago(&ts)),
                latest_poster_name: row.get(11)?,
            })
        })?;

        rows.collect()
    }

    pub fn get_category_by_slug(&self, slug: &str) -> Result<Option<Category>> {
        let cats = self.list_categories()?;
        Ok(cats.into_iter().find(|c| c.slug == slug))
    }

    pub fn get_category_by_id(&self, id: i64) -> Result<Option<Category>> {
        let cats = self.list_categories()?;
        Ok(cats.into_iter().find(|c| c.id == id))
    }

    pub fn get_thread_canonical(&self, thread_id: i64) -> Result<Option<(i64, String)>> {
        let conn = self.conn.lock().unwrap();
        let res = conn.query_row(
            "SELECT id, slug FROM threads WHERE id = ?1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        match res {
            Ok(pair) => Ok(Some(pair)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn fetch_all_thread_summaries(&self, category_slug: Option<&str>) -> Result<Vec<ThreadSummary>> {
        let conn = self.conn.lock().unwrap();
        let sql = "
            SELECT
                t.id, t.title, t.slug, t.prefix, t.prefix_color,
                c.id, c.name, c.slug, c.icon, c.accent_color,
                u.username, u.initials, u.avatar_color,
                lp.username, lp.initials, lp.avatar_color,
                t.reply_count, t.view_count, t.reaction_count,
                t.created_at, t.last_post_at, t.is_pinned, t.is_wiki
            FROM threads t
            JOIN categories c ON t.category_id = c.id
            JOIN users u ON t.author_id = u.id
            JOIN users lp ON t.last_poster_id = lp.id
            WHERE (?1 IS NULL OR c.slug = ?1)
            ORDER BY t.is_pinned DESC, t.last_post_at DESC
        ";
        let mut stmt = conn.prepare(sql)?;
        let now = Utc::now();

        let rows = stmt.query_map(params![category_slug], |row| {
            let created_raw: String = row.get(19)?;
            let last_raw: String = row.get(20)?;
            let reply_count: i64 = row.get(16)?;
            let view_count: i64 = row.get(17)?;
            let reaction_count: i64 = row.get(18)?;
            let is_pinned = row.get::<_, i64>(21)? == 1;
            let is_wiki = row.get::<_, i64>(22)? == 1;

            let age_hours = parse_age_hours(&created_raw, now);
            let score = (reply_count as f64 * 2.5
                + reaction_count as f64 * 1.8
                + view_count as f64 * 0.04)
                / (age_hours + 2.0).powf(1.45);

            Ok(ThreadSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                slug: row.get(2)?,
                prefix: row.get(3)?,
                prefix_color: row.get(4)?,
                category_id: row.get(5)?,
                category_name: row.get(6)?,
                category_slug: row.get(7)?,
                category_icon: row.get(8)?,
                category_color: row.get(9)?,
                author_name: row.get(10)?,
                author_initials: row.get(11)?,
                author_color: row.get(12)?,
                last_poster_name: row.get(13)?,
                last_poster_initials: row.get(14)?,
                last_poster_color: row.get(15)?,
                reply_count,
                view_count,
                reaction_count,
                created_ago: format_ago(&created_raw),
                last_post_ago: format_ago(&last_raw),
                is_pinned,
                is_wiki,
                needs_reply_slot: false,
                trending_rank: None,
                trending_score: score,
            })
        })?;

        rows.collect()
    }

    pub fn list_trending(&self, category_slug: Option<&str>) -> Result<Vec<ThreadSummary>> {
        let all = self.fetch_all_thread_summaries(category_slug)?;

        let mut pinned = Vec::new();
        let mut active = Vec::new();
        let mut unanswered = Vec::new();

        for t in all {
            if t.is_pinned {
                pinned.push(t);
            } else if t.reply_count == 0 {
                unanswered.push(t);
            } else {
                active.push(t);
            }
        }

        active.sort_by(|a, b| {
            b.trending_score
                .partial_cmp(&a.trending_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        for (i, t) in active.iter_mut().enumerate() {
            t.trending_rank = Some(i + 1);
        }

        let mut feed = Vec::new();
        feed.extend(pinned);

        let mut u_iter = unanswered.into_iter();
        let mut inserted_active = 0usize;

        for t in active {
            feed.push(t);
            inserted_active += 1;
            if inserted_active == 3 || inserted_active == 7 {
                if let Some(mut u) = u_iter.next() {
                    u.needs_reply_slot = true;
                    feed.push(u);
                }
            }
        }
        for mut u in u_iter {
            u.needs_reply_slot = true;
            feed.push(u);
        }

        Ok(feed)
    }

    pub fn list_new_posts(&self) -> Result<Vec<ThreadSummary>> {
        self.fetch_all_thread_summaries(None)
    }

    pub fn list_unanswered(&self) -> Result<Vec<ThreadSummary>> {
        let all = self.fetch_all_thread_summaries(None)?;
        Ok(all
            .into_iter()
            .filter(|t| t.reply_count == 0)
            .map(|mut t| {
                t.needs_reply_slot = true;
                t
            })
            .collect())
    }

    pub fn list_wikiposts(&self) -> Result<Vec<ThreadSummary>> {
        let all = self.fetch_all_thread_summaries(None)?;
        Ok(all.into_iter().filter(|t| t.is_wiki).collect())
    }

    pub fn get_thread_and_posts(
        &self,
        thread_id: i64,
        sort_by_reactions: bool,
    ) -> Result<Option<(ThreadDetail, Vec<PostView>)>> {
        let conn = self.conn.lock().unwrap();
        let _ = conn.execute(
            "UPDATE threads SET view_count = view_count + 1 WHERE id = ?1",
            params![thread_id],
        );

        let mut t_stmt = conn.prepare(
            "
            SELECT
                t.id, t.title, t.slug, t.prefix, t.prefix_color,
                c.id, c.name, c.slug, u.username, t.author_id,
                t.view_count, t.reply_count, t.is_pinned, t.is_wiki, t.created_at
            FROM threads t
            JOIN categories c ON t.category_id = c.id
            JOIN users u ON t.author_id = u.id
            WHERE t.id = ?1
            ",
        )?;

        let mut rows = t_stmt.query(params![thread_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };

        let op_user_id: i64 = row.get(9)?;
        let created_raw: String = row.get(14)?;
        let mut thread = ThreadDetail {
            id: row.get(0)?,
            title: row.get(1)?,
            slug: row.get(2)?,
            prefix: row.get(3)?,
            prefix_color: row.get(4)?,
            category_id: row.get(5)?,
            category_name: row.get(6)?,
            category_slug: row.get(7)?,
            author_name: row.get(8)?,
            view_count: row.get(10)?,
            reply_count: row.get(11)?,
            is_pinned: row.get::<_, i64>(12)? == 1,
            is_wiki: row.get::<_, i64>(13)? == 1,
            created_display: format_ago(&created_raw),
            last_post_id: 0,
        };
        drop(rows);
        drop(t_stmt);

        let mut p_stmt = conn.prepare(
            "
            SELECT
                p.id, p.thread_id, p.post_number, p.author_id,
                u.username, u.initials, u.avatar_color, u.role_label, u.signature, u.created_at, u.post_count,
                p.body_md, p.body_html, p.created_at
            FROM posts p
            JOIN users u ON p.author_id = u.id
            WHERE p.thread_id = ?1
            ORDER BY p.post_number ASC
            ",
        )?;

        let raw_posts: Vec<(
            i64,
            i64,
            i64,
            i64,
            String,
            String,
            String,
            String,
            Option<String>,
            String,
            i64,
            String,
            String,
            String,
        )> = p_stmt
            .query_map(params![thread_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                    r.get(13)?,
                ))
            })?
            .collect::<Result<Vec<_>>>()?;

        let mut posts = Vec::with_capacity(raw_posts.len());
        for (
            pid,
            tid,
            pnum,
            uid,
            uname,
            init,
            color,
            role,
            sig,
            u_joined,
            uposts,
            body_md,
            body_html,
            created_at,
        ) in raw_posts
        {
            let reactions = load_post_reactions(&conn, pid)?;
            let total_reactions: i64 = reactions.iter().map(|r| r.count).sum();
            let is_recent = parse_age_hours(&created_at, Utc::now()) <= 3.0;
            thread.last_post_id = pid;
            posts.push(PostView {
                id: pid,
                thread_id: tid,
                post_number: pnum,
                author_name: uname,
                author_initials: init,
                author_color: color,
                author_role: role,
                author_signature: sig,
                author_joined: format_joined(&u_joined),
                author_posts: uposts,
                is_op: uid == op_user_id,
                body_html,
                quote_text: plain_snippet(&body_md, 180),
                created_ago: format_ago(&created_at),
                created_exact: format_exact(&created_at),
                is_recent,
                total_reactions,
                reaction_summary: format_reaction_summary(pid, total_reactions),
                reactions,
            });
        }

        if sort_by_reactions && posts.len() > 1 {
            // Keep OP (#1) first, sort remaining replies by total reaction score descending
            let op = posts.remove(0);
            posts.sort_by(|a, b| {
                b.total_reactions
                    .cmp(&a.total_reactions)
                    .then_with(|| a.post_number.cmp(&b.post_number))
            });
            posts.insert(0, op);
        }

        Ok(Some((thread, posts)))
    }

    pub fn get_thread_preview(&self, thread_id: i64) -> Result<Option<ThreadPreview>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "
            SELECT t.id, t.title, u.username, c.name, p.body_md, t.reply_count, t.view_count
            FROM threads t
            JOIN users u ON t.author_id = u.id
            JOIN categories c ON t.category_id = c.id
            JOIN posts p ON p.thread_id = t.id AND p.post_number = 1
            WHERE t.id = ?1
            ",
        )?;
        let mut rows = stmt.query(params![thread_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let md: String = row.get(4)?;
        Ok(Some(ThreadPreview {
            id: row.get(0)?,
            title: row.get(1)?,
            author_name: row.get(2)?,
            category_name: row.get(3)?,
            snippet: plain_snippet(&md, 220),
            reply_count: row.get(5)?,
            view_count: row.get(6)?,
        }))
    }

    pub fn react_to_post(&self, post_id: i64, kind: &str) -> Result<Vec<ReactionCount>> {
        let allowed = match kind {
            "like" | "love" | "insight" => kind,
            _ => "like",
        };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO post_reactions (post_id, kind, count) VALUES (?1, ?2, 1)
             ON CONFLICT(post_id, kind) DO UPDATE SET count = count + 1",
            params![post_id, allowed],
        )?;
        let thread_id: i64 =
            conn.query_row("SELECT thread_id FROM posts WHERE id = ?1", params![post_id], |r| r.get(0))?;
        conn.execute(
            "UPDATE threads SET reaction_count = reaction_count + 1 WHERE id = ?1",
            params![thread_id],
        )?;
        load_post_reactions(&conn, post_id)
    }

    pub fn add_reply(&self, thread_id: i64, author_name: &str, body_md: &str) -> Result<PostView> {
        let conn = self.conn.lock().unwrap();
        let user_id = ensure_user(&conn, author_name)?;
        let op_user_id: i64 = conn.query_row(
            "SELECT author_id FROM threads WHERE id = ?1",
            params![thread_id],
            |r| r.get(0),
        )?;
        let next_num: i64 = conn.query_row(
            "SELECT COALESCE(MAX(post_number), 0) + 1 FROM posts WHERE thread_id = ?1",
            params![thread_id],
            |r| r.get(0),
        )?;
        let now = Utc::now().to_rfc3339();
        let body_html = render_safe_markdown(body_md);

        conn.execute(
            "INSERT INTO posts (thread_id, author_id, post_number, body_md, body_html, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![thread_id, user_id, next_num, body_md, body_html, now],
        )?;
        let post_id = conn.last_insert_rowid();

        conn.execute(
            "UPDATE threads
             SET reply_count = reply_count + 1, last_post_at = ?1, last_poster_id = ?2
             WHERE id = ?3",
            params![now, user_id, thread_id],
        )?;
        conn.execute(
            "UPDATE users SET post_count = post_count + 1 WHERE id = ?1",
            params![user_id],
        )?;

        let title: String =
            conn.query_row("SELECT title FROM threads WHERE id = ?1", params![thread_id], |r| r.get(0))?;
        conn.execute(
            "INSERT INTO threads_fts (thread_id, title, body) VALUES (?1, ?2, ?3)",
            params![thread_id, title, body_md],
        )?;

        let (uname, init, color, role, sig, u_joined, uposts): (
            String,
            String,
            String,
            String,
            Option<String>,
            String,
            i64,
        ) = conn.query_row(
            "SELECT username, initials, avatar_color, role_label, signature, created_at, post_count FROM users WHERE id = ?1",
            params![user_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )?;

        let reactions = load_post_reactions(&conn, post_id)?;
        Ok(PostView {
            id: post_id,
            thread_id,
            post_number: next_num,
            author_name: uname,
            author_initials: init,
            author_color: color,
            author_role: role,
            author_signature: sig,
            author_joined: format_joined(&u_joined),
            author_posts: uposts,
            is_op: user_id == op_user_id,
            body_html,
            quote_text: plain_snippet(body_md, 180),
            created_ago: "Just now".to_string(),
            created_exact: format_exact(&now),
            is_recent: true,
            total_reactions: 0,
            reaction_summary: String::new(),
            reactions,
        })
    }

    pub fn create_thread(
        &self,
        category_id: i64,
        author_name: &str,
        title: &str,
        prefix: Option<&str>,
        body_md: &str,
        is_wiki: bool,
    ) -> Result<(i64, String)> {
        let conn = self.conn.lock().unwrap();
        let user_id = ensure_user(&conn, author_name)?;
        let slug = slugify(title);
        let now = Utc::now().to_rfc3339();
        let clean_prefix = prefix.map(|s| s.trim()).filter(|s| !s.is_empty());
        let prefix_color = match clean_prefix {
            Some("Bug") => "#b91c1c",
            Some("Developer") | Some("Show & Tell") => "#336644",
            Some("AI & API") => "#5b4b8a",
            Some("Benchmarks") | Some("Rust") => "#9a4e1c",
            Some("PSA") => "#b45309",
            _ => "#1d5fa7",
        };

        conn.execute(
            "INSERT INTO threads (
                category_id, author_id, title, slug, prefix, prefix_color,
                view_count, reply_count, reaction_count, is_pinned, is_wiki,
                created_at, last_post_at, last_poster_id
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, 0, ?7, ?8, ?8, ?2)",
            params![
                category_id,
                user_id,
                title.trim(),
                slug,
                clean_prefix,
                prefix_color,
                if is_wiki { 1 } else { 0 },
                now
            ],
        )?;
        let thread_id = conn.last_insert_rowid();
        let body_html = render_safe_markdown(body_md);

        conn.execute(
            "INSERT INTO posts (thread_id, author_id, post_number, body_md, body_html, created_at)
             VALUES (?1, ?2, 1, ?3, ?4, ?5)",
            params![thread_id, user_id, body_md, body_html, now],
        )?;
        conn.execute(
            "UPDATE users SET post_count = post_count + 1 WHERE id = ?1",
            params![user_id],
        )?;
        conn.execute(
            "INSERT INTO threads_fts (thread_id, title, body) VALUES (?1, ?2, ?3)",
            params![thread_id, title.trim(), body_md],
        )?;

        Ok((thread_id, slug))
    }

    pub fn search_fts(&self, query: &str) -> Result<Vec<SearchHit>> {
        let cleaned: Vec<String> = query
            .split_whitespace()
            .map(|tok| tok.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
            .filter(|s| !s.is_empty())
            .map(|s| format!("{}*", s))
            .collect();

        if cleaned.is_empty() {
            return Ok(Vec::new());
        }
        let fts_query = cleaned.join(" ");
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "
            SELECT DISTINCT t.id, t.title, t.slug, c.name, p.body_md, t.reply_count
            FROM threads_fts f
            JOIN threads t ON t.id = f.thread_id
            JOIN categories c ON c.id = t.category_id
            JOIN posts p ON p.thread_id = t.id AND p.post_number = 1
            WHERE threads_fts MATCH ?1
            ORDER BY bm25(threads_fts)
            LIMIT 8
            ",
        )?;

        let rows = stmt.query_map(params![fts_query], |r| {
            let md: String = r.get(4)?;
            Ok(SearchHit {
                thread_id: r.get(0)?,
                title: r.get(1)?,
                slug: r.get(2)?,
                category_name: r.get(3)?,
                snippet: plain_snippet(&md, 115),
                reply_count: r.get(5)?,
            })
        })?;

        rows.collect()
    }
}

fn ensure_user(conn: &Connection, raw_name: &str) -> Result<i64> {
    let uname = raw_name.trim();
    let final_name = if uname.is_empty() { "guest_dev" } else { uname };

    let existing: Result<i64> = conn.query_row(
        "SELECT id FROM users WHERE LOWER(username) = LOWER(?1)",
        params![final_name],
        |r| r.get(0),
    );
    if let Ok(id) = existing {
        return Ok(id);
    }

    let initials: String = final_name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    let initials = if initials.is_empty() {
        "GD".to_string()
    } else {
        initials
    };
    let palette = ["#2d5a8c", "#5b4b8a", "#2c6e63", "#336644", "#8c4a2d", "#7c3f58"];
    let color = palette[final_name.len() % palette.len()];

    conn.execute(
        "INSERT INTO users (username, initials, avatar_color, role_label, signature, post_count, created_at)
         VALUES (?1, ?2, ?3, 'Member', NULL, 0, ?4)",
        params![final_name, initials, color, Utc::now().to_rfc3339()],
    )?;
    Ok(conn.last_insert_rowid())
}

fn load_post_reactions(conn: &Connection, post_id: i64) -> Result<Vec<ReactionCount>> {
    let defs = [
        ("like", "👍", "Like"),
        ("love", "❤️", "Love"),
        ("insight", "💡", "Helpful"),
    ];
    let mut out = Vec::with_capacity(defs.len());
    for (kind, emoji, label) in defs {
        let count: i64 = conn
            .query_row(
                "SELECT count FROM post_reactions WHERE post_id = ?1 AND kind = ?2",
                params![post_id, kind],
                |r| r.get(0),
            )
            .unwrap_or(0);
        out.push(ReactionCount {
            kind: kind.to_string(),
            emoji: emoji.to_string(),
            label: label.to_string(),
            count,
        });
    }
    Ok(out)
}

pub fn format_reaction_summary(post_id: i64, total: i64) -> String {
    if total <= 0 {
        return String::new();
    }
    let pool = [
        "karacocukk",
        "oblec",
        "synth_coder",
        "apple_silicon_guy",
        "rust_async_fan",
        "prompt_crafter",
        "mac_switcher",
    ];
    let offset = (post_id.unsigned_abs() as usize) % pool.len();
    let pick = |i: usize| pool[(offset + i) % pool.len()];
    match total {
        1 => pick(0).to_string(),
        2 => format!("{} and {}", pick(0), pick(1)),
        3 => format!("{}, {} and {}", pick(0), pick(1), pick(2)),
        4 => format!("{}, {}, {} and 1 other person", pick(0), pick(1), pick(2)),
        n => format!("{}, {}, {} and {} others", pick(0), pick(1), pick(2), n - 3),
    }
}

fn parse_age_hours(rfc3339: &str, now: DateTime<Utc>) -> f64 {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|dt| (now - dt.with_timezone(&Utc)).num_minutes().max(1) as f64 / 60.0)
        .unwrap_or(24.0)
}

fn format_ago(rfc3339: &str) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(rfc3339) else {
        return "recently".to_string();
    };
    let diff = Utc::now() - dt.with_timezone(&Utc);
    let mins = diff.num_minutes();
    if mins < 1 {
        "A moment ago".to_string()
    } else if mins < 60 {
        format!("{} minutes ago", mins)
    } else if mins < 1440 {
        let h = mins / 60;
        if h == 1 {
            "1 hour ago".to_string()
        } else {
            format!("{} hours ago", h)
        }
    } else {
        let d = mins / 1440;
        if d == 1 {
            "Yesterday".to_string()
        } else {
            format!("{} days ago", d)
        }
    }
}

fn format_joined(rfc3339: &str) -> String {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|dt| dt.format("%b %Y").to_string())
        .unwrap_or_else(|_| "2026".to_string())
}

fn format_exact(rfc3339: &str) -> String {
    DateTime::parse_from_rfc3339(rfc3339)
        .map(|dt| dt.format("%b %d, %Y at %H:%M UTC").to_string())
        .unwrap_or_else(|_| rfc3339.to_string())
}
