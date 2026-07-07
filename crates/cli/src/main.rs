use std::process::ExitCode;

mod active_branch;
mod branch_event_row;
mod cli;
pub mod component;
mod config;
pub mod database;
pub mod event;
mod git;
mod heartbeat;
mod pal;
mod pal_demo;
#[cfg(test)]
mod pal_mock;
mod pal_real;
mod summary;
pub mod tracking_engine;
mod ui;

use cli::Cli;
use database::InMemoryDatabase;
use pal::PalHandle;
use pal_demo::PalDemo;
use pal_real::PalReal;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let use_demo = args.iter().any(|argument| argument == "--demo");
    args.retain(|argument| argument != "--demo");

    if use_demo {
        let pal = PalHandle::new(PalDemo::new(args));
        Cli::with_database_factory(pal, || Ok(Box::new(InMemoryDatabase::new()))).run()
    } else {
        let pal = PalHandle::new(PalReal::new());
        Cli::new(pal).run()
    }
}
