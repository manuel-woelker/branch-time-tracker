use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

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
use database::InMemoryDatabase;
use pal::PalHandle;
use pal_demo::PalDemo;
use pal_real::PalReal;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let use_demo = args.iter().any(|argument| argument == "--demo");
    args.retain(|argument| argument != "--demo");
    let shutdown_requested = Arc::new(AtomicBool::new(false));
    if args.is_empty() {
        register_shutdown_signal(Arc::clone(&shutdown_requested));
    }

    if use_demo {
        let pal = PalHandle::new(PalDemo::new(args));
        Cli::with_database_factory(pal, || Ok(Box::new(InMemoryDatabase::new())))
            .with_shutdown_requested(shutdown_requested)
            .run()
    } else {
        let pal = PalHandle::new(PalReal::new());
        Cli::new(pal)
            .with_shutdown_requested(shutdown_requested)
            .run()
    }
}

fn register_shutdown_signal(shutdown_requested: Arc<AtomicBool>) {
    use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGTERM};

    for (signal, name) in [(SIGTERM, "SIGTERM"), (SIGHUP, "SIGHUP"), (SIGINT, "SIGINT")] {
        if let Err(error) = signal_hook::flag::register(signal, Arc::clone(&shutdown_requested)) {
            eprintln!("warning: failed to register {name} handler: {error}");
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    #[test]
    fn sighup_requests_graceful_shutdown() {
        let shutdown_requested = Arc::new(AtomicBool::new(false));
        super::register_shutdown_signal(Arc::clone(&shutdown_requested));

        signal_hook::low_level::raise(signal_hook::consts::signal::SIGHUP)
            .expect("SIGHUP should raise");

        let deadline = Instant::now() + Duration::from_secs(1);
        while !shutdown_requested.load(Ordering::Relaxed) && Instant::now() < deadline {
            std::thread::yield_now();
        }

        assert!(shutdown_requested.load(Ordering::Relaxed));
    }
}
