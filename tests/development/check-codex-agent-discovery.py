"""Run a no-credential loopback fixture and check the installed Codex agent type list."""

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import threading
import tomllib


ROLE = re.compile(r"^vss_[a-i]\d{2}$")


def advertised_roles(tools):
    """Read the role list from spawn_agent, including the namespaced tool form."""
    for tool in tools:
        if tool.get("type") == "namespace":
            yield from advertised_roles(tool.get("tools", []))
        if tool.get("name") != "spawn_agent":
            continue
        parameter = tool["parameters"]["properties"].get("agent_type", {})
        description = parameter.get("description", "")
        for name, body in re.findall(r"(?ms)^(vss_[a-i]\d{2}): \{\n(.*?)^\}", description):
            model = re.search(r"model is set to \x60([^\x60]+)\x60", body)
            effort = re.search(r"reasoning effort is set to \x60([^\x60]+)\x60", body)
            yield name, (model[1] if model else None, effort[1] if effort else None)


def probe(codex, root, trusted):
    common_dir = subprocess.check_output(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
        cwd=root, text=True,
    ).strip()
    trust_roots = {str(Path(common_dir).parent).lower(), str(root).lower()}
    wanted = {}
    if trusted:
        for path in (root / ".codex/agents").glob("*.toml"):
            with path.open("rb") as handle:
                config = tomllib.load(handle)
            if ROLE.fullmatch(path.stem):
                wanted[path.stem] = config["model"], config["model_reasoning_effort"]
        if not wanted:
            raise ValueError("Trusted worktree does not contain any VSS role files")
    observations = []

    class Fixture(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def send(self, data, content_type):
            self.send_response(200)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            self.send(b'{"models":[]}', "application/json")

        def do_POST(self):
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 < size <= 8_388_608:
                self.send_error(400)
                return
            request = json.loads(self.rfile.read(size))
            observations.append(list(advertised_roles(request.get("tools", []))))
            content = {"type": "output_text", "text": "VSS_DISCOVERY_FIXTURE", "annotations": []}
            message = {
                "id": "msg_vss_fixture", "type": "message", "status": "completed",
                "role": "assistant", "content": [content],
            }
            response = {
                "id": "resp_vss_fixture", "object": "response", "created_at": 0,
                "model": request["model"], "status": "completed", "output": [message],
                "usage": {"input_tokens": 0, "output_tokens": 0, "total_tokens": 0},
            }
            events = [
                {"type": "response.created", "response": dict(response, status="in_progress", output=[])},
                {"type": "response.output_item.added", "output_index": 0,
                 "item": dict(message, status="in_progress", content=[])},
                {"type": "response.output_item.done", "output_index": 0, "item": message},
                {"type": "response.completed", "response": response},
            ]
            body = "".join(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n" for event in events)
            self.send(body.encode(), "text/event-stream")

    with tempfile.TemporaryDirectory(prefix="vss-agent-discovery-") as temp:
        with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
            port = server.server_address[1]
            trust = "trusted" if trusted else "untrusted"
            config = [
                'model_provider = "vss_fixture"',
                'model = "fixture"',
                'web_search = "disabled"',
                "[model_providers.vss_fixture]",
                'name = "VSS loopback fixture"',
                f'base_url = "http://127.0.0.1:{port}/v1"',
                'env_key = "VSS_FIXTURE_KEY"',
                'wire_api = "responses"',
                "requires_openai_auth = false",
                "request_max_retries = 0",
                "stream_max_retries = 0",
            ]
            for path in sorted(trust_roots):
                config += [f"[projects.{json.dumps(path, ensure_ascii=False)}]", f'trust_level = "{trust}"']
            Path(temp, "config.toml").write_text("\n".join(config) + "\n", encoding="utf-8")
            # Deliberately omit auth, credential and proxy variables from the child.
            system_vars = {
                "PATH", "SYSTEMROOT", "WINDIR", "COMSPEC", "USERPROFILE", "LOCALAPPDATA",
                "APPDATA", "TEMP", "TMP", "PROGRAMDATA", "PATHEXT", "SYSTEMDRIVE",
            }
            env = {key: value for key, value in os.environ.items() if key.upper() in system_vars}
            env.update(CODEX_HOME=temp, VSS_FIXTURE_KEY="synthetic-no-credential", NO_PROXY="127.0.0.1")
            worker = threading.Thread(target=server.serve_forever, daemon=True)
            worker.start()
            try:
                args = [
                    codex, "exec", "--strict-config", "--sandbox", "read-only", "--ephemeral",
                    "--json", "--color", "never", "-c", 'approval_policy="never"',
                    "-c", 'windows.sandbox="unelevated"',
                    "--disable", "apps", "--disable", "hooks", "--disable", "plugins",
                    "--disable", "memories", "--disable", "code_mode",
                    "Return the fixture response. Do not use tools.",
                ]
                result = subprocess.run(
                    args, cwd=root, env=env, timeout=30, stdin=subprocess.DEVNULL,
                    capture_output=True, encoding="utf-8", errors="replace",
                )
            finally:
                server.shutdown()
                worker.join(timeout=2)

    if result.returncode or not observations or "VSS_DISCOVERY_FIXTURE" not in result.stdout:
        raise ValueError(f"Fixture did not complete (exit={result.returncode}, requests={len(observations)})")
    for roles in observations:
        actual = dict(roles)
        if len(roles) != len(actual) or actual != wanted:
            changed = sorted(key for key in actual.keys() & wanted.keys() if actual[key] != wanted[key])
            raise ValueError(
                f"trusted={trusted}: missing={sorted(wanted.keys()-actual.keys())}, "
                f"extra={sorted(actual.keys()-wanted.keys())}, mismatched={changed}, "
                f"duplicates={len(roles)-len(actual)}"
            )
    print(f"PASS: trusted={trusted}; {len(wanted)} project role names and model/effort hints match")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--codex", default="codex", help="installed Codex executable")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    try:
        probe(args.codex, root, True)
        probe(args.codex, root, False)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"FAIL: {error}")
