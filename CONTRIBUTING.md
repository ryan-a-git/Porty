# Contributing to Porty

Start with the [build instructions](README.md#quick-start). Keep changes focused and include a regression test for bug fixes where practical.

## Local checks

Install Node.js and npm for the disposable server tests. Run these commands on macOS from the repository root.

```sh
cargo fmt --check
cargo test --locked
./scripts/package.sh
codesign --verify --strict target/Porty.app
python3 tests/smoke.py target/Porty.app/Contents/MacOS/porty
```

The smoke test launches a temporary Porty instance with an isolated project registry and starts a Node server on a free port. The client setup test stays disabled by default because it writes MCP configuration.

When reporting a problem, include your macOS version, package manager, framework and steps to reproduce it. Remove private paths, project names and credentials from screenshots and logs.
