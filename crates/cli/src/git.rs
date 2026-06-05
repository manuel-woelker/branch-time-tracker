use std::error::Error;
use std::fmt::{Display, Formatter};
use std::path::{Path, PathBuf};

use crate::pal::{Pal, ProcessCommand};

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum CurrentBranch {
    Branch(String),
    DetachedHead,
}

pub fn current_branch(
    pal: &dyn Pal,
    repository_path: impl AsRef<Path>,
) -> Result<CurrentBranch, CurrentBranchError> {
    let repository_path = repository_path.as_ref();
    let command = current_branch_command(repository_path);
    let output =
        pal.execute_process(&command)
            .map_err(|source| CurrentBranchError::ExecuteGit {
                repository_path: repository_path.to_path_buf(),
                source,
            })?;

    if output.is_success() {
        let branch_name = output.stdout().trim();

        if branch_name.is_empty() {
            return Err(CurrentBranchError::EmptyBranchName {
                repository_path: repository_path.to_path_buf(),
            });
        }

        return Ok(CurrentBranch::Branch(branch_name.to_owned()));
    }

    if output.stderr().trim().is_empty() {
        return Ok(CurrentBranch::DetachedHead);
    }

    Err(CurrentBranchError::GitFailed {
        repository_path: repository_path.to_path_buf(),
        exit_code: output.exit_code(),
        stderr: output.stderr().trim().to_owned(),
    })
}

fn current_branch_command(repository_path: &Path) -> ProcessCommand {
    ProcessCommand::new("git")
        .with_argument("-C")
        .with_argument(repository_path.display().to_string())
        .with_argument("symbolic-ref")
        .with_argument("--quiet")
        .with_argument("--short")
        .with_argument("HEAD")
}

#[derive(Debug)]
pub enum CurrentBranchError {
    ExecuteGit {
        repository_path: PathBuf,
        source: std::io::Error,
    },
    EmptyBranchName {
        repository_path: PathBuf,
    },
    GitFailed {
        repository_path: PathBuf,
        exit_code: Option<i32>,
        stderr: String,
    },
}

impl Display for CurrentBranchError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            CurrentBranchError::ExecuteGit {
                repository_path,
                source,
            } => {
                write!(
                    formatter,
                    "failed to execute git for '{}': {source}",
                    repository_path.display()
                )
            }
            CurrentBranchError::EmptyBranchName { repository_path } => {
                write!(
                    formatter,
                    "git reported an empty branch name for '{}'",
                    repository_path.display()
                )
            }
            CurrentBranchError::GitFailed {
                repository_path,
                exit_code,
                stderr,
            } => {
                write!(
                    formatter,
                    "git failed for '{}' with exit code {}: {stderr}",
                    repository_path.display(),
                    display_exit_code(*exit_code)
                )
            }
        }
    }
}

impl Error for CurrentBranchError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            CurrentBranchError::ExecuteGit { source, .. } => Some(source),
            CurrentBranchError::EmptyBranchName { .. } | CurrentBranchError::GitFailed { .. } => {
                None
            }
        }
    }
}

fn display_exit_code(exit_code: Option<i32>) -> String {
    exit_code
        .map(|exit_code| exit_code.to_string())
        .unwrap_or_else(|| "unknown".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{CurrentBranch, current_branch};
    use crate::pal::{ProcessCommand, ProcessOutput};
    use crate::pal_mock::PalMock;

    #[test]
    fn gets_current_branch() {
        let pal = PalMock::new();
        pal.set_process_output(
            current_branch_test_command("/repo"),
            ProcessOutput::new(Some(0), "main\n", ""),
        );

        let branch = current_branch(&pal, "/repo").expect("branch should load");

        assert_eq!(branch, CurrentBranch::Branch("main".to_owned()));
    }

    #[test]
    fn reports_detached_head_when_symbolic_ref_has_no_stderr() {
        let pal = PalMock::new();
        pal.set_process_output(
            current_branch_test_command("/repo"),
            ProcessOutput::new(Some(1), "", ""),
        );

        let branch = current_branch(&pal, "/repo").expect("detached HEAD should be modeled");

        assert_eq!(branch, CurrentBranch::DetachedHead);
    }

    #[test]
    fn reports_git_failures_with_stderr() {
        let pal = PalMock::new();
        pal.set_process_output(
            current_branch_test_command("/not-a-repo"),
            ProcessOutput::new(Some(128), "", "fatal: not a git repository\n"),
        );

        let error = current_branch(&pal, "/not-a-repo").expect_err("git failure should error");

        assert!(error.to_string().contains("fatal: not a git repository"));
    }

    fn current_branch_test_command(repository_path: &str) -> ProcessCommand {
        ProcessCommand::new("git")
            .with_argument("-C")
            .with_argument(repository_path)
            .with_argument("symbolic-ref")
            .with_argument("--quiet")
            .with_argument("--short")
            .with_argument("HEAD")
    }
}
