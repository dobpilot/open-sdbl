"""Opt-in smoke test using transient per-user systemd services on loopback."""

from contextlib import contextmanager
from http.client import HTTPConnection
from pathlib import Path
import json
import secrets
import selectors
import subprocess
import sys
import tempfile


@contextmanager
def instance(binary, directory, name, token, with_env):
    unit = f"open-sdbl-mcp-test-{secrets.token_hex(5)}@{name}.service"
    config = directory / f"{name}.toml"
    env = directory / f"{name}.env"
    (directory / f"{name}.token").write_text(token)
    (directory / f"{name}.password").write_text("synthetic-test-password")
    config.write_text(f"""
listen = "127.0.0.1:0"
database = "{name}"
pgwire_host = "127.0.0.1"
pgwire_port = 1
pgwire_user = "reader"
pgwire_password_file = "{name}.password"
token_file = "{name}.token"
""")
    if with_env:
        # Startup must depend on systemd resolving the override.
        with config.open("a") as file:
            file.write('allowed_host = "unused.example.org"\n')
        env.write_text(f"SDBL_MCP_ALLOWED_HOST={name}.example.org\n")
    with subprocess.Popen(
        ["systemd-run", "--user", "--quiet", "--collect", "--wait", "--pipe",
         f"--unit={unit}", f"--property=EnvironmentFile=-{env}",
         str(binary), "--config", str(config)],
        stdin=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
    ) as process:
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(process.stderr, selectors.EVENT_READ)
                if not selector.select(timeout=15):
                    raise TimeoutError("MCP startup timed out")
                line = process.stderr.readline().strip()
            prefix = "open-sdbl-mcp listening on 127.0.0.1:"
            if not line.startswith(prefix):
                raise RuntimeError(f"Unexpected startup result: {line}")
            yield int(line.removeprefix(prefix))
        finally:
            if process.poll() is None:
                subprocess.run(["systemctl", "--user", "stop", unit], check=True, timeout=15)
            if process.wait(timeout=15) != 0:
                raise RuntimeError(f"{unit} failed")


def discovery(port, token, host="localhost"):
    connection = HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        connection.request("POST", "/mcp",
            body='{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}',
            headers={"Host": host, "Authorization": f"Bearer {token}",
                     "Accept": "application/json, text/event-stream",
                     "Content-Type": "application/json", "MCP-Protocol-Version": "2025-11-25"})
        response = connection.getresponse()
        data = response.read()
        if response.status == 200:
            assert b"report_datasets" in data
        return response.status
    finally:
        connection.close()


def check_probes(port, token):
    connection = HTTPConnection("127.0.0.1", port, timeout=7)
    try:
        connection.request("GET", "/health")
        response = connection.getresponse()
        assert response.status == 200 and json.load(response) == {"status": "ok"}
        connection.request("GET", "/ready", headers={"Authorization": f"Bearer {token}"})
        response = connection.getresponse()
        assert response.status == 503
        assert response.getheader("Cache-Control") == "no-store"
        assert json.load(response) == {"status": "not_ready", "error": "gateway_unavailable"}
    finally:
        connection.close()


if __name__ == "__main__":
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/open-sdbl-mcp").resolve(strict=True)
    first, second = secrets.token_hex(32), secrets.token_hex(32)
    with tempfile.TemporaryDirectory() as directory:
        folder = Path(directory)
        with instance(binary, folder, "sales", first, True) as sales:
            with instance(binary, folder, "finance", second, False) as finance:
                assert sales != finance
                check_probes(sales, first)
                check_probes(finance, second)
                assert discovery(sales, first, "sales.example.org") == 200
                assert discovery(sales, first, "unused.example.org") == 403
                assert discovery(sales, second) == 401
                assert discovery(finance, first) == 401
                assert discovery(finance, second) == 200
            assert discovery(sales, first) == 200
    print("Both transient MCP instances passed and stopped")
