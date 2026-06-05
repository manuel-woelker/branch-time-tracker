# AGENTS.md

This file provides guidance to human developers and AI agents when working with code in this repository.

## Project Overview

`branch-time-tracker` is a Rust CLI project for tracking time spent on Git branches and creating daily summaries.
The current repository state is intentionally small: shared project infrastructure plus a dummy CLI crate that future work can build on.

All developer documentation should be written in English.

## Tech Stack

- Implementation language: Rust
- Primary deliverable: CLI binary package named `branch-time-tracker`
- Prefer simple, explicit data structures until the branch tracking model settles
- Keep Git interactions behind small, testable boundaries once logic is introduced

## Documentation Strategy

Consult `docs/PLANS.md` when creating, updating, or completing plan documents in `docs/plans`.

### Planning

Use `docs/PLANS.md` for plan structure, naming, verification expectations, assumptions, and completion workflow.

### Question driven documentation

When writing project documentation, prefer headings in the form of questions that are answered by the following paragraphs.
This helps writers stay focused and helps readers quickly decide whether a section is relevant.

### In-code comments

Use ordinary RustDoc for public items and focused comments for non-obvious rationale.
Avoid comments that repeat what the code already says.

### Function, struct, enum, and trait documentation

Document public APIs using RustDoc.
Fields on important structs should be documented when the field meaning is not immediately obvious from the name and type.

## Testing Strategy

Features should be automatically tested.

Tests should usually be colocated with the code they cover.
Prefer data-driven tests when they make behavior easier to scan.
Prefer black-box tests for user-visible CLI behavior once command behavior exists.

## Checks and Formatting

When completing a unit of work, run `nao check` to verify everything is green.
If `nao` is not available, run `./scripts/check-code.sh`.

## Commit Messages

Commit messages should use Conventional Commits, for example:

```text
feat(cli): Add branch time summary command
```

Below the first line, include details about the changes made.

Important: append all user prompts included in the commit to the commit message body under a `User Prompts:` section.
Also include the agent model identifier used for the commit in a `Model:` section.
Always run `git add` and `git commit` as separate commands.

Never push code or ask to push code.

## File Naming and Organization

Prefer small source files with descriptive names.
Only use `lib.rs` files to declare modules if a library crate is added later.
Avoid broad re-export modules unless they are clearly improving the public API.
