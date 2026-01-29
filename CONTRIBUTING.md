# Contributing to Guardian Agent

Thank you for your interest in contributing. This document explains how to build, test, and submit changes.

## Development setup

### Prerequisites

- **Rust** 1.75 or later — [rustup](https://rustup.rs/)
- **OPA** (optional, for policy validation) — [Open Policy Agent](https://www.openpolicyagent.org/docs/latest/#running-opa)
- **Ollama** (optional, for LLM reasoning) — [Ollama](https://ollama.ai)

### Clone and build

```bash
git clone https://github.com/yourusername/GuardianAgent.git
cd GuardianAgent

# Debug build
cargo build

# Release build (server binary)
cargo build --release --features server
```

The server binary is `target/release/guardian-server` (or `guardian-server.exe` on Windows).

## Running tests

```bash
# All tests
cargo test

# With output
cargo test -- --nocapture

# Server feature only
cargo test --features server

# Specific test
cargo test test_full_validation_workflow
```

## Code style

Before submitting a PR:

1. **Format**
   ```bash
   cargo fmt
   ```

2. **Lint**
   ```bash
   cargo clippy --all-targets --all-features -- -D warnings
   ```

CI runs `cargo fmt -- --check` and `cargo clippy`; your PR must pass these.

## Submitting changes

1. **Fork** the repository and create a branch from `main` (or `develop` if that’s the default).
2. **Make your changes** and add or update tests as needed.
3. **Run** `cargo fmt`, `cargo clippy`, and `cargo test`.
4. **Commit** with clear messages (e.g. "Add CONTRIBUTING.md", "Fix rate limit key when X-Forwarded-For is missing").
5. **Open a pull request** against `main` (or the default branch). Describe what changed and why.
6. **Address review** feedback. CI must pass (tests, fmt, clippy, build).

## Branch policy

- `main` — default branch; PRs should target it unless the project uses a different flow.
- Feature branches — use a short prefix if you like (e.g. `feature/`, `fix/`). Not required.

## Areas you can help

- **Documentation** — README, `docs/`, examples, inline comments.
- **Tests** — unit tests, integration tests, or benchmark coverage.
- **Bug fixes** — open an issue first so we can track; then PR with the fix.
- **Features** — open an issue to discuss before large changes; small improvements can go straight to a PR.

## Questions

Open a [GitHub Discussion](https://github.com/yourusername/GuardianAgent/discussions) or an issue for questions. For security-sensitive topics, see [SECURITY.md](SECURITY.md).
