"""Collect installed account and updater notices from locked Cargo sources."""
import json
import subprocess
import sys
import zipfile
from pathlib import Path

graph = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--format-version=1", "--features",
    "voryael-kernel/installed-system", "--filter-platform", "x86_64-unknown-linux-gnu",
]))
packages = {p["id"]: p for p in graph["packages"]}
nodes = {n["id"]: n for n in graph["resolve"]["nodes"]}
stack = [i for i, p in packages.items() if p["name"] in ("argon2", "subtle", "zeroize", "ed25519-dalek", "sha2", "triomphe")]
for pkg in graph["workspace_members"]:
    if packages[pkg]["name"] == "wlan":
        stack.extend(nodes[pkg]["dependencies"])
seen = set()
# Several crates use the Unix epoch for reproducible notice timestamps.
with zipfile.ZipFile(sys.argv[1], "x", zipfile.ZIP_DEFLATED, strict_timestamps=False) as out:
    out.write("LICENSES/Nyx-graphics.txt", "Nyx-graphics.txt")
    out.write("LICENSES/ext4-core.txt", "ext4-core.txt")
    for name in ("RustOS.md","RustOS-GPL-2.0.txt","GPL-3.0.txt"):
        out.write("LICENSES/"+name,name)
    apps = Path("target/apps-stage/app-licenses.zip")
    if apps.is_file() or apps.with_name("apps.tar").is_file():
        out.write(apps, "app-licenses.zip")
    while stack:
        i = stack.pop()
        if i in seen:
            continue
        seen.add(i)
        p = packages[i]
        source = Path(p["manifest_path"]).parent
        licenses = sorted(source.glob("LICENSE*")) + sorted(source.glob("NOTICE*"))
        if not licenses or p["license"] not in ("MIT", "MIT OR Apache-2.0", "Apache-2.0 OR MIT", "BSD-3-Clause", "MIT/Apache-2.0", "(MIT OR Apache-2.0) AND Unicode-3.0"):
            raise RuntimeError(f"License review required: {i}")
        for path in licenses:
            out.write(path, f"{p['name']}-{p['version']}/{path.name}")
        if p["name"] in ("ed25519-dalek", "curve25519-dalek"):
            # A few BSD source files name additional authors (e.g. scalar.rs).
            lines = []
            for path in sorted((source / "src").rglob("*.rs")):
                credits = [line.strip("/ ") for line in path.read_text().splitlines()
                           if line.startswith("//") and "copyright" in line.lower()]
                if credits:
                    lines.extend([str(path.relative_to(source)), *credits, ""])
            if lines:
                out.writestr(f"{p['name']}-{p['version']}/SOURCE-CREDITS", "\n".join(lines))
        stack.extend(d["pkg"] for d in nodes[i]["deps"]
                     if any(k["kind"] != "dev" for k in d["dep_kinds"]))
