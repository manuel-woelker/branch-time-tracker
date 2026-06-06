use std::process::ExitCode;

mod cli;
mod config;
pub mod database;
pub mod event;
mod git;
mod pal;
#[cfg(test)]
mod pal_mock;
mod pal_real;
pub mod tracking_engine;

use cli::Cli;
use pal::PalHandle;
use pal_real::PalReal;

fn main() -> ExitCode {
    let pal = PalHandle::new(PalReal::new());
    Cli::new(pal).run()
}
