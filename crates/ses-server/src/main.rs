use std::sync::Arc;

use ses_graph::GraphDb;
use ses_server::config::Config;
use tracing_subscriber::EnvFilter;

/// Counts memory, so that a file's reader can be held to a limit. The server
/// itself has none.
#[global_allocator]
static HEAP: cap::Cap<std::alloc::System> = cap::Cap::new(std::alloc::System, usize::MAX);

fn main() {
    // Before anything is set up: a file's reader is only that (ADR 0223).
    if ses_file_read::serve(&HEAP) {
        return;
    }
    start();
}

#[tokio::main]
async fn start() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info")),
        )
        .init();

    if let Err(message) = run().await {
        eprintln!("ses-server: {message}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let config = Config::from_env()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("migrate") {
        // Run with the server stopped: the database is opened directly.
        let dry_run = args.iter().any(|a| a == "--dry-run");
        let data_dir = config.data_dir.clone();
        let out = tokio::task::spawn_blocking(move || ses_server::migrate::run(&data_dir, dry_run))
            .await
            .map_err(|e| e.to_string())??;
        print!("{out}");
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("keys") {
        // Also with the server stopped.
        let out = tokio::task::spawn_blocking(move || {
            ses_server::keys::run(&config, &args[1..], &mut std::io::stdin().lock())
        })
        .await
        .map_err(|e| e.to_string())??;
        print!("{out}");
        return Ok(());
    }
    if let Some("files" | "backup" | "restore") = args.first().map(String::as_str) {
        // Also with the server stopped.
        let out = tokio::task::spawn_blocking(move || ses_server::files::run(&config, &args))
            .await
            .map_err(|e| e.to_string())??;
        print!("{out}");
        return Ok(());
    }
    std::fs::create_dir_all(&config.data_dir).map_err(|e| {
        format!(
            "cannot create data directory {}: {e}",
            config.data_dir.display()
        )
    })?;

    if config.auth_disabled {
        eprintln!(
            "Auth bypass on (debug/loopback or SES_AUTH_DISABLED). \
             Every request is the first administrator. Set SES_AUTH_DISABLED=0 to require sign-in."
        );
    }

    let (key, recovery) = ses_server::keys::for_start(&config)?;
    let data_dir = config.data_dir.clone();
    let graph = tokio::task::spawn_blocking(move || GraphDb::open_with(&data_dir, key.as_ref()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| {
            format!(
                "cannot open the database at {}: {e}",
                config.data_dir.display()
            )
        })?;

    if let Some(code) = recovery {
        println!("\n  First run: the ledger is encrypted.\n{}", ses_server::keys::keep(&code));
    }

    let graph = Arc::new(graph);
    let blobs = {
        let (graph, config) = (graph.clone(), config.clone());
        tokio::task::spawn_blocking(move || ses_server::files::for_start(&graph, &config))
            .await
            .map_err(|e| e.to_string())??
    };
    let derived = ses_server::files::derived_for(&blobs, &config)?;
    let app = ses_server::build(
        graph,
        Arc::new(blobs),
        config.company.clone(),
        config.auth_disabled,
    )
    .map_err(|e| e.to_string())?;

    let admin_email = config.admin_email.clone();
    let admin_password = config.admin_password.clone();
    let auth = app.auth.clone();
    let boot = tokio::task::spawn_blocking(move || auth.ensure_admin(&admin_email, admin_password))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("cannot create the first administrator: {e}"))?;
    if let Some(boot) = boot {
        match boot.generated_password {
            Some(password) => {
                println!("\n  First run: created administrator account");
                println!("    email:    {}", boot.email);
                println!("    password: {password}");
                println!("  Sign in and change it now; this is shown only once.\n");
            }
            None => println!("First run: created administrator {}", boot.email),
        }
    }

    // A server that cannot read inside files still serves them.
    let library = app.library.clone();
    let reading = tokio::task::spawn_blocking(move || {
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        let reader = ses_file_read::Apart { program, limits: Default::default() };
        library.read_files(Box::new(reader), Box::new(derived)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?;
    if let Err(e) = reading {
        tracing::warn!("search inside files is off: {e}");
    }

    let listener = tokio::net::TcpListener::bind(config.addr)
        .await
        .map_err(|e| format!("cannot listen on {}: {e}", config.addr))?;
    tracing::info!("SES server listening on http://{}", config.addr);
    axum::serve(listener, app.router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            tracing::info!("shutting down");
        })
        .await
        .map_err(|e| e.to_string())
}
