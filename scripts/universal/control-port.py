#!/usr/bin/env python3
"""Whether a web page can take over the port a browser is driven through.

A page that can open the socket its own browser is driven through owns that
browser, and reads local files with it. This tries a server of CDP, BiDi or
Classic WebDriver the way a page can reach it:

  - a WebSocket handshake with the Origin of a stranger, or of a file or a
    sandboxed frame (`null`),
  - a name of the attacker's own that resolves to 127.0.0.1 (DNS rebinding),
    which makes the attacker the same origin, so answers can be read,
  - a POST a page may send without asking first (`text/plain`),
  - an endpoint path that is the same in every launch: no hole by itself, and
    all that stood between a page and the browser where one of the others is.

    control-port.py attack PORT [--path /devtools/browser/ID]
    control-port.py launch NAME -- PROGRAM ARG...

`launch` starts the program, waits for the port, attacks it, and ends it. The
word {port} in the arguments becomes a free one, {dir} an empty directory.
Exits 1 when a page could get in. Python's standard library is all it needs.
"""

import argparse
import base64
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

EVIL = "http://evil.example"
REBOUND = "evil.example"


def ask(port, raw, host="127.0.0.1", wait=4.0):
    """The status and the text of the answer to one request."""
    try:
        with socket.create_connection((host, port), timeout=wait) as conn:
            conn.sendall(raw)
            conn.settimeout(wait)
            got = b""
            while len(got) < 65536:
                try:
                    part = conn.recv(8192)
                except (TimeoutError, socket.timeout):
                    break
                if not part:
                    break
                got += part
                head, _, body = got.partition(b"\r\n\r\n")
                if head.startswith(b"HTTP/1.1 101"):
                    break
                size = re.search(rb"(?i)content-length:\s*(\d+)", head)
                if size and len(body) >= int(size[1]):
                    break
    except OSError as error:
        return 0, str(error)
    status = re.match(rb"HTTP/1\.[01] (\d+)", got)
    return (int(status[1]) if status else 0), got.decode("utf-8", "replace")


def get(port, path, host_header):
    return ask(port, f"GET {path} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n\r\n".encode())


def refusal(answer):
    return answer.partition("\r\n\r\n")[2]


def post(port, path, body, origin, host_header):
    data = body.encode()
    head = (
        f"POST {path} HTTP/1.1\r\nHost: {host_header}\r\n"
        + (f"Origin: {origin}\r\n" if origin else "")
        + f"Content-Type: text/plain\r\nContent-Length: {len(data)}\r\nConnection: close\r\n\r\n"
    )
    return ask(port, head.encode() + data)


def upgrade(port, path, host_header, origin=None):
    key = base64.b64encode(os.urandom(16)).decode()
    lines = [
        f"GET {path} HTTP/1.1",
        f"Host: {host_header}",
        "Connection: Upgrade",
        "Upgrade: websocket",
        "Sec-WebSocket-Version: 13",
        f"Sec-WebSocket-Key: {key}",
    ]
    if origin is not None:
        lines.append(f"Origin: {origin}")
    return ask(port, ("\r\n".join(lines) + "\r\n\r\n").encode())


def endpoint(port):
    """The path of the browser's own endpoint, as /json/version tells it."""
    status, text = get(port, "/json/version", f"127.0.0.1:{port}")
    found = re.search(r'"webSocketDebuggerUrl"\s*:\s*"ws://[^/"]+(/[^"]*)"', text)
    return found[1] if status == 200 and found else None


def attack(port, path=None):
    local, rebound = f"127.0.0.1:{port}", f"{REBOUND}:{port}"
    told = path or endpoint(port)
    # A page cannot know an endpoint that is drawn at random, so what it may
    # try without knowing one counts beside what is refused with one.
    sockets = [p for p in dict.fromkeys([told, "/", "/session", "/devtools/browser"]) if p]
    findings, seen = [], {}

    def note(name, status, open_when, why):
        seen[name] = status
        if status in open_when:
            findings.append(f"{name}: {why}")

    for p in sockets:
        plain, _ = upgrade(port, p, local)
        seen[f"ws {p} no origin"] = plain
        if plain != 101:
            continue
        known = "" if p != told else " (needs the endpoint's path)"
        note(f"ws {p} origin", upgrade(port, p, local, EVIL)[0], {101}, f"a page of another site may connect{known}")
        note(f"ws {p} origin null", upgrade(port, p, local, "null")[0], {101}, f"a sandboxed frame may connect{known}")
        note(
            f"ws {p} rebound",
            upgrade(port, p, rebound, f"http://{rebound}")[0],
            {101},
            f"a name that resolves here may connect{known}",
        )
    for p in ("/json/version", "/json/list", "/json", "/status", "/metrics"):
        if get(port, p, local)[0] == 200:
            status, text = get(port, p, rebound)
            says = "gives the endpoint away" if "webSocketDebuggerUrl" in text else "answers"
            note(f"GET {p} rebound", status, {200}, f"{says} to a name that resolves here")
            _, own = ask(port, f"GET {p} HTTP/1.1\r\nHost: {local}\r\nOrigin: {EVIL}\r\nConnection: close\r\n\r\n".encode())
            if re.search(r"(?i)access-control-allow-origin:\s*(\*|http://evil)", own):
                findings.append(f"GET {p}: readable from any site by CORS")
    # A browser nobody has, so that a server which takes the request starts none.
    body = json.dumps({"capabilities": {"alwaysMatch": {"browserName": "no-such-browser"}}})
    if get(port, "/status", local)[0] == 200:
        # How the server turns the session down says whether it read the
        # request: a refusal of the caller reads differently.
        read = refusal(post(port, "/session", body, None, local)[1])
        for name, origin, host in (("origin", EVIL, local), ("rebound", f"http://{rebound}", rebound)):
            status, text = post(port, "/session", body, origin, host)
            seen[f"POST /session {name}"] = status
            if status == 200 or refusal(text) == read:
                findings.append(f"POST /session {name}: a page may ask for a session")
    return {"port": port, "endpoint": told, "answers": seen, "open": findings, "notes": []}


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def launch(name, command, wait):
    port, home = free_port(), tempfile.mkdtemp(prefix="ferridriver-control-port-")
    command = [word.replace("{port}", str(port)).replace("{dir}", home) for word in command]
    env = dict(os.environ, LIGHTPANDA_DISABLE_TELEMETRY="true")
    child = subprocess.Popen(
        command, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True
    )
    try:
        end = time.monotonic() + wait
        while time.monotonic() < end and child.poll() is None:
            try:
                socket.create_connection(("127.0.0.1", port), timeout=0.2).close()
                break
            except OSError:
                time.sleep(0.05)
        else:
            return {"name": name, "error": f"did not listen (exit {child.poll()})", "open": [], "notes": []}
        time.sleep(0.5)
        first = attack(port)
        return {"name": name, **first}
    finally:
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        child.wait()
        shutil.rmtree(home, ignore_errors=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="do", required=True)
    there = commands.add_parser("attack")
    there.add_argument("port", type=int)
    there.add_argument("--path")
    here = commands.add_parser("launch")
    here.add_argument("name")
    here.add_argument("--wait", type=float, default=20)
    here.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.do == "attack":
        result = attack(args.port, args.path)
    else:
        words = args.command[1:] if args.command[:1] == ["--"] else args.command
        first = launch(args.name, words, args.wait)
        second = launch(args.name, words, args.wait)
        result = first
        if first.get("endpoint") and first["endpoint"] == second.get("endpoint"):
            result["notes"].append(f"endpoint {first['endpoint']} is the same in every launch")
    print(json.dumps(result, indent=2))
    sys.exit(1 if result["open"] else 0)


if __name__ == "__main__":
    main()
