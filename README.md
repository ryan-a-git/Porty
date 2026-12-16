# Porty

Porty shows local development servers in the macOS menu bar. See which Git branch owns a port, open the app in your browser, or stop a frontend without taking down its API.

Press **Control + Option + P** or click the Porty menu bar icon. Press Escape to close the popup.

- Group frontends and APIs by repository and Git worktree.
- Review running servers on merged branches and stop them together with the broom button.
- Connect an AI coding assistant through the local Model Context Protocol (MCP) server.
- Choose light, dark or system appearance in Settings.

Porty uses Rust, GPUI and AppKit. It currently supports macOS only.

## Run from source

Install stable Rust and Xcode, then run `cargo run --locked`. To make a locally signed app bundle, run the following from the project directory.

```sh
./scripts/package.sh
open target/Porty.app
```

The bundle uses an ad hoc signature for local use. It has no Developer ID signature or notarization.

## Manage projects

Choose **Add project** and select a trusted folder with a package.json and a dev script. Porty runs that script with npm, pnpm, Yarn or Bun. It checks the packageManager field and local lockfiles. The package manager and runtime must be on Porty's PATH. Launch from Terminal if you rely on a shell version manager.

Click a port to open it over HTTP on localhost. Click Remove beside a stopped project to forget it. Quitting from the popup stops servers Porty started.

Porty checks TCP listeners every three seconds using macOS lsof. It groups common development runtimes by working directory and looks for project files there. A listener may be missing if it runs in a container, uses a custom executable or changes directories. Porty assumes HTTP and cannot tell whether a listener is ready to serve requests.

Porty groups Git worktrees under the main repository name. Each row shows the branch, service and listening port. Switch a detected server off to remember it and stop its listener. Switch it on to run the package dev script or a recognized Node or Bun script with a numeric --port argument. Porty retains numeric port variables. Other shell settings and custom launch flags may need to be supplied again. If several processes share a folder or Porty cannot identify a restart command, use the original terminal.

Every 30 seconds Porty checks local Git history and cached origin references. Running servers always stay visible. Porty hides only stopped servers on clean, merged branches. Choose **Show stopped servers on merged branches** to see them again. Porty does not fetch remote changes, and squash merges may remain visible.

## Connect an MCP client

Keep Porty running. Open **Settings → MCP connections** and choose **Add connection** for Codex or Claude Code. The corresponding CLI must be installed. For other clients, select **Copy MCP config**. Move the app to its permanent location before connecting, since clients store its absolute path.

If you moved Porty.app to Applications, use this stdio configuration. Otherwise replace the command with the absolute path to your executable.

```json
{
  "mcpServers": {
    "porty": {
      "command": "/Applications/Porty.app/Contents/MacOS/porty",
      "args": ["mcp"]
    }
  }
}
```

Call `list` to get project paths and ports. Pass a returned absolute `path` to `start`, `stop` or `open`. You can pass a numeric `port` to `open`. Start and stop return when Porty accepts the request. Call `list` again to check the result.

Only add or toggle projects whose scripts you trust. MCP can stop only servers started by Porty. Local processes running as your user can request that Porty start saved projects. Porty stores project paths, the local socket and combined server output in `~/Library/Application Support/Porty/`. The log may contain sensitive output and currently has no rotation.

## Development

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

## License

Copyright (c) 2026 Porty contributors.

Porty is licensed under the [GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`).
