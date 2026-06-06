use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;

use crate::config::Config;
use crate::git::{CurrentBranch, current_branch};
use crate::pal::{FileChangeEvent, PalHandle};

#[derive(Debug, Clone)]
pub struct Cli {
    pal: PalHandle,
}

impl Cli {
    pub fn new(pal: PalHandle) -> Self {
        Self { pal }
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
            [] => {
                self.write_stdout_line("branch-time-tracker: no commands implemented yet");
                ExitCode::SUCCESS
            }
            _ => {
                self.write_stderr_line("usage: branch-time-tracker config <config-path>");
                self.write_stderr_line("       branch-time-tracker branch <repository-path>");
                self.write_stderr_line("       branch-time-tracker now");
                self.write_stderr_line("       branch-time-tracker watch <file-path>...");
                ExitCode::FAILURE
            }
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
