#!/usr/bin/env python3
import json
import shutil
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parent
work = root / "target/key-serialization"
names = ["snarkblock", "hiciap"]
patch = root / "key-serialization.patch"
marker = work / ".applied"
stamp = patch.read_bytes() + (root / "Cargo.lock").read_bytes()

if not marker.exists() or marker.read_bytes() != stamp:
    host = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ", 1)[1].splitlines()[0]
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", host,
        *(["--offline"] if "--offline" in sys.argv else []),
    ], cwd=root))
    if work.exists():
        shutil.rmtree(work)
    for name in names:
        package = next(p for p in metadata["packages"] if p["name"] == name)
        source = Path(package["manifest_path"]).parent
        shutil.copytree(source, work / name, ignore=shutil.ignore_patterns(".git", "target"))
    subprocess.run([
        "git", "apply", "--directory=" + str(work.relative_to(root.parent)),
        str(patch),
    ], cwd=root.parent, check=True)
    marker.write_bytes(stamp)

paths = json.dumps([str(work / name) for name in names])
sys.exit(subprocess.run([
    "cargo", "--config", "paths=" + paths, *sys.argv[1:],
], cwd=root).returncode)
