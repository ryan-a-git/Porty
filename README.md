<p align="center">
  <a href="https://github.com/ryan-a-git/Porty/releases/tag/v0.0.1"><img alt="Release v0.0.1" src="https://img.shields.io/badge/release-v0.0.1-20865c?style=flat-square"></a>
  <img alt="macOS · Apple Silicon" src="https://img.shields.io/badge/macOS-Apple%20Silicon-20242a?style=flat-square&amp;logo=apple&amp;logoColor=white">
  <a href="https://github.com/ryan-a-git/Porty/actions/workflows/macOS.yml"><img alt="macOS build" src="https://github.com/ryan-a-git/Porty/actions/workflows/macOS.yml/badge.svg?branch=main"></a>
  <a href="LICENSE"><img alt="AGPL v3 only" src="https://img.shields.io/badge/license-AGPLv3-6554aa?style=flat-square"></a>
</p>

![Porty – Your dev servers in the macOS menu bar. The popup groups local servers by project and branch.](docs/porty.png)

<p align="center">
  <a href="#quick-start"><strong>Quick start</strong></a> &nbsp; · &nbsp;
  <a href="docs/mcp.md">MCP setup</a> &nbsp; · &nbsp;
  <a href="#issues-and-pull-requests">Issues &amp; PRs</a> &nbsp; · &nbsp;
  <a href="LICENSE">AGPLv3</a>
</p>

**Which branch is running on port 5173?** Press <kbd>⌃ Control</kbd> + <kbd>⌥ Option</kbd> + <kbd>P</kbd> to find out. Porty groups local servers by repository and Git worktree, so you can open a preview, restart its frontend or stop an old API without hunting through terminals.

## Quick start

[**Download Porty v0.0.1 for Apple Silicon**](https://github.com/ryan-a-git/Porty/releases/download/v0.0.1/Porty-0.0.1-arm64.dmg)

Open the disk image, drag **Porty** into **Applications**, then launch it. Look for the Porty icon in the menu bar.

Already running a dev server? Give it a few seconds to appear. Otherwise, choose **Add project** and select a trusted folder with a `package.json` and a `dev` script.

<details>
<summary>Build from source</summary>

Install Xcode and [stable Rust](https://rustup.rs/), then run these commands in Terminal.

```sh
git clone https://github.com/ryan-a-git/Porty.git
cd Porty
./scripts/package.sh
open target/Porty.app
```

For development, run `cargo run --locked`. The local packaging script uses an ad hoc signature.

</details>

## From the menu bar

| To do this | Use |
| --- | --- |
| Open a running app | Click its port to visit `http://localhost:<port>`. |
| Restart one service | Toggle it off and back on. The other services keep running. |
| Clean up after a merge | Click the broom, review the branches and ports, then confirm to stop the listed servers. |
| Find a stopped worktree | Choose **Show stopped servers on merged branches**. Running servers always stay visible. |
| Change appearance | Open **Settings** and choose System, Light or Dark. |
| Hide the popup | Press <kbd>Esc</kbd>. **Quit** also stops servers launched by Porty. |

## Connect your agent

Porty includes a local [Model Context Protocol server](docs/mcp.md). On first launch it moves itself to Applications and connects the agents it finds: Claude Code, Codex, Claude Desktop, Cursor, Windsurf, VS Code, Gemini CLI, opencode and Zed. Manage them later in **Settings → MCP connections**, or run `porty agents connect` from Terminal.

> Which branch is serving port 5173? Open its frontend and leave the API running.

The assistant can list servers, open ports, and start, restart and stop dev servers. If you move or reinstall Porty, it updates the path in every connected agent on its next launch.

<details>
<summary><strong>How discovery, restarts and merge detection work</strong></summary>

Porty checks local TCP listeners with `lsof` every three seconds. It matches common development runtimes to their working directories. Containers, custom runtimes and processes that change directories can escape detection. A listening port doesn't guarantee the app is ready.

For JavaScript projects, Porty selects npm, pnpm, Yarn or Bun using package metadata and lockfiles. If your runtime depends on a shell version manager, launch Porty from Terminal so it inherits your PATH.

When you switch off an external server, Porty remembers its project. It can restart a package's dev script or a recognized Node or Bun script with a numeric `--port` argument. It retains numeric port variables. Custom flags and other environment settings may differ on restart. Use the original terminal if multiple listeners share a folder or Porty can't identify the restart command.

Every 30 seconds, Porty checks local Git history and cached origin references. It doesn't fetch remote changes. Squash merges may go undetected. The broom rechecks each target before stopping it and leaves your branches and files intact.

</details>

<details>
<summary><strong>What Porty stores on your Mac</strong></summary>

Porty keeps project paths, port settings, appearance preferences, a Unix socket and server logs in `~/Library/Application Support/Porty/`. Server logs can contain secrets and currently have no size limit. Review them before sharing.

Local processes running as your user can ask Porty to start the dev script of any folder with a `package.json`.

</details>

## Issues and pull requests

I built Porty for my own use and I'm sharing it so anyone can use it. You can open issues and pull requests, but I decide what to review, fix or merge. I don't promise a response, bug fixes or ongoing maintenance.

[Local checks and bug reports](CONTRIBUTING.md)

## License

Copyright © 2026 Porty contributors. Licensed under the [GNU Affero General Public License v3.0 only](LICENSE).
