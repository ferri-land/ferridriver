#!/usr/bin/env python3
"""Records what ferridriver does today, so that a later build can be held to it.

    baseline.py results --out DIR [--project P]... [--repeat N]
    baseline.py speed   --out FILE [--against OLD_BINARY] [--browser B]... [--rounds N] [--pages 1,10,50]
    baseline.py surface --out DIR
    baseline.py compare OLD NEW
    baseline.py features DIR

`results` runs the whole end-to-end suite of each project and keeps the outcome of
every test by its name. With --repeat a test that did not always end the same is
kept as flaky. The suite runs from a copy of the tests whose ports start at
--port-base, so that it and another checkout's do not share a fixture server.

`speed` measures in rounds. With --against, every round runs both binaries, one
right after the other and in turns first, and what is judged is the ratio within a
round: load that comes and goes meets both. Numbers of two separate runs are
never compared, since the machine is not the same twice. The change of a number is
the median ratio with a 95% interval from resampling the rounds; "slower" is said
only where that whole interval is beyond --allow (3% by default), and "open" where the rounds
do not tell. Run it once with the same binary on both sides to see the noise.

`surface` keeps the public API of the Rust crates (from rustdoc's JSON, which the
toolchain of the repository writes when told it may), the keys of the configuration,
the declarations of the TypeScript packages, the help of every command, and the MCP
tools with their schemas, as text to be diffed.

`compare` tells two `results` or `surface` directories apart, and exits 1 when a
test that passed no longer does.

`features` reads `results` by what the tests need: for each project and feature, how many
of the tests that need it passed and failed, were skipped for another reason, or were not
offered, since the browser lacks the feature.

A browser that is not installed is named and left out. Browsers are looked for
where ferridriver looks, so FERRIDRIVER_BROWSERS_PATH gives a run a cache of its own.

The binary is target/release-fast/ferridriver or $FERRIDRIVER.
"""

import argparse
import difflib
import json
import os
import pathlib
import platform
import random
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
PROJECTS = ["chromium", "chromium-ws", "firefox", "firefox-bidi", "webkit", "lightpanda", "blood-browser", "ladybird"]
BROWSERS = ["chromium", "chromium-ws", "firefox", "firefox-bidi", "webkit", "lightpanda", "blood-browser", "ladybird"]
PORTS = 4783


def binary():
    told = os.environ.get("FERRIDRIVER")
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    return pathlib.Path(told) if told else target / "release-fast" / "ferridriver"


def about(path):
    git = lambda *args, at=ROOT: subprocess.run(["git", "-C", str(at), *args], capture_output=True, text=True).stdout.strip()
    return {
        "binary": subprocess.run([str(path), "--version"], capture_output=True, text=True).stdout.strip(),
        "commit": git("rev-parse", "HEAD"),
        "ferrimock": git("rev-parse", "HEAD", at=ROOT.parent / "ferrimock"),
        "machine": f"{platform.system()} {platform.release()} {platform.machine()}, {os.cpu_count()} cores",
        "load": os.getloadavg(),
        "at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
    }


def tree(into, port_base, tools):
    """A copy of the suite on ports of its own."""
    for name in ("tests", "extensions", "__snapshots__"):
        if (ROOT / name).exists():
            shutil.copytree(ROOT / name, into / name, symlinks=True)
    for name in ("ferridriver.toml", "package.json", "tsconfig.json"):
        if (ROOT / name).exists():
            shutil.copy(ROOT / name, into / name)
    (into / "node_modules").symlink_to(ROOT / "node_modules")
    built = into / "target" / "debug"
    built.mkdir(parents=True)
    for tool in ("ferridriver", "ferridriver-fixtures"):
        (built / tool).symlink_to(tools / tool)
    texts = [into / "ferridriver.toml", *(p for p in (into / "tests").rglob("*") if p.suffix in {".ts", ".mjs", ".js", ".toml", ".feature", ".html"})]
    for path in texts:
        text = path.read_text(errors="surrogateescape")
        moved = re.sub(rf"\b{PORTS}(\d)\b", lambda m: str(port_base + int(m[1])), text)
        if moved != text:
            path.write_text(moved, errors="surrogateescape")


def outcomes(report):
    """Each test by file, titles and place among those of the same name."""
    found = {}

    def walk(suite, titles):
        for spec in suite.get("specs", []):
            name = " › ".join([*titles, spec["title"]])
            for test in spec["tests"]:
                key, n = name, 2
                while key in found:
                    key, n = f"{name} ({n})", n + 1
                results = test.get("results") or [{}]
                last = results[-1]
                error = (last.get("error") or (last.get("errors") or [{}])[0] or {}).get("message", "")
                status = test.get("status") or last.get("status")
                found[key] = {"status": status, "ms": last.get("duration")}
                annotations = test.get("annotations") or []
                told = lambda kind: [a.get("description") or "" for a in annotations if a["type"] == kind]
                if told("needs"):
                    found[key]["needs"] = list(dict.fromkeys(told("needs")))
                if status == "skipped" and told("skip"):
                    found[key]["why"] = told("skip")
                if status not in ("expected", "skipped") and error:
                    found[key]["error"] = re.sub(r"\x1b\[[0-9;]*m", "", error).split("\n\n")[0][:400]
        for inner in suite.get("suites", []):
            title = inner.get("title") or ""
            walk(inner, [*titles, title] if title else titles)

    for suite in report["suites"]:
        walk(suite, [suite.get("title") or suite.get("file") or ""])
    return found


def results(args):
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    path = binary().resolve()
    (out / "about.json").write_text(json.dumps(about(path), indent=2) + "\n")
    with tempfile.TemporaryDirectory(prefix="ferridriver-baseline-") as home:
        home = pathlib.Path(home)
        (home / "suite").mkdir()
        tree(home / "suite", args.port_base, path.parent)
        for project in args.project or PROJECTS:
            runs = []
            for n in range(args.repeat):
                report = home / f"{project}-{n}.json"
                started = time.monotonic()
                with open(out / f"{project}.log", "w") as log:
                    ended = subprocess.run(
                        [str(path), "test", "--headless", "--project", project, "--workers", str(args.workers), "--retries", "0", "--reporter", f"json={report}"],
                        cwd=home / "suite",
                        stdout=log,
                        stderr=subprocess.STDOUT,
                        env={**os.environ, "CI": ""},
                    )
                if not report.exists():
                    print(f"{project}: no report, exit {ended.returncode}: see {out / (project + '.log')}", file=sys.stderr)
                    break
                runs.append(outcomes(json.loads(report.read_text())))
                print(f"{project} {n + 1}/{args.repeat}: {tally(runs[-1])}, {time.monotonic() - started:.0f}s", flush=True)
            if not runs:
                continue
            tests = {}
            for name in sorted(set().union(*runs)):
                seen = [run[name] for run in runs if name in run]
                told = {one["status"] for one in seen}
                tests[name] = {"status": told.pop() if len(told) == 1 else "flaky"}
                for key in ("needs", "why", "error"):
                    if kept := next((one[key] for one in seen if key in one), None):
                        tests[name][key] = kept
            (out / f"{project}.json").write_text(json.dumps(tests, indent=1, ensure_ascii=False) + "\n")


def tally(tests):
    counts = {}
    for test in tests.values():
        counts[test["status"]] = counts.get(test["status"], 0) + 1
    return ", ".join(f"{count} {status}" for status, count in sorted(counts.items()))


def measured(path, browser, pages):
    asked = {"name": browser, "pages": pages}
    if browser == "chromium-ws":
        asked |= {"name": "chromium", "transport": "ws"}
    if browser == "firefox-bidi":
        asked |= {"name": "firefox", "channel": "moz-firefox"}
    ran = subprocess.run(
        [str(path), "run", "--no-inherit", str(HERE / "measure.ts"), "--", json.dumps(asked)],
        capture_output=True,
        text=True,
        timeout=600,
    )
    if ran.returncode:
        raise RuntimeError(ran.stderr.strip()[-400:])
    told = json.loads(ran.stdout[ran.stdout.index("{") :])
    numbers = {f"{k} (ms)": v for k, v in told["numbers"].items()}
    for count, memory in told["memories"].items():
        numbers[f"memory at {count} (MB)"] = memory and memory["owned"]
    failed = {what if what.startswith("memory") else f"{what} (ms)": why for what, why in told["failed"].items()}
    return told["version"], numbers, {what if what in numbers else f"{what} (MB)": why for what, why in failed.items()}


def interval(ratios):
    rng = random.Random(1)
    medians = sorted(statistics.median(rng.choices(ratios, k=len(ratios))) for _ in range(2000))
    return medians[49], medians[1949]


def speed(args):
    new = binary().resolve()
    old = pathlib.Path(args.against).resolve() if args.against else None
    pages = [int(n) for n in args.pages.split(",") if n]
    told = {"about": about(new), "against": about(old) if old else None, "browsers": {}}
    worse = False
    for browser in args.browser or BROWSERS:
        try:
            measured(new, browser, [])  # Not counted: the files are read from disk once.
        except (RuntimeError, subprocess.TimeoutExpired) as error:
            print(f"\n{browser}: left out, {error}")
            told["browsers"][browser] = {"error": str(error)}
            continue
        rounds, version, failed = [], None, {}
        for n in range(args.rounds):
            order = [("new", new)] + ([("old", old)] if old else [])
            row = {}
            for side, path in order if n % 2 else reversed(order):
                version, row[side], why = measured(path, browser, pages)
                failed |= why
            rounds.append(row)
        print(f"\n{browser} ({version}), {args.rounds} rounds")
        summary = {}
        for what in rounds[0]["new"]:
            values = [row["new"][what] for row in rounds if row["new"].get(what) is not None]
            if not values:
                summary[what] = {"error": failed.get(what)}
                print(f"  {what:24} none: {failed.get(what)}")
                continue
            middle = statistics.median(values)
            spread = statistics.median(abs(value - middle) for value in values) / middle * 100
            summary[what] = {"median": middle, "spread %": spread, "values": values}
            line = f"  {what:24} {middle:9.3f}  ±{spread:4.1f}%"
            pairs = [(row["old"][what], row["new"][what]) for row in rounds if old and row["old"].get(what) and row["new"].get(what)]
            if pairs:
                ratios = [after / before for before, after in pairs]
                low, high = interval(ratios)
                limit = 1 + args.allow / 100
                verdict = "slower" if low > limit else "faster" if high < 1 / limit else "same" if high < limit and low > 1 / limit else "open"
                worse |= verdict == "slower"
                summary[what] |= {"ratio": statistics.median(ratios), "low": low, "high": high, "verdict": verdict}
                line += f"   {(statistics.median(ratios) - 1) * 100:+6.1f}% [{(low - 1) * 100:+.1f}, {(high - 1) * 100:+.1f}]  {verdict}"
            print(line, flush=True)
        told["browsers"][browser] = {"version": version, "numbers": summary}
    pathlib.Path(args.out).write_text(json.dumps(told, indent=1) + "\n")
    return int(worse)


def commands(path, words=()):
    """The help of a command and of all under it."""
    text = subprocess.run([str(path), *words, "--help"], capture_output=True, text=True).stdout
    yield " ".join(["ferridriver", *words]), text
    under = re.search(r"\n(?:Commands|Subcommands):\n(.*?)(?:\n\n[A-Z]|\Z)", text, re.S)
    for name in re.findall(r"^  ([a-z][\w-]*)", under[1], re.M) if under else []:
        if name != "help":
            yield from commands(path, (*words, name))


def rust_items(crate, target):
    """The public items of a crate, one signature-free path a line with its kind, and the fields and variants of types."""
    ran = subprocess.run(
        ["cargo", "rustdoc", "--locked", "-p", crate, "--lib", "--", "-Z", "unstable-options", "--output-format", "json"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        env={**os.environ, "CARGO_TARGET_DIR": str(target), "RUSTC_BOOTSTRAP": "1"},
    )
    if ran.returncode:
        return f"not recorded: {ran.stderr.strip().splitlines()[-1]}\n"
    doc = json.loads((target / "doc" / f"{crate.replace('-', '_')}.json").read_text())
    index, lines = doc["index"], set()

    def walk(ident, path):
        item = index.get(str(ident))
        if not item or item.get("visibility") not in ("public", "default"):
            return
        kind, inner = next(iter(item["inner"].items()))
        name = item.get("name")
        if kind == "use":
            lines.add(f"use {'::'.join(path)}::{inner['name']} = {inner['source']}")
            return
        here = [*path, name] if name else path
        if name:
            shape = json.dumps(inner.get("sig") or inner.get("type") or (inner if kind == "struct_field" else ""), sort_keys=True)
            shape = re.sub(r'"id": \d+, |"args": null, |, "id": \d+', "", shape)
            lines.add(f"{kind} {'::'.join(here)} {shape if len(shape) > 4 else ''}".rstrip())
        for key in ("items", "variants"):
            for child in inner.get(key) or []:
                walk(child, here)
        fields = inner.get("kind", {})
        for child in (fields.get("plain", {}) if isinstance(fields, dict) else {}).get("fields", []):
            walk(child, here)
        for block in inner.get("impls") or []:
            body = index.get(str(block), {}).get("inner", {}).get("impl", {})
            if body.get("trait") is None:
                for child in body.get("items", []):
                    walk(child, here)

    walk(doc["root"], [])
    return "\n".join(sorted(lines)) + "\n"


def config_keys():
    """Every key of the configuration as it is written in a file, by the type that holds it."""
    source = ROOT / "crates/ferridriver-config/src"
    lines = set()
    for file in sorted(source.rglob("*.rs")):
        if "tests" in file.name:
            continue
        text = file.read_text().split("#[cfg(test)]\nmod ")[0]
        for attributes, kind, name, body in re.findall(r"((?:^#\[[^\n]*\]\n)*)^pub (struct|enum) (\w+) \{\n(.*?)^\}", text, re.M | re.S):
            if "Deserialize" not in attributes:
                continue
            style = re.search(r'rename_all = "(\w+)"', attributes)
            pending = []
            for line in body.splitlines():
                line = line.strip()
                if line.startswith("#[serde("):
                    pending.append(line)
                field = re.match(r"(?:pub )?(\w+)(?:: (.*?))?,?$", line)
                if not field or line.startswith(("//", "#")):
                    continue
                told, pending = " ".join(pending), []
                if re.search(r"\bskip\b", told):
                    continue
                renamed = re.search(r'rename = "([^"]+)"', told)
                key = renamed[1] if renamed else camel(field[1]) if style and style[1] == "camelCase" else field[1]
                also = "".join(f" also {old}" for old in re.findall(r'alias = "([^"]+)"', told))
                lines.add(f"{name}.{key}: {field[2] or kind}{also}")
    return "\n".join(sorted(lines)) + "\n"


def camel(name):
    first, *rest = name.split("_")
    return first[:1].lower() + first[1:] + "".join(part.capitalize() for part in rest)


def mcp_tools(path):
    asks = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "baseline", "version": "1"}}},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
    ]
    child = subprocess.Popen([str(path), "mcp", "--no-inherit", "--headless"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    try:
        for ask in asks:
            child.stdin.write(json.dumps(ask) + "\n")
            child.stdin.flush()
        for line in child.stdout:
            answer = json.loads(line)
            if answer.get("id") == 2:
                return json.dumps(sorted(answer["result"]["tools"], key=lambda tool: tool["name"]), indent=1, sort_keys=True) + "\n"
    finally:
        child.stdin.close()
        child.wait(timeout=20)
    return "no answer\n"


def surface(args):
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    path = binary().resolve()
    (out / "cli.txt").write_text("\n".join(f"### {name}\n{text}" for name, text in commands(path)))
    (out / "mcp.json").write_text(mcp_tools(path))
    (out / "config-keys.txt").write_text(config_keys())
    declarations = sorted((ROOT / "crates/ferridriver-types/packages").glob("*/*.d.ts"))
    node = ROOT / "crates/ferridriver-node/index.d.ts"
    for file in [*declarations, *([node] if node.exists() else [])]:
        name = file.relative_to(ROOT / "crates").as_posix().replace("/", "_")
        (out / name).write_text(re.sub(r"/\*\*.*?\*/\s*", "", file.read_text(), flags=re.S))
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "surface"
    for crate in ("ferridriver", "ferridriver-config"):
        (out / f"{crate}.rust.txt").write_text(rust_items(crate, target))
    for file in sorted(out.iterdir()):
        print(f"{file.name}: {len(file.read_text().splitlines())} lines")


def compare(args):
    old, new = pathlib.Path(args.old), pathlib.Path(args.new)
    broken = False
    for before in sorted(old.iterdir()):
        after = new / before.name
        if before.suffix == ".log" or before.name == "about.json":
            continue
        if not after.exists():
            print(f"{before.name}: missing")
            continue
        try:
            was, now = json.loads(before.read_text()), json.loads(after.read_text())
        except ValueError:
            was = now = None
        if isinstance(was, dict) and isinstance(now, dict):
            print(f"{before.stem}: {tally(was)} -> {tally(now)}")
            for name in sorted(was.keys() | now.keys()):
                a, b = (side.get(name, {}).get("status", "absent") for side in (was, now))
                if a != b:
                    lost = a == "expected"
                    broken |= lost
                    print(f"  {'LOST ' if lost else '     '}{a} -> {b}: {name}")
            continue
        changes = [
            line
            for line in difflib.unified_diff(before.read_text().splitlines(), after.read_text().splitlines(), lineterm="", n=0)
            if line[:1] in "+-" and line[:3] not in ("+++", "---")
        ]
        print(f"{before.name}: {len(changes)} lines differ")
        for line in changes[: args.lines]:
            print(f"  {line[:200]}")
    return int(broken)


OUTCOMES = {"expected": "passed", "unexpected": "failed"}


def features(args):
    for path in sorted(pathlib.Path(args.dir).glob("*.json")):
        if path.name == "about.json":
            continue
        found = {}
        for test in json.loads(path.read_text()).values():
            for feature in test.get("needs", []):
                lacks = any(f" has no {feature}: " in why for why in test.get("why", []))
                how = "not offered" if lacks else OUTCOMES.get(test["status"], test["status"])
                found.setdefault(feature, {}).setdefault(how, []).append(test)
        print(f"{path.stem}:")
        for feature, ended in sorted(found.items()):
            print(f"  {feature}: " + ", ".join(f"{len(tests)} {how}" for how, tests in sorted(ended.items())))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ways = parser.add_subparsers(required=True)
    way = ways.add_parser("results")
    way.set_defaults(do=results)
    way.add_argument("--out", required=True)
    way.add_argument("--project", action="append")
    way.add_argument("--repeat", type=int, default=1)
    way.add_argument("--workers", type=int, default=8)
    way.add_argument("--port-base", type=int, default=8430)
    way = ways.add_parser("speed")
    way.set_defaults(do=speed)
    way.add_argument("--out", required=True)
    way.add_argument("--against")
    way.add_argument("--browser", action="append")
    way.add_argument("--rounds", type=int, default=15)
    way.add_argument("--pages", default="")
    way.add_argument("--allow", type=float, default=3)
    way = ways.add_parser("surface")
    way.set_defaults(do=surface)
    way.add_argument("--out", required=True)
    way = ways.add_parser("compare")
    way.set_defaults(do=compare)
    way.add_argument("old")
    way.add_argument("new")
    way.add_argument("--lines", type=int, default=40)
    way = ways.add_parser("features")
    way.set_defaults(do=features)
    way.add_argument("dir")
    args = parser.parse_args()
    sys.exit(args.do(args) or 0)


if __name__ == "__main__":
    main()
