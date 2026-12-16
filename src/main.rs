use neo_forum::{build_router, db::Db, ops, AppState};
use std::net::SocketAddr;

struct Config {
    bind_addr: String,
    db_path: String,
    uploads_dir: Option<String>,
    base_path: String,
}

impl Config {
    fn from_env() -> Self {
        let bind_addr = std::env::var("NEOFORUM_BIND")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "127.0.0.1:8080".into());
        let db_path = std::env::var("NEOFORUM_DB")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "neo_forum.db".into());
        let base_path = std::env::var("NEOFORUM_BASE_PATH")
            .ok()
            .map(|v| neo_forum::normalize_base_path(&v))
            .unwrap_or_default();
        let uploads_dir = std::env::var("NEOFORUM_UPLOADS_DIR")
            .ok()
            .filter(|v| !v.trim().is_empty());
        Self {
            bind_addr,
            db_path,
            uploads_dir,
            base_path,
        }
    }
}

fn print_usage() {
    println!(
        "NeoForum CLI\n\n\
         Usage:\n\
         \x20 neo_forum [serve]                     Start the HTTP forum server\n\
         \x20 neo_forum backup <out.tar.gz|out.db>  Create a verified full archive (DB + uploads) or SQLite-only backup\n\
         \x20 neo_forum restore <in.tar.gz|in.db>   Verify and restore a full archive or SQLite backup (saves a rollback copy)\n\
         \x20 neo_forum doctor                      Check SQLite integrity, schema version, counts, and uploads directory\n\
         \x20 neo_forum --help                      Show this help message\n\n\
         Environment variables:\n\
         \x20 NEOFORUM_BIND                  Bind address (default: 127.0.0.1:8080)\n\
         \x20 NEOFORUM_DB                    SQLite database path (default: neo_forum.db)\n\
         \x20 NEOFORUM_UPLOADS_DIR           Optional persistent image directory (default: beside database)\n\
         \x20 NEOFORUM_BASE_PATH             Optional subfolder mount path (e.g. /social)\n\
         \x20 NEOFORUM_COOKIE_SECURE=1       Enable Secure cookies and HSTS behind HTTPS\n\
         \x20 NEOFORUM_TRUST_PROXY=1         Trust X-Forwarded-For / X-Real-IP behind a reverse proxy"
    );
}

#[tokio::main]
async fn main() {
    let config = Config::from_env();
    let args: Vec<String> = std::env::args().skip(1).collect();

    if let Some(cmd) = args.first().map(String::as_str) {
        match cmd {
            "-h" | "--help" | "help" => {
                print_usage();
                return;
            }
            "backup" => {
                let Some(dest) = args.get(1) else {
                    eprintln!("Usage: neo_forum backup <output.tar.gz|output.db>");
                    std::process::exit(2);
                };
                if ops::is_bundle_path(dest) {
                    let uploads_dir =
                        ops::resolve_uploads_dir(&config.db_path, config.uploads_dir.as_deref());
                    match ops::backup_bundle(&config.db_path, &uploads_dir, dest) {
                        Ok(summary) => {
                            println!(
                                "Full backup archive verified and written to {} (DB: {} bytes, uploads: {} files / {} bytes)",
                                summary.archive_path.display(),
                                summary.db_bytes,
                                summary.upload_files,
                                summary.upload_bytes
                            );
                            return;
                        }
                        Err(err) => {
                            eprintln!("Full backup failed: {err}");
                            std::process::exit(1);
                        }
                    }
                }
                match ops::backup_database(&config.db_path, dest) {
                    Ok(path) => {
                        println!("Backup verified and written to {}", path.display());
                        return;
                    }
                    Err(err) => {
                        eprintln!("Backup failed: {err}");
                        std::process::exit(1);
                    }
                }
            }
            "restore" => {
                let Some(src) = args.get(1) else {
                    eprintln!("Usage: neo_forum restore <backup.tar.gz|backup.db>");
                    std::process::exit(2);
                };
                if ops::is_bundle_path(src) {
                    let uploads_dir =
                        ops::resolve_uploads_dir(&config.db_path, config.uploads_dir.as_deref());
                    match ops::restore_bundle(src, &config.db_path, &uploads_dir) {
                        Ok(summary) => {
                            println!(
                                "Database and {} uploaded files restored cleanly to {} and {}",
                                summary.restored_upload_files,
                                config.db_path,
                                uploads_dir.display()
                            );
                            if let Some(bak) = summary.safety_backup {
                                println!("Previous state saved to {}", bak.display());
                            }
                            return;
                        }
                        Err(err) => {
                            eprintln!("Full restore failed: {err}");
                            std::process::exit(1);
                        }
                    }
                }
                match ops::restore_database(src, &config.db_path) {
                    Ok(safety) => {
                        println!("Database restored cleanly to {}", config.db_path);
                        if let Some(bak) = safety {
                            println!("Previous database saved to {}", bak.display());
                        }
                        return;
                    }
                    Err(err) => {
                        eprintln!("Restore failed: {err}");
                        std::process::exit(1);
                    }
                }
            }
            "doctor" => match ops::run_doctor(&config.db_path) {
                Ok(report) => {
                    let uploads_dir =
                        ops::resolve_uploads_dir(&config.db_path, config.uploads_dir.as_deref());
                    let (upload_files, upload_bytes) = ops::uploads_summary(&uploads_dir);
                    println!("Database:       {}", config.db_path);
                    println!(
                        "Uploads dir:    {} ({} files, {} bytes)",
                        uploads_dir.display(),
                        upload_files,
                        upload_bytes
                    );
                    println!("Integrity:      {}", report.integrity);
                    println!("Journal mode:   {}", report.journal_mode);
                    println!("Schema version: v{}", report.schema_version);
                    println!("Admins:         {}", report.admin_count);
                    println!("Categories:     {}", report.category_count);
                    println!("Threads:        {}", report.thread_count);
                    println!("Posts:          {}", report.post_count);
                    println!("Users:          {}", report.user_count);
                    println!("Open reports:   {}", report.open_reports);
                    if report.integrity != "ok" {
                        std::process::exit(1);
                    }
                    return;
                }
                Err(err) => {
                    eprintln!("Doctor check failed: {err}");
                    std::process::exit(1);
                }
            },
            "serve" => {}
            other => {
                eprintln!("Unknown command: {other}\n");
                print_usage();
                std::process::exit(2);
            }
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "neo_forum=info".into()),
        )
        .init();

    let db = Db::open(&config.db_path).expect("Failed to initialize SQLite database");
    if let Err(err) = db.prune_expired_mail_logs() {
        tracing::warn!(
            ?err,
            "failed to prune expired mail delivery logs on startup"
        );
    }
    let mut state = AppState::with_config(db, config.db_path.clone(), config.bind_addr.clone());
    if let Some(uploads_dir) = config.uploads_dir {
        state = state.with_uploads_dir(uploads_dir);
    }
    let state = state.with_base_path(&config.base_path);
    let flush_state = state.clone();
    let app = build_router(state);

    let view_flusher = tokio::spawn({
        let flush_state = flush_state.clone();
        async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(20));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            interval.tick().await;
            let mut ticks: u64 = 0;
            loop {
                interval.tick().await;
                ticks = ticks.wrapping_add(1);
                let state = flush_state.clone();
                let prune_mail_logs = ticks.is_multiple_of(180);
                match tokio::task::spawn_blocking(move || {
                    state.flush_pending_views()?;
                    if prune_mail_logs {
                        let _ = state.prune_expired_mail_logs()?;
                    }
                    Ok::<(), rusqlite::Error>(())
                })
                .await
                {
                    Ok(Ok(())) => {}
                    Ok(Err(err)) => {
                        tracing::warn!(?err, "failed periodic background database maintenance");
                    }
                    Err(err) => {
                        tracing::warn!(
                            ?err,
                            "periodic background database maintenance task panicked"
                        );
                    }
                }
            }
        }
    });

    let listener = tokio::net::TcpListener::bind(&config.bind_addr)
        .await
        .unwrap_or_else(|err| panic!("Failed to bind {}: {}", config.bind_addr, err));
    tracing::info!(bind = %config.bind_addr, db = %config.db_path, base_path = %config.base_path, "NeoForum listening");
    println!("NeoForum running at http://{}", config.bind_addr);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .unwrap();

    view_flusher.abort();
    if let Err(err) = flush_state.flush_pending_views() {
        tracing::warn!(
            ?err,
            "failed final flush of buffered thread views on shutdown"
        );
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sigterm) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sigterm.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("shutdown signal received, flushing buffered views");
}
