//! Dashboard pages and the built frontend assets embedded in the binary.

use axum::{
    Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use rust_embed::RustEmbed;
use serde_json::json;

use crate::{
    AppState, health,
    inertia::{Inertia, Shell},
};

#[derive(RustEmbed)]
#[folder = "../../apps/dashboard/dist"]
#[allow_missing = true]
struct Dist;

/// The document from the built dashboard, or a notice if it was not built.
pub fn shell() -> Shell {
    match Dist::get("index.html") {
        Some(index) => {
            let hash = index.metadata.sha256_hash();
            let version: String = hash[..8].iter().map(|b| format!("{b:02x}")).collect();
            Shell::new(&String::from_utf8_lossy(&index.data), &version)
        }
        None => Shell::new(
            "<!doctype html><title>suzzai</title><!--inertia-page-->\
             This build does not include the dashboard. Run <code>pnpm build</code> first.",
            "unbuilt",
        ),
    }
}

/// A document that loads the dashboard from a Vite dev server.
#[cfg(debug_assertions)]
pub fn dev_shell(vite_url: &str) -> Shell {
    let vite = vite_url.trim_end_matches('/');
    let mut shell = Shell::new(
        &format!(
            r#"<!doctype html><html lang="en"><head><meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>suzzai</title>
<script type="module" src="{vite}/@vite/client"></script>
<script type="module" src="{vite}/src/main.ts"></script>
</head><body><!--inertia-page--><div id="app"></div></body></html>"#
        ),
        "dev",
    );
    shell.uses_dev_server = true;
    shell
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(status))
        .route("/assets/{*path}", get(asset))
        .fallback(not_found)
}

async fn status(State(state): State<AppState>, inertia: Inertia) -> Response {
    let health = health::check(&state.db).await;
    inertia.render(
        "Status",
        json!({ "health": health, "version": env!("CARGO_PKG_VERSION") }),
    )
}

async fn not_found(inertia: Inertia) -> Response {
    (StatusCode::NOT_FOUND, inertia.render("NotFound", json!({}))).into_response()
}

async fn asset(Path(path): Path<String>) -> Response {
    match Dist::get(&format!("assets/{path}")) {
        Some(file) => (
            [
                (header::CONTENT_TYPE, file.metadata.mimetype()),
                // Vite puts a content hash in these file names.
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            file.data,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
