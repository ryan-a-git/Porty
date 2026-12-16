# Connect Porty to an MCP client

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

## Tools

| Tool | Arguments | Result |
| --- | --- | --- |
| `list` | None | Project paths, branches, ports and whether Porty manages each server |
| `start` | `path` | Starts a saved project |
| `stop` | `path` | Stops a server Porty started |
| `open` | `path`, optional `port` | Opens a listening port in the default browser |

Use the absolute `path` returned by `list`. Start and stop return when Porty accepts the request. Call `list` again to check the result.

## Local access

Only add or toggle projects whose scripts you trust. MCP can stop only servers started by Porty. Local processes running as your user can request that Porty start saved projects. Porty stores project paths, the local socket and combined server output in `~/Library/Application Support/Porty/`. The log may contain sensitive output and currently has no rotation.
