//! The AI connector: lets an AI app (Claude, …) work with an account's apps over MCP, with per-app
//! read or write access granted by a token (made on /connect, or through OAuth).

pub mod routes;
pub mod tokens;
pub mod tools;

pub use routes::{open_cors, router};
