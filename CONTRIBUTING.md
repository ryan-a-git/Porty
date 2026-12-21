# Issues and pull requests

I built Porty for my own use and I'm sharing it so anyone can use it. You can open issues and pull requests, but I decide what to review, fix or merge. I don't promise a response, bug fixes or ongoing maintenance.

If you plan a large change, consider opening an issue first.

## Local checks

Install Node.js and npm for the disposable server tests. Run these commands on macOS from the repository root.

```sh
cargo fmt --check
cargo test --locked
./scripts/package.sh
codesign --verify --strict target/Porty.app
python3 tests/smoke.py target/Porty.app/Contents/MacOS/porty
```

The smoke test launches a temporary Porty instance with an isolated project registry and starts a Node server on a free port. To try agent setup without touching your own configs, run `porty agents` with `HOME` set to a short temporary folder.

When reporting a problem, include your macOS version, package manager, framework and steps to reproduce it. Remove private paths, project names and credentials from screenshots and logs.
