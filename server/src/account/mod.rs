//! AkulavBox itself, around the apps: signing in, the pages (launcher, Admin console, settings,
//! profile, AI connectors), the account's own routes and the Admin console's.

pub mod admin;
pub mod devices;
pub mod hub;
pub mod login;
pub mod server;
pub mod user;

use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::{delete, get, patch, post};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    let mut r = Router::new()
        // pages
        .route("/", get(hub::launcher))
        .route("/login", get(hub::login_page))
        .route("/admin", get(hub::admin_page))
        .route("/settings", get(hub::settings_page))
        .route("/profile", get(hub::profile_page))
        .route("/connect", get(hub::connect_page))
        .route("/oauth/authorize", get(hub::authorize_page))
        .route("/box", get(hub::box_redirect))
        // Trove's page was also /index.html before the launcher took "/"
        .route("/index.html", get(hub::box_redirect))
        .route("/box/", get(hub::trove_page))
        .route("/box/manifest.webmanifest", get(hub::trove_manifest))
        .route("/hub/vendor/{file}", get(hub::vendor))
        // signing in and the session
        .route("/api/health", get(login::health))
        .route("/api/login", post(login::login))
        .route("/api/apps/catalog", get(hub::catalog))
        .route("/api/session", post(hub::session_cookie))
        .route("/api/session/resume", post(hub::resume))
        .route("/api/session/me", get(hub::me))
        .route("/api/session/avatar", get(hub::avatar))
        .route("/api/logout", post(hub::logout))
        .route("/api/apps", get(hub::apps))
        // native apps: what this server is, device sign-ins
        .route("/api/server", get(server::info))
        .route("/.well-known/akulavbox", get(server::info))
        .route("/api/auth/token", post(devices::sign_in))
        .route("/api/auth/refresh", post(devices::refresh))
        .route("/api/auth/revoke", post(devices::revoke))
        .route("/api/devices", get(devices::list))
        .route("/api/devices/{id}", patch(devices::rename).delete(devices::remove))
        // the account
        .route("/api/user/profile", get(user::profile).patch(user::set_profile))
        .route("/api/user/settings", patch(user::settings))
        .route("/api/user/password", patch(user::password))
        .route("/api/user/username", patch(user::username))
        .route("/api/user/signout-others", post(user::signout_others))
        .route("/api/user/activity", get(user::recent))
        // the Admin console
        .route("/api/admin/console", get(admin::console))
        .route("/api/admin/users", get(admin::users).post(admin::create_user))
        .route("/api/admin/users/{id}", delete(admin::delete_user))
        .route("/api/admin/users/{id}/username", patch(admin::rename_user))
        .route("/api/admin/users/{id}/password", patch(admin::reset_password))
        .route("/api/admin/users/{id}/quota", patch(admin::set_quota))
        .route("/api/admin/users/{id}/role", patch(admin::set_role))
        .route("/api/admin/users/{id}/signout", post(admin::sign_out))
        .route("/api/admin/system", get(admin::system))
        .route("/api/admin/storage-check", get(admin::storage_check))
        .route("/api/admin/storage-check/clean", post(admin::storage_clean))
        .route("/api/admin/activity", get(admin::activity_log));
    // AkulavBox's icons and install manifest at the site's root
    for (url, file) in hub::BRAND_FILES {
        r = r.route(
            &format!("/{url}"),
            get(move |State(state): State<AppState>, headers: HeaderMap| async move { hub::brand_file(&state, &headers, file).await }),
        );
    }
    r
}
