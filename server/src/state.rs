//! What every route shares: the configuration, the two databases, the page assets and the small
//! in-memory registries. Cheap to clone (one Arc).

use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use axum::Router;

use crate::assets::Assets;
use crate::auth::Account;
use crate::changes::Via;
use crate::config::Config;
use crate::db::Db;
use crate::idle::Idle;

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

pub struct Inner {
    pub cfg: Config,
    /// akulavbox.db, with Trove's box/trove.db attached as `trove`.
    pub db: Db,
    /// Tick's own database (data/tasks/tasks.db).
    pub tasks: Db,
    pub assets: Arc<Assets>,
    pub idle: Arc<Idle>,
    pub via: Via,
    pub touches: crate::connector::tokens::Touches,
    /// When each native-app device was last marked as used.
    pub devices: crate::account::devices::Seen,
    /// Rung whenever Trove's files or folders, the download queue or Tick change: wakes long polls.
    pub bell: Arc<crate::trove::sync::Bell>,
    pub jobs: crate::trove::Jobs,
    pub login_limits: crate::limits::Limits,
    /// The finished router, for the AI connector's in-process calls into the apps' own routes.
    pub router: OnceLock<Router>,
}

impl Deref for AppState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl AppState {
    pub fn new(cfg: Config, db: Db, tasks: Db) -> Self {
        let assets = Arc::new(Assets::new(&cfg));
        let jobs = crate::trove::Jobs::new(&cfg);
        Self(Arc::new(Inner {
            cfg,
            db,
            tasks,
            assets,
            idle: Idle::new(),
            via: Via::default(),
            touches: crate::connector::tokens::Touches::default(),
            devices: crate::account::devices::Seen::default(),
            bell: Arc::new(crate::trove::sync::Bell::default()),
            jobs,
            login_limits: crate::limits::Limits::default(),
            router: OnceLock::new(),
        }))
    }

    /// A session token for the account (TOKEN_TTL).
    pub fn sign(&self, user: &Account) -> String {
        crate::auth::sign(&self.cfg.jwt_secret, user, i64::try_from(self.cfg.token_ttl.as_secs()).unwrap_or(i64::MAX))
    }

    /// A two-minute token that never leaves the server (the AI connector's calls into the apps).
    pub fn sign_short(&self, user: &Account) -> String {
        crate::auth::sign(&self.cfg.jwt_secret, user, 120)
    }
}
