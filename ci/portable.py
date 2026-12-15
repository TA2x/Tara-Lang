"""Compile on Linux, then compare identical artifacts on source-free runners."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys


def run(*args):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE).stdout


def digest(data):
    return hashlib.sha256(data).hexdigest()


def build(directory):
    directory.mkdir()
    compiler = Path("target/release/Tara").resolve()
    manifest = {}
    sources = sorted(Path("examples").glob("*.tara"))
    sources.append(Path("spec/v0.5/collections.tara"))
    for path in sources:
        artifact = directory / path.with_suffix(".tbc").name
        expected = run(compiler, path)
        run(compiler, "build", path, "-o", artifact)
        manifest[artifact.name] = [digest(artifact.read_bytes()), digest(expected)]
    if len(manifest) < 8 or "collections.tbc" not in manifest:
        raise SystemExit("missing examples")
    (directory / "manifest.json").write_text(json.dumps(manifest), encoding="utf8")


def test(directory):
    if any(Path(".").rglob("*.tara")):
        raise SystemExit("unexpected Tara source on runtime host")
    runner = Path("target/release/tvm.exe" if sys.platform == "win32" else "target/release/tvm")
    manifest = json.loads((directory / "manifest.json").read_text(encoding="utf8"))
    if len(manifest) < 8 or "collections.tbc" not in manifest:
        raise SystemExit("missing artifacts")
    for name, (bytecode, expected) in manifest.items():
        path = directory / name
        if digest(path.read_bytes()) != bytecode or digest(run(runner.resolve(), path)) != expected:
            raise SystemExit(f"mismatch on {name}")
        print(f"verified {name} {bytecode}")


if __name__ == "__main__":
    {"build": build, "test": test}[sys.argv[1]](Path("portable"))
