use std::error::Error;
use std::fmt::{Display, Formatter};
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::pal::Pal;

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Config {
    projects: Vec<ProjectConfig>,
}

impl Config {
    pub fn from_toml_str(input: &str) -> Result<Self, ConfigError> {
        let raw_config: RawConfig = toml::from_str(input).map_err(ConfigError::ParseToml)?;
        raw_config.try_into()
    }

    pub fn load_from_path(pal: &dyn Pal, path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let input = pal
            .read_file_to_string(path)
            .map_err(|source| ConfigError::ReadFile {
                path: path.to_path_buf(),
                source,
            })?;

        Self::from_toml_str(&input)
    }

    pub fn projects(&self) -> &[ProjectConfig] {
        &self.projects
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ProjectConfig {
    name: String,
    path: PathBuf,
}

impl ProjectConfig {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[derive(Debug)]
pub enum ConfigError {
    ReadFile {
        path: PathBuf,
        source: std::io::Error,
    },
    ParseToml(toml::de::Error),
    EmptyProjectName {
        project_index: usize,
    },
    MissingProjectName {
        project_index: usize,
        path: PathBuf,
    },
    NonUtf8ProjectName {
        project_index: usize,
        path: PathBuf,
    },
}

impl Display for ConfigError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::ReadFile { path, source } => {
                write!(
                    formatter,
                    "failed to read config file '{}': {source}",
                    path.display()
                )
            }
            ConfigError::ParseToml(source) => {
                write!(formatter, "failed to parse config TOML: {source}")
            }
            ConfigError::EmptyProjectName { project_index } => {
                write!(
                    formatter,
                    "project {} has an empty name",
                    display_project_index(*project_index)
                )
            }
            ConfigError::MissingProjectName {
                project_index,
                path,
            } => {
                write!(
                    formatter,
                    "project {} omits name, but path '{}' has no usable final component",
                    display_project_index(*project_index),
                    path.display()
                )
            }
            ConfigError::NonUtf8ProjectName {
                project_index,
                path,
            } => {
                write!(
                    formatter,
                    "project {} omits name, but path '{}' ends in a non-UTF-8 component",
                    display_project_index(*project_index),
                    path.display()
                )
            }
        }
    }
}

impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            ConfigError::ReadFile { source, .. } => Some(source),
            ConfigError::ParseToml(source) => Some(source),
            ConfigError::EmptyProjectName { .. }
            | ConfigError::MissingProjectName { .. }
            | ConfigError::NonUtf8ProjectName { .. } => None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawConfig {
    #[serde(default)]
    projects: Vec<RawProjectConfig>,
}

#[derive(Debug, Deserialize)]
struct RawProjectConfig {
    name: Option<String>,
    path: PathBuf,
}

impl TryFrom<RawConfig> for Config {
    type Error = ConfigError;

    fn try_from(raw_config: RawConfig) -> Result<Self, Self::Error> {
        let projects = raw_config
            .projects
            .into_iter()
            .enumerate()
            .map(|(project_index, raw_project)| resolve_project(project_index, raw_project))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self { projects })
    }
}

fn resolve_project(
    project_index: usize,
    raw_project: RawProjectConfig,
) -> Result<ProjectConfig, ConfigError> {
    let name = match raw_project.name {
        Some(name) => resolve_explicit_name(project_index, name)?,
        None => derive_name_from_path(project_index, &raw_project.path)?,
    };

    Ok(ProjectConfig {
        name,
        path: raw_project.path,
    })
}

fn resolve_explicit_name(project_index: usize, name: String) -> Result<String, ConfigError> {
    let name = name.trim();

    if name.is_empty() {
        return Err(ConfigError::EmptyProjectName { project_index });
    }

    Ok(name.to_owned())
}

fn derive_name_from_path(project_index: usize, path: &Path) -> Result<String, ConfigError> {
    let Some(name) = path
        .components()
        .rev()
        .find_map(|component| match component {
            Component::Normal(name) => Some(name),
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => None,
        })
    else {
        return Err(ConfigError::MissingProjectName {
            project_index,
            path: path.to_path_buf(),
        });
    };

    let Some(name) = name.to_str() else {
        return Err(ConfigError::NonUtf8ProjectName {
            project_index,
            path: path.to_path_buf(),
        });
    };

    if name.trim().is_empty() {
        return Err(ConfigError::MissingProjectName {
            project_index,
            path: path.to_path_buf(),
        });
    }

    Ok(name.to_owned())
}

fn display_project_index(project_index: usize) -> usize {
    project_index + 1
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::pal_mock::PalMock;

    use super::{Config, ConfigError};

    #[test]
    fn parses_config_with_explicit_project_names() {
        let config = Config::from_toml_str(
            r#"
            [[projects]]
            name = "branch-time-tracker"
            path = "/data/projects/branch-time-tracker"

            [[projects]]
            name = "ocelot"
            path = "../ocelot"
            "#,
        )
        .expect("config should parse");

        assert_eq!(config.projects().len(), 2);
        assert_eq!(config.projects()[0].name(), "branch-time-tracker");
        assert_eq!(
            config.projects()[0].path(),
            Path::new("/data/projects/branch-time-tracker")
        );
        assert_eq!(config.projects()[1].name(), "ocelot");
        assert_eq!(config.projects()[1].path(), Path::new("../ocelot"));
    }

    #[test]
    fn derives_omitted_project_names_from_paths() {
        let config = Config::from_toml_str(
            r#"
            [[projects]]
            path = "/data/projects/branch-time-tracker"

            [[projects]]
            path = "../ocelot"
            "#,
        )
        .expect("config should parse");

        assert_eq!(config.projects()[0].name(), "branch-time-tracker");
        assert_eq!(config.projects()[1].name(), "ocelot");
    }

    #[test]
    fn derives_project_name_from_path_with_trailing_slash() {
        let config = Config::from_toml_str(
            r#"
            [[projects]]
            path = "/data/projects/ocelot/"
            "#,
        )
        .expect("config should parse");

        assert_eq!(config.projects()[0].name(), "ocelot");
    }

    #[test]
    fn rejects_empty_explicit_project_names() {
        let error = Config::from_toml_str(
            r#"
            [[projects]]
            name = "   "
            path = "/data/projects/ocelot"
            "#,
        )
        .expect_err("config should reject empty project names");

        assert!(matches!(
            error,
            ConfigError::EmptyProjectName { project_index: 0 }
        ));
        assert_eq!(error.to_string(), "project 1 has an empty name");
    }

    #[test]
    fn rejects_omitted_name_when_path_has_no_usable_final_component() {
        let error = Config::from_toml_str(
            r#"
            [[projects]]
            path = "/"
            "#,
        )
        .expect_err("config should reject root path without explicit name");

        assert!(matches!(
            error,
            ConfigError::MissingProjectName {
                project_index: 0,
                ..
            }
        ));
    }

    #[test]
    fn rejects_missing_project_path() {
        let error = Config::from_toml_str(
            r#"
            [[projects]]
            name = "missing-path"
            "#,
        )
        .expect_err("config should reject missing project path");

        assert!(matches!(error, ConfigError::ParseToml(_)));
    }

    #[test]
    fn loads_config_file_through_pal() {
        let pal = PalMock::new();
        pal.set_file(
            "/config.toml",
            r#"
            [[projects]]
            path = "/data/projects/ocelot"
            "#,
        );

        let config = Config::load_from_path(&pal, "/config.toml").expect("config should load");

        assert_eq!(config.projects()[0].name(), "ocelot");
        assert_eq!(
            config.projects()[0].path(),
            Path::new("/data/projects/ocelot")
        );
    }

    #[test]
    fn reports_pal_file_read_errors() {
        let pal = PalMock::new();

        let error =
            Config::load_from_path(&pal, "/missing.toml").expect_err("config should not load");

        assert!(matches!(error, ConfigError::ReadFile { .. }));
        assert!(
            error
                .to_string()
                .contains("failed to read config file '/missing.toml'")
        );
    }
}
