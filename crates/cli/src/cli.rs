use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;

use crate::config::Config;
use crate::database::{DatabaseHandle, DatabaseResult, RedbDatabase};
use crate::event::BranchEvent;
use crate::git::{CurrentBranch, current_branch};
use crate::pal::{FileChangeEvent, PalHandle};
use crate::tracking_engine::{EngineEvent, TrackingEngine};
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
        let engine_sender = engine.sender();
        let mut watchers = Vec::new();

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
            let watcher = match self.watch_project_head(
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
            watchers.push(watcher);
        }

        if let Err(error) = run_tracking_ui(&mut engine, || self.pal.current_datetime()) {
            self.write_stderr_line(&format!("error: {error}"));
            return ExitCode::FAILURE;
        }

        drop(watchers);
        ExitCode::SUCCESS
    }

    fn watch_project_head(
        &self,
        project_name: String,
        project_path: PathBuf,
        head_path: PathBuf,
        initial_branch_name: String,
        engine_sender: crossbeam_channel::Sender<EngineEvent>,
    ) -> std::io::Result<Box<dyn crate::pal::FileWatcher>> {
        let pal = PalHandle::from(&self.pal);
        let current_branch_name = Arc::new(Mutex::new(initial_branch_name));
        let callback_current_branch_name = Arc::clone(&current_branch_name);

        self.pal.watch_files(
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
                    &project_name,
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
        )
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

#[cfg(test)]
mod tests {
    use crate::cli::Cli;
    use crate::pal::PalHandle;
    use crate::pal_mock::PalMock;
    use std::process::ExitCode;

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
        use chrono::{TimeZone, Utc};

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
}
