use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;

use chrono::{DateTime, Utc};

use crate::active_branch::active_branches;
use crate::config::Config;
use crate::database::{DatabaseHandle, DatabaseResult, RedbDatabase};
use crate::event::BranchEvent;
use crate::git::{CurrentBranch, current_branch};
use crate::heartbeat::{read_heartbeat, write_heartbeat};
use crate::pal::{FileChangeEvent, FileWatcher, PalHandle};
use crate::tracking_engine::{EngineEvent, TrackingEngine, TrackingEngineResult};
use crate::ui::run_tracking_ui;

const DEFAULT_CONFIG_PATH: &str = "branch-time-tracker.toml";
const DEFAULT_DATABASE_PATH: &str = ".branch-time-tracker.redb";

#[derive(Clone)]
pub struct Cli {
    pal: PalHandle,
    database_factory: Arc<dyn Fn() -> DatabaseResult<DatabaseHandle> + Send + Sync>,
}

impl Cli {
    pub fn new(pal: PalHandle) -> Self {
        Self::with_database_factory(pal, || {
            Ok(Box::new(RedbDatabase::open(DEFAULT_DATABASE_PATH)?))
        })
    }

    pub fn with_database_factory(
        pal: PalHandle,
        database_factory: impl Fn() -> DatabaseResult<DatabaseHandle> + Send + Sync + 'static,
    ) -> Self {
        Self {
            pal,
            database_factory: Arc::new(database_factory),
        }
    }

    pub fn run(&self) -> ExitCode {
        let args = self.pal.args();

        match args.as_slice() {
            [command, config_path] if command == "config" => self.print_config(config_path),
            [command, repository_path] if command == "branch" => {
                self.print_current_branch(repository_path)
            }
            [command] if command == "now" => self.print_current_datetime(),
            [command, paths @ ..] if command == "watch" && !paths.is_empty() => {
                self.watch_files(paths)
            }
            [] => self.run_tracker(),
            _ => {
                self.write_stderr_line("usage: branch-time-tracker");
                self.write_stderr_line("       branch-time-tracker config <config-path>");
                self.write_stderr_line("       branch-time-tracker branch <repository-path>");
                self.write_stderr_line("       branch-time-tracker now");
                self.write_stderr_line("       branch-time-tracker watch <file-path>...");
                ExitCode::FAILURE
            }
        }
    }

    fn run_tracker(&self) -> ExitCode {
        let config = match Config::load_from_path(&*self.pal, DEFAULT_CONFIG_PATH) {
            Ok(config) => config,
            Err(error) => {
                self.write_stderr_line(&format!("error: {error}"));
                return ExitCode::FAILURE;
            }
        };

        if config.projects().is_empty() {
            self.write_stderr_line("error: no projects configured");
            return ExitCode::FAILURE;
        }

        let database = match (self.database_factory)() {
            Ok(database) => database,
            Err(error) => {
                self.write_stderr_line(&format!("error: failed to open database: {error}"));
                return ExitCode::FAILURE;
            }
        };

        let mut engine = TrackingEngine::new(database);
        let previous_heartbeat = match read_heartbeat(&*self.pal) {
            Ok(previous_heartbeat) => previous_heartbeat,
            Err(error) => {
                self.write_stderr_line(&format!("error: {error}"));
                return ExitCode::FAILURE;
            }
        };
        if let Some(previous_heartbeat) = previous_heartbeat
            && let Err(error) = write_recovered_end_events(&mut engine, previous_heartbeat)
        {
            self.write_stderr_line(&format!("error: {error}"));
            return ExitCode::FAILURE;
        }

        let engine_sender = engine.sender();
        let mut active_projects = Vec::new();

        for project in config.projects() {
            let branch_name = match self.current_branch_name(project.path()) {
                Ok(branch_name) => branch_name,
                Err(error) => {
                    self.write_stderr_line(&error);
                    return ExitCode::FAILURE;
                }
            };

            let event = match BranchEvent::start_watching(
                self.pal.current_datetime(),
                project.name(),
                &branch_name,
            ) {
                Ok(event) => event,
                Err(error) => {
                    self.write_stderr_line(&format!("error: {error}"));
                    return ExitCode::FAILURE;
                }
            };

            if engine_sender
                .send(EngineEvent::BranchEvent { event })
                .is_err()
            {
                self.write_stderr_line("error: tracking engine is not receiving events");
                return ExitCode::FAILURE;
            }

            let head_path = project.path().join(".git").join("HEAD");
            let active_project = match self.watch_project_head(
                project.name().to_owned(),
                project.path().to_path_buf(),
                head_path,
                branch_name,
                engine_sender.clone(),
            ) {
                Ok(watcher) => watcher,
                Err(error) => {
                    self.write_stderr_line(&format!("error: failed to watch project: {error}"));
                    return ExitCode::FAILURE;
                }
            };
            active_projects.push(active_project);
        }

        let ui_result = run_tracking_ui(
            &mut engine,
            || self.pal.current_datetime(),
            |datetime| write_heartbeat(&*self.pal, datetime),
        );
        stop_file_watchers(&mut active_projects);
        let shutdown_result =
            write_shutdown_events(&mut engine, &active_projects, self.pal.current_datetime());

        drop(active_projects);

        if let Err(error) = ui_result {
            self.write_stderr_line(&format!("error: {error}"));
            return ExitCode::FAILURE;
        }

        if let Err(error) = shutdown_result {
            self.write_stderr_line(&format!("error: {error}"));
            return ExitCode::FAILURE;
        }

        ExitCode::SUCCESS
    }

    fn watch_project_head(
        &self,
        project_name: String,
        project_path: PathBuf,
        head_path: PathBuf,
        initial_branch_name: String,
        engine_sender: crossbeam_channel::Sender<EngineEvent>,
    ) -> std::io::Result<ActiveWatchedProject> {
        let pal = PalHandle::from(&self.pal);
        let current_branch_name = Arc::new(Mutex::new(initial_branch_name));
        let callback_current_branch_name = Arc::clone(&current_branch_name);
        let callback_project_name = project_name.clone();

        let watcher = self.pal.watch_files(
            &[head_path],
            Arc::new(move |_event: FileChangeEvent| {
                let next_branch_name = match current_branch(&*pal, &project_path) {
                    Ok(CurrentBranch::Branch(branch_name)) => branch_name,
                    Ok(CurrentBranch::DetachedHead) => {
                        let _ = pal.write_stderr_line(&format!(
                            "error: '{}' is in detached HEAD",
                            project_path.display()
                        ));
                        return;
                    }
                    Err(error) => {
                        let _ = pal.write_stderr_line(&format!("error: {error}"));
                        return;
                    }
                };

                let previous_branch_name = {
                    let mut current_branch_name = callback_current_branch_name
                        .lock()
                        .expect("current branch lock should not be poisoned");

                    if *current_branch_name == next_branch_name {
                        return;
                    }

                    std::mem::replace(&mut *current_branch_name, next_branch_name.clone())
                };

                let event = match BranchEvent::switch_branch(
                    pal.current_datetime(),
                    &callback_project_name,
                    previous_branch_name,
                    next_branch_name,
                ) {
                    Ok(event) => event,
                    Err(error) => {
                        let _ = pal.write_stderr_line(&format!("error: {error}"));
                        return;
                    }
                };

                let _ = engine_sender.send(EngineEvent::BranchEvent { event });
            }),
        )?;

        Ok(ActiveWatchedProject::with_watcher(
            project_name,
            current_branch_name,
            watcher,
        ))
    }

    fn current_branch_name(&self, repository_path: &Path) -> Result<String, String> {
        match current_branch(&*self.pal, repository_path) {
            Ok(CurrentBranch::Branch(branch_name)) => Ok(branch_name),
            Ok(CurrentBranch::DetachedHead) => Err(format!(
                "error: '{}' is in detached HEAD",
                repository_path.display()
            )),
            Err(error) => Err(format!("error: {error}")),
        }
    }

    fn print_current_datetime(&self) -> ExitCode {
        let current_datetime = self.pal.current_datetime();
        self.write_stdout_line(&current_datetime.to_rfc3339());
        self.write_stdout_line(&current_datetime.date_naive().to_string());
        ExitCode::SUCCESS
    }

    fn watch_files(&self, paths: &[String]) -> ExitCode {
        let paths = paths.iter().map(PathBuf::from).collect::<Vec<_>>();
        let callback_pal = PalHandle::from(&self.pal);
        let callback = Arc::new(move |event: FileChangeEvent| {
            for path in event.changed_files() {
                let _ = callback_pal.write_stdout_line(&path.display().to_string());
            }
        });

        let _watcher = match self.pal.watch_files(&paths, callback) {
            Ok(watcher) => watcher,
            Err(error) => {
                self.write_stderr_line(&format!("error: failed to watch files: {error}"));
                return ExitCode::FAILURE;
            }
        };

        loop {
            thread::park();
        }
    }

    fn print_config(&self, config_path: impl AsRef<Path>) -> ExitCode {
        match Config::load_from_path(&*self.pal, config_path) {
            Ok(config) => {
                for project in config.projects() {
                    self.write_stdout_line(&format!(
                        "{}\t{}",
                        project.name(),
                        project.path().display()
                    ));
                }

                ExitCode::SUCCESS
            }
            Err(error) => {
                self.write_stderr_line(&format!("error: {error}"));
                ExitCode::FAILURE
            }
        }
    }

    fn print_current_branch(&self, repository_path: impl AsRef<Path>) -> ExitCode {
        match current_branch(&*self.pal, repository_path) {
            Ok(CurrentBranch::Branch(branch_name)) => {
                self.write_stdout_line(&branch_name);
                ExitCode::SUCCESS
            }
            Ok(CurrentBranch::DetachedHead) => {
                self.write_stdout_line("detached HEAD");
                ExitCode::SUCCESS
            }
            Err(error) => {
                self.write_stderr_line(&format!("error: {error}"));
                ExitCode::FAILURE
            }
        }
    }

    fn write_stdout_line(&self, line: &str) {
        let _ = self.pal.write_stdout_line(line);
    }

    fn write_stderr_line(&self, line: &str) {
        let _ = self.pal.write_stderr_line(line);
    }
}

struct ActiveWatchedProject {
    repository_name: String,
    current_branch_name: Arc<Mutex<String>>,
    watcher: Option<Box<dyn FileWatcher>>,
}

impl ActiveWatchedProject {
    #[cfg(test)]
    fn new(repository_name: impl Into<String>, current_branch_name: Arc<Mutex<String>>) -> Self {
        Self {
            repository_name: repository_name.into(),
            current_branch_name,
            watcher: None,
        }
    }

    fn with_watcher(
        repository_name: impl Into<String>,
        current_branch_name: Arc<Mutex<String>>,
        watcher: Box<dyn FileWatcher>,
    ) -> Self {
        Self {
            repository_name: repository_name.into(),
            current_branch_name,
            watcher: Some(watcher),
        }
    }
}

fn stop_file_watchers(active_projects: &mut [ActiveWatchedProject]) {
    for active_project in active_projects {
        active_project.watcher.take();
    }
}

fn write_end_watching_events(
    engine: &mut TrackingEngine,
    active_projects: &[ActiveWatchedProject],
    datetime: DateTime<Utc>,
) -> TrackingEngineResult<()> {
    for active_project in active_projects {
        let current_branch_name = active_project
            .current_branch_name
            .lock()
            .expect("current branch lock should not be poisoned")
            .clone();
        let event = BranchEvent::end_watching(
            datetime,
            &active_project.repository_name,
            current_branch_name,
        )?;

        engine.store_branch_event(event)?;
    }

    Ok(())
}

fn write_shutdown_events(
    engine: &mut TrackingEngine,
    active_projects: &[ActiveWatchedProject],
    datetime: DateTime<Utc>,
) -> TrackingEngineResult<()> {
    engine.drain_pending()?;
    write_end_watching_events(engine, active_projects, datetime)
}

fn write_recovered_end_events(
    engine: &mut TrackingEngine,
    datetime: DateTime<Utc>,
) -> TrackingEngineResult<()> {
    let events = engine.stored_branch_events()?;

    for active_branch in active_branches(&events) {
        let event = BranchEvent::end_watching(
            datetime,
            active_branch.repository_name(),
            active_branch.branch_name(),
        )?;
        engine.store_branch_event(event)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::cli::{
        ActiveWatchedProject, Cli, stop_file_watchers, write_end_watching_events,
        write_recovered_end_events, write_shutdown_events,
    };
    use crate::database::InMemoryDatabase;
    use crate::pal::{FileWatcher, PalHandle};
    use crate::pal_mock::PalMock;
    use crate::tracking_engine::TrackingEngine;
    use chrono::{TimeZone, Utc};
    use std::process::ExitCode;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    #[test]
    fn reads_program_args_from_pal() {
        let pal = PalMock::new();
        pal.set_args(["config", "/config.toml"]);
        pal.set_file(
            "/config.toml",
            r#"
            [[projects]]
            path = "/data/projects/ocelot"
            "#,
        );

        let exit_code = Cli::new(PalHandle::new(pal.clone())).run();

        assert_eq!(exit_code, ExitCode::SUCCESS);
        assert_eq!(pal.take_stdout(), "ocelot\t/data/projects/ocelot\n");
        assert_eq!(pal.take_stderr(), "");
    }

    #[test]
    fn default_command_reads_config_from_current_directory() {
        let pal = PalMock::new();

        let exit_code = Cli::new(PalHandle::new(pal.clone())).run();

        assert_eq!(exit_code, ExitCode::FAILURE);
        assert!(pal.take_stderr().contains("branch-time-tracker.toml"));
    }

    #[test]
    fn default_command_rejects_empty_config() {
        let pal = PalMock::new();
        pal.set_file("branch-time-tracker.toml", "");

        let exit_code = Cli::new(PalHandle::new(pal.clone())).run();

        assert_eq!(exit_code, ExitCode::FAILURE);
        assert_eq!(pal.take_stderr(), "error: no projects configured\n");
    }

    #[test]
    fn writes_usage_to_stderr_for_unknown_args() {
        let pal = PalMock::new();
        pal.set_args(["unknown"]);

        let exit_code = Cli::new(PalHandle::new(pal.clone())).run();

        assert_eq!(exit_code, ExitCode::FAILURE);
        assert_eq!(pal.take_stdout(), "");
        assert!(pal.take_stderr().contains("usage: branch-time-tracker"));
    }

    #[test]
    fn prints_current_datetime_from_pal() {
        let pal = PalMock::new();
        let current_datetime = Utc
            .with_ymd_and_hms(2026, 6, 6, 14, 30, 0)
            .single()
            .expect("test datetime should be valid");
        pal.set_args(["now"]);
        pal.set_current_datetime(current_datetime);

        let exit_code = Cli::new(PalHandle::new(pal.clone())).run();

        assert_eq!(exit_code, ExitCode::SUCCESS);
        assert_eq!(
            pal.take_stdout(),
            format!(
                "{}\n{}\n",
                current_datetime.to_rfc3339(),
                current_datetime.date_naive()
            )
        );
    }

    #[test]
    fn writes_end_watching_events_for_active_projects() {
        let mut engine = TrackingEngine::new(Box::new(InMemoryDatabase::new()));
        let active_projects = vec![ActiveWatchedProject::new(
            "repo",
            Arc::new(Mutex::new("main".to_owned())),
        )];

        write_end_watching_events(&mut engine, &active_projects, test_datetime(12))
            .expect("end events should store");

        assert_eq!(
            engine
                .database()
                .get_range("2026-06-06", "2026-06-07")
                .expect("stored rows should load"),
            vec![crate::database::KeyValuePair::new(
                "2026-06-06T12:00:00+00:00:repo",
                "end_watching\tmain"
            )]
        );
    }

    #[test]
    fn writes_end_watching_events_with_latest_branch_name() {
        let mut engine = TrackingEngine::new(Box::new(InMemoryDatabase::new()));
        let current_branch_name = Arc::new(Mutex::new("main".to_owned()));
        let active_projects = vec![ActiveWatchedProject::new(
            "repo",
            Arc::clone(&current_branch_name),
        )];

        *current_branch_name
            .lock()
            .expect("branch lock should not be poisoned") = "feature".to_owned();

        write_end_watching_events(&mut engine, &active_projects, test_datetime(12))
            .expect("end events should store");

        assert_eq!(
            engine
                .database()
                .get_range("2026-06-06", "2026-06-07")
                .expect("stored rows should load"),
            vec![crate::database::KeyValuePair::new(
                "2026-06-06T12:00:00+00:00:repo",
                "end_watching\tfeature"
            )]
        );
    }

    #[test]
    fn writes_shutdown_events_after_pending_branch_events() {
        let mut engine = TrackingEngine::new(Box::new(InMemoryDatabase::new()));
        let sender = engine.sender();
        let current_branch_name = Arc::new(Mutex::new("feature".to_owned()));
        let active_projects = vec![ActiveWatchedProject::new(
            "repo",
            Arc::clone(&current_branch_name),
        )];

        sender
            .send(crate::tracking_engine::EngineEvent::BranchEvent {
                event: crate::event::BranchEvent::switch_branch(
                    test_datetime(11),
                    "repo",
                    "main",
                    "feature",
                )
                .expect("switch event should be valid"),
            })
            .expect("engine event should send");

        write_shutdown_events(&mut engine, &active_projects, test_datetime(12))
            .expect("shutdown events should store");

        assert_eq!(
            engine
                .database()
                .get_range("2026-06-06", "2026-06-07")
                .expect("stored rows should load"),
            vec![
                crate::database::KeyValuePair::new(
                    "2026-06-06T11:00:00+00:00:repo",
                    "switch_branch\tmain\tfeature"
                ),
                crate::database::KeyValuePair::new(
                    "2026-06-06T12:00:00+00:00:repo",
                    "end_watching\tfeature"
                ),
            ]
        );
    }

    #[test]
    fn recovers_end_event_for_active_stored_branch() {
        let mut engine = TrackingEngine::new(Box::new(InMemoryDatabase::new()));
        engine
            .store_branch_event(
                crate::event::BranchEvent::start_watching(test_datetime(9), "repo", "main")
                    .expect("start event should be valid"),
            )
            .expect("start event should store");

        write_recovered_end_events(&mut engine, test_datetime(12))
            .expect("recovered end event should store");

        assert_eq!(
            engine
                .database()
                .get_range("2026-06-06", "2026-06-07")
                .expect("stored rows should load"),
            vec![
                crate::database::KeyValuePair::new(
                    "2026-06-06T09:00:00+00:00:repo",
                    "start_watching\tmain"
                ),
                crate::database::KeyValuePair::new(
                    "2026-06-06T12:00:00+00:00:repo",
                    "end_watching\tmain"
                ),
            ]
        );
    }

    #[test]
    fn recovery_does_not_duplicate_ended_session() {
        let mut engine = TrackingEngine::new(Box::new(InMemoryDatabase::new()));
        engine
            .store_branch_event(
                crate::event::BranchEvent::start_watching(test_datetime(9), "repo", "main")
                    .expect("start event should be valid"),
            )
            .expect("start event should store");
        engine
            .store_branch_event(
                crate::event::BranchEvent::end_watching(test_datetime(10), "repo", "main")
                    .expect("end event should be valid"),
            )
            .expect("end event should store");

        write_recovered_end_events(&mut engine, test_datetime(12))
            .expect("recovery should succeed");

        assert_eq!(
            engine
                .stored_branch_events()
                .expect("events should load")
                .len(),
            2
        );
    }

    #[test]
    fn stops_file_watchers_before_shutdown_events() {
        let dropped = Arc::new(AtomicBool::new(false));
        let mut active_projects = vec![ActiveWatchedProject::with_watcher(
            "repo",
            Arc::new(Mutex::new("main".to_owned())),
            Box::new(TestFileWatcher {
                dropped: Arc::clone(&dropped),
            }),
        )];

        stop_file_watchers(&mut active_projects);

        assert!(dropped.load(Ordering::Relaxed));
    }

    #[derive(Debug)]
    struct TestFileWatcher {
        dropped: Arc<AtomicBool>,
    }

    impl Drop for TestFileWatcher {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::Relaxed);
        }
    }

    impl FileWatcher for TestFileWatcher {}

    fn test_datetime(hour: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 6, hour, 0, 0)
            .single()
            .expect("test datetime should be valid")
    }
}
