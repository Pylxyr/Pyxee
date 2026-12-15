"""Compare the primary shared profiles. Never import the upstream checkout."""
import argparse
import ast
from pathlib import Path
import re

TABLE = Path(__file__).resolve().parents[1] / "crates/sources/src/innertube.rs"
SHARED = {"visionos", "web", "web_music", "web_creator", "android", "ios", "tv"}


def fields(node):
    return {k.value: v for k, v in zip(node.keys, node.values) if isinstance(k, ast.Constant)}


def compare(upstream, rust, names=SHARED):
    tree = ast.parse(upstream)
    table = next(n.value for n in tree.body if isinstance(n, ast.Assign) and
                 any(isinstance(t, ast.Name) and t.id == "INNERTUBE_CLIENTS" for t in n.targets))
    clients = fields(table)
    for key in sorted(names):
        if key not in clients:
            yield f"{key} missing upstream"
            continue
        data = fields(clients[key])
        client = fields(fields(data["INNERTUBE_CONTEXT"])["client"])
        name = ast.literal_eval(client["clientName"])
        version = ast.literal_eval(client["clientVersion"])
        number = str(ast.literal_eval(data["INNERTUBE_CONTEXT_CLIENT_NAME"]))
        js = ast.literal_eval(data.get("REQUIRE_JS_PLAYER", ast.Constant(True)))
        match = re.search(r'key:\s*"' + re.escape(name) + r'",([^}]+)', rust)
        if not match:
            yield f"{key} has no matching local profile"
            continue
        block = match[1]
        for field, expected in [("version", version), ("id", number)]:
            if f'{field}: "{expected}"' not in block:
                yield f"{key} {field} differs"
        if ("javascript: true" in block) != js:
            yield f"{key} JavaScript requirement differs"


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("base", type=Path)
    args = parser.parse_args()
    for diff in compare(args.base.read_text(encoding="utf8"), TABLE.read_text(encoding="utf8")):
        print(diff)
