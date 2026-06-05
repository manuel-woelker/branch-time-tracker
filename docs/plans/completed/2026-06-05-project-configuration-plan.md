# What problem are we solving?

The CLI needs a project configuration file so users can define which Git working trees should be tracked.
The README already sketches a TOML shape with `[[projects]]` entries containing `name` and `path`.

This plan implements the first configuration slice:

- load a TOML config file
- parse configured projects
- require each project to define `path`
- make `name` optional
- derive `name` from the last path component when it is omitted
- expose the loaded configuration through a small internal API that later tracking, storage, and UI work can reuse

# What should the configuration look like?

The intended user-facing shape is:

```toml
[[projects]]
name = "branch-time-tracker"
path = "/data/projects/branch-time-tracker"

[[projects]]
path = "/data/projects/ocelot"
```

In the second entry, the effective project name should be `ocelot`.

# What was implemented?

This plan implemented configuration parsing and validation only.
It did not implement branch tracking, event storage, daily summary analysis, or the `ratatui` UI.

The implementation includes a simple `config <path>` CLI command that loads a config file and prints resolved projects as tab-separated name and path pairs.

# What is out of scope?

The following work should be handled by later plans:

- discovering config files automatically from platform-specific config directories
- watching Git repositories
- writing branch-change events
- choosing or integrating the embedded key-value store
- rendering summaries in `ratatui`
- supporting project groups, tags, or per-project settings

# What implementation approach should we use?

Add a small configuration module under the CLI crate.
Keep the types simple and close to the TOML schema.

Recommended types:

- `Config`: top-level configuration with `projects: Vec<ProjectConfig>`
- `ProjectConfig`: resolved project with `name: String` and `path: PathBuf`
- `RawConfig`: deserialization-only top-level type
- `RawProjectConfig`: deserialization-only project type with `name: Option<String>` and `path: PathBuf`

Use `serde` plus `toml` for parsing.
Use focused validation during conversion from raw types to resolved types.

# How should names be derived from paths?

When `name` is omitted, derive it from the last meaningful path component.

Examples:

- `/data/projects/ocelot` becomes `ocelot`
- `/data/projects/ocelot/` becomes `ocelot`
- `../ocelot` becomes `ocelot`

If a path has no usable final component, return a clear configuration error.
Do not silently use an empty name.

# How should validation behave?

Validation should fail with useful error messages when:

- the TOML cannot be parsed
- a project entry is missing `path`
- a project path does not have a usable final component and `name` is omitted
- a project name is provided but is empty or whitespace-only

For the first slice, do not require the path to exist on disk and do not require it to be a Git repository.
That validation belongs with tracking setup because tests and generated configs benefit from being parseable before paths exist.

# What CLI behavior should prove this works?

Add a minimal command that accepts a config file path and prints resolved projects.
The exact command shape can stay simple until the CLI command system is designed.

One acceptable first version:

```sh
cargo run -- config /path/to/branch-time-tracker.toml
```

Expected output should include each resolved project name and path.

# What was the implementation order?

- [x] Add `serde` and `toml` dependencies to the CLI crate.
- [x] Add configuration source files under `crates/cli/src`.
- [x] Define raw deserialization types for the TOML schema.
- [x] Define resolved configuration types used by the rest of the app.
- [x] Implement raw-to-resolved conversion with name derivation and validation.
- [x] Add colocated tests for parsing valid config files.
- [x] Add colocated tests for omitted names deriving from the last path component.
- [x] Add colocated tests for invalid empty names and unusable path-derived names.
- [x] Add a minimal CLI path that loads a config file and prints resolved projects.
- [x] Update `README.md` if the final command or schema differs from the current sketch.
- [x] Run `nao check`.

# How was this verified?

Verification included both automated tests and a small manual CLI check.

Automated tests:

- [x] parse a config with explicit names
- [x] parse a config with omitted names
- [x] derive names from absolute, relative, and trailing-slash paths
- [x] reject empty explicit names
- [x] reject omitted names when the path has no usable final component

Manual check:

```sh
cargo run -- config /tmp/branch-time-tracker-config.toml
```

Repository check:

```sh
nao check
```

Result: passed.

# What assumptions and risks matter?

The plan assumes TOML remains the configuration format.

The plan assumes project names are display labels, not stable database identifiers.
If names later become storage keys, renaming a project becomes a migration problem.

The plan intentionally avoids filesystem and Git validation for now.
That keeps configuration parsing simple, but a later tracking setup step must catch missing paths and non-Git directories before recording events.

Path handling can be surprisingly platform-sensitive.
Tests should cover the behavior the app promises, and the implementation should avoid clever string-only path parsing where standard path APIs are sufficient.
