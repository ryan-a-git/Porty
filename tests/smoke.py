"""Run an isolated Porty instance with a disposable Node project on macOS."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def wait_for(predicate):
    for _ in range(100):
        if predicate():
            return
        time.sleep(0.2)
    raise TimeoutError(predicate)


binary = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory(dir="/tmp") as root:
    home = Path(root).resolve()
    project = home / "fixture"
    project.mkdir()
    (project / "package.json").write_text(json.dumps({"scripts": {"dev": "node index.js"}}))
    (project / "index.js").write_text(
        "require('http').createServer((req,res)=>res.end('ok')).listen(0,'127.0.0.1');"
    )
    data = home / "Library/Application Support/Porty"
    data.mkdir(parents=True)
    (data / "projects.json").write_text(json.dumps([str(project)]))
    env = dict(os.environ, HOME=str(home))
    app = subprocess.Popen([binary], env=env)
    client = subprocess.Popen([binary, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True, env=env)

    def rpc(method, **params):
        client.stdin.write(json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params)) + "\n")
        client.stdin.flush()
        return json.loads(client.stdout.readline())["result"]

    def call(name, **args):
        result = rpc("tools/call", name=name, arguments=args)
        assert not result["isError"], result
        return json.loads(result["content"][0]["text"])

    def row():
        assert app.poll() is None
        return next(r for r in call("list") if r["path"] == str(project))

    try:
        wait_for(lambda: (data / "porty.sock").exists())
        assert rpc("initialize", protocolVersion="2025-11-25")["serverInfo"]["name"] == "porty"
        assert {t["name"] for t in rpc("tools/list")["tools"]} == {"start", "stop", "open", "list"}
        assert row()["saved"] and not row()["managed"]
        call("start", path=str(project))
        wait_for(lambda: row()["ports"])
        assert row()["managed"]
        print("Porty detected the fixture on", row()["ports"], flush=True)
        call("stop", path=str(project))
        wait_for(lambda: not row()["managed"] and not row()["ports"])
        print("MCP initialize, tools, list, start, discovery and stop passed")
    finally:
        if app.poll() is None and (data / "porty.sock").exists():
            rpc("tools/call", name="stop", arguments={"path": str(project)})
        client.stdin.close()
        client.wait(timeout=5)
        if app.poll() is None:
            app.terminate()
        app.wait(timeout=5)
