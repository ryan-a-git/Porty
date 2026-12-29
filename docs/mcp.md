# Connect Porty to an MCP client

On first launch, Porty offers to move itself to Applications, then lists the agents installed on your Mac and connects the ones you select. Restart an agent after connecting it.

| Agent | Where Porty adds itself |
| --- | --- |
| Claude Code | `claude mcp add --scope user` |
| Codex | `codex mcp add` |
| Claude Desktop | `~/Library/Application Support/Claude/claude_desktop_config.json` |
| Cursor | `~/.cursor/mcp.json` |
| Windsurf | `~/.codeium/windsurf/mcp_config.json` |
| VS Code | `~/Library/Application Support/Code/User/mcp.json` |
| Gemini CLI | `~/.gemini/settings.json` |
| opencode | `~/.config/opencode/opencode.json` |
| Zed | `~/.config/zed/settings.json` |

Porty edits only its own `porty` entry. Comments, key order and the rest of each file stay as they were. A file that isn't valid JSON is left unchanged and shown with the error.

**Settings → MCP connections** shows each agent's status, with buttons to connect, update or remove Porty. From Terminal:

```sh
/Applications/Porty.app/Contents/MacOS/porty agents          # status
/Applications/Porty.app/Contents/MacOS/porty agents connect  # connect every installed agent
/Applications/Porty.app/Contents/MacOS/porty agents remove   # remove Porty from every agent
```

When Porty runs from Applications, each launch points agents that use an older Porty path at the current copy.

For other clients, select **Copy MCP config for another client**, or use this stdio configuration:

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

## Tools

| Tool | Arguments | Result |
| --- | --- | --- |
| `list` | None | Project paths, branches, ports and whether Porty manages each server |
| `start` | `path` | Starts a project's dev script and saves the project if it's new. Returns its ports and URLs once it listens |
| `restart` | `path` | Restarts a dev server, including one started outside Porty, or starts it if it's stopped. Returns its ports and URLs once it listens |
| `stop` | `path` | Stops a dev server, including one started outside Porty, and waits for it to exit |
| `open` | `path`, optional `port` | Opens a listening port in the default browser |

Pass the absolute path of the folder that holds `package.json`. Start and restart wait up to 25 seconds for the server to listen. A server that exits first returns an error that points to the log.

Porty sends instructions to connected agents telling them to run dev servers through these tools instead of the shell.

## Local access

Only add or toggle projects whose scripts you trust. MCP can stop any dev server Porty lists, including ones started outside Porty. Local processes running as your user can ask Porty to start the dev script of any folder with a `package.json`. Porty stores project paths, the local socket and combined server output in `~/Library/Application Support/Porty/`. The log may contain sensitive output and currently has no rotation.
