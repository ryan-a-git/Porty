"""Run an isolated Porty instance with a disposable Node project on macOS."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.request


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
        "require('http').createServer((req,res)=>res.end(String(process.pid))).listen(0,'127.0.0.1');"
    )
    # A project Porty hasn't saved, which `start` must save on its own.
    unsaved = home / "unsaved"
    unsaved.mkdir()
    (unsaved / "package.json").write_text(json.dumps({"scripts": {"dev": "node index.js"}}))
    (unsaved / "index.js").write_text((project / "index.js").read_text())
    external = home / "external"
    external.mkdir()
    (external / "package.json").write_text(json.dumps({"scripts": {"dev": "node index.js"}}))
    (external / "index.js").write_text(
        "require('http').createServer((req,res)=>res.end('x')).listen(0,'127.0.0.1');"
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

    def row(path=project):
        assert app.poll() is None
        return next(r for r in call("list") if r["path"] == str(path))

    def pid(url):
        return urllib.request.urlopen(url, timeout=5).read().decode()

    outside = None

    try:
        wait_for(lambda: (data / "porty.sock").exists())
        init = rpc("initialize", protocolVersion="2025-11-25")
        assert init["serverInfo"]["name"] == "porty"
        assert "instead of a shell" in init["instructions"]
        assert {t["name"] for t in rpc("tools/list")["tools"]} == {"start", "stop", "restart", "open", "list"}
        assert row()["saved"] and not row()["managed"]
        started = call("start", path=str(project))
        assert started["ports"] and started["urls"], started
        assert row()["managed"]
        print("Porty detected the fixture on", row()["ports"], flush=True)
        assert call("start", path=str(project))["already_running"]
        first = pid(started["urls"][0])
        restarted = call("restart", path=str(project))
        assert restarted["ports"], restarted
        assert pid(restarted["urls"][0]) != first
        assert call("stop", path=str(project))["stopped"]
        assert not row()["managed"] and not row()["ports"]
        fresh = call("start", path=str(unsaved))
        assert fresh["ports"] and row(unsaved)["saved"], fresh
        assert call("stop", path=str(unsaved))["stopped"]
        # A server started outside Porty must survive restart.
        outside = subprocess.Popen(
            ["node", "index.js"],
            cwd=external,
        )
        wait_for(lambda: any(r["path"] == str(external) and r["ports"] for r in call("list")))
        refused = rpc("tools/call", name="restart", arguments={"path": str(external)})
        assert refused["isError"] and outside.poll() is None, refused
        print("MCP initialize, instructions, tools, start, restart, stop, auto-save and outside-server refusal passed")
    finally:
        if outside:
            outside.terminate()
        if app.poll() is None and (data / "porty.sock").exists():
            for path in (project, unsaved):
                rpc("tools/call", name="stop", arguments={"path": str(path)})
        client.stdin.close()
        client.wait(timeout=5)
        if app.poll() is None:
            app.terminate()
        app.wait(timeout=5)
