use std::env;
use std::path::Path;
use std::process::ExitCode;

mod config;
mod pal;
#[cfg(test)]
mod pal_mock;
mod pal_real;

use config::Config;
use pal::PalHandle;
use pal_real::PalReal;

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();

    match args.as_slice() {
        [command, config_path] if command == "config" => print_config(config_path),
        [] => {
            println!("branch-time-tracker: no commands implemented yet");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: branch-time-tracker config <config-path>");
            ExitCode::FAILURE
        }
    }
}

fn print_config(config_path: impl AsRef<Path>) -> ExitCode {
    let pal = PalHandle::new(PalReal::new());

    match Config::load_from_path(&*pal, config_path) {
        Ok(config) => {
            for project in config.projects() {
                println!("{}\t{}", project.name(), project.path().display());
            }

            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
