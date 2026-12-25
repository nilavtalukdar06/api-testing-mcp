mod compat;
mod db;
mod error;
mod models;
mod schemas;
mod security;
mod server;
mod services;
mod tools;

use error::Result;

fn main() {
    if let Err(error) = start() {
        eprintln!("api-testing-mcp could not start: {error}");
        std::process::exit(1);
    }
    std::process::exit(0);
}

fn start() -> Result<()> {
    db::init()?;
    services::runs::runner::cancel_abandoned_runs()?;
    server::run()
}
