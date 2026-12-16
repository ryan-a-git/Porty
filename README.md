![Porty – Your dev servers in the macOS menu bar. The popup groups local servers by project and branch.](docs/porty.png)

<p align="center">
  <a href="#quick-start"><strong>Quick start</strong></a> &nbsp; · &nbsp;
  <a href="docs/mcp.md">MCP setup</a> &nbsp; · &nbsp;
  <a href="CONTRIBUTING.md">Contributing</a> &nbsp; · &nbsp;
  <a href="LICENSE">AGPLv3</a>
</p>

**Which branch is running on port 5173?** Press <kbd>⌃ Control</kbd> + <kbd>⌥ Option</kbd> + <kbd>P</kbd> to find out. Porty groups local servers by repository and Git worktree, so you can open a preview, restart its frontend or stop an old API without hunting through terminals.

## Quick start

You'll need macOS, Xcode and [stable Rust](https://rustup.rs/). Build and open the app from Terminal.

```sh
git clone https://github.com/ryan-a-git/Porty.git
cd Porty
./scripts/package.sh
open target/Porty.app
```

Click the **Porty** icon in the menu bar. Already running a dev server? Give it a few seconds to appear. Otherwise, choose **Add project** and select a trusted folder with a `package.json` and a `dev` script.

For development, run `cargo run --locked`. The packaging script creates a locally signed app without Apple notarization.

## From the menu bar

| To do this | Use |
| --- | --- |
| Open a running app | Click its port to visit `http://localhost:<port>`. |
| Restart one service | Toggle it off and back on. The other services keep running. |
| Clean up after a merge | Click the broom, review the branches and ports, then confirm to stop the listed servers. |
| Find a stopped worktree | Choose **Show stopped servers on merged branches**. Running servers always stay visible. |
| Change appearance | Open **Settings** and choose System, Light or Dark. |
| Hide the popup | Press <kbd>Esc</kbd>. **Quit** also stops servers launched by Porty. |

## Connect your coding assistant

Porty includes a local [Model Context Protocol server](docs/mcp.md). Open **Settings → MCP connections** to add Codex or Claude Code, or copy the configuration for another client.

> Which branch is serving port 5173? Open its frontend and leave the API running.

The assistant can list servers, open ports, start saved projects and stop servers Porty launched. Move Porty to its permanent location before connecting. Clients store the path to the executable.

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

Local processes running as your user can request that Porty start saved projects. Only add or toggle projects whose scripts you trust.

</details>

## Contributing

Porty is built with Rust, [GPUI](https://gpui.rs/) and AppKit. See the [contributing guide](CONTRIBUTING.md) for local checks and bug reports.

## License

Copyright © 2026 Porty contributors. Licensed under the [GNU Affero General Public License v3.0 only](LICENSE).
