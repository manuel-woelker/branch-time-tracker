use std::process::ExitCode;

mod branch_event_row;
mod cli;
pub mod component;
mod config;
pub mod database;
pub mod event;
mod git;
mod pal;
mod pal_demo;
#[cfg(test)]
mod pal_mock;
mod pal_real;
mod summary;
pub mod tracking_engine;
mod ui;

use cli::Cli;
use pal::PalHandle;
use pal_demo::PalDemo;
use pal_real::PalReal;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let use_demo = args.iter().any(|argument| argument == "--demo");
    args.retain(|argument| argument != "--demo");

    let pal = if use_demo {
        PalHandle::new(PalDemo::new(args))
    } else {
        PalHandle::new(PalReal::new())
    };

    Cli::new(pal).run()
}
