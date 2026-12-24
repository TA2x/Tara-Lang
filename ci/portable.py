"""Compile on Linux, then compare identical artifacts on source-free runners."""
import hashlib
import os
import tempfile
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
    sources.append(Path("examples/modules/scoreboard.tara"))
    sources.extend(sorted(Path("tests/fixtures").glob("*.tara")))
    for path in sources:
        artifact = directory / path.with_suffix(".tbc").name
        if artifact.name in manifest:
            raise SystemExit(f"duplicate artifact name {artifact.name}")
        expected = run(compiler, path)
        run(compiler, "build", path, "-o", artifact)
        manifest[artifact.name] = [digest(artifact.read_bytes()), digest(expected)]
    # Keep immutable 0.20 artifacts separate from freshly compiled examples.
    # The native ABI sample is inspected only, without trusting a local adapter.
    for fixture in sorted(Path("tests/compatibility").glob("*.tbc")):
        version, name = fixture.stem.split("-", 1)
        artifact = directory / ("legacy-" + fixture.name)
        artifact.write_bytes(fixture.read_bytes())
        if name == "native":
            continue
        expected = Path("tests/expected", name + ".stdout").read_bytes()
        manifest[artifact.name] = [digest(artifact.read_bytes()), digest(expected)]
    # The Windows and macOS jobs receive this artifact without any Tara
    # source, lockfile or package cache. They run it with the ordinary TVM.
    with tempfile.TemporaryDirectory() as home:
        project = Path("examples/packages").resolve()
        guide = Path("docs/packages.md").read_text(encoding="utf8")
        for name in ("libs/scores/lib.tara", "app.tara"):
            if (project / name).read_text(encoding="utf8").strip() not in guide:
                raise SystemExit(f"update the package guide to match {name}")
        env = dict(os.environ, TARA_HOME=home)
        artifact = directory / "packages.tbc"
        for args in [["install", "./libs/scores", "--offline"], ["test"],
                     ["build", "app.tara", "-o", artifact.resolve()]]:
            subprocess.run([compiler, *args], cwd=project, env=env, check=True)
        manifest[artifact.name] = [digest(artifact.read_bytes()), digest(b"85\n")]
    if len(manifest) < 9 or "collections.tbc" not in manifest:
        raise SystemExit("missing examples")
    (directory / "manifest.json").write_text(json.dumps(manifest), encoding="utf8")


def test(directory):
    if any(Path(".").rglob("*.tara")):
        raise SystemExit("unexpected Tara source on runtime host")
    runner = Path("target/release/tvm.exe" if sys.platform == "win32" else "target/release/tvm")
    manifest = json.loads((directory / "manifest.json").read_text(encoding="utf8"))
    if len(manifest) < 9 or not {"collections.tbc", "packages.tbc"} <= manifest.keys():
        raise SystemExit("missing artifacts")
    for minor in range(14):
        [legacy] = directory.glob(f"legacy-1.{minor}-*.tbc")
        info = json.loads(run(runner.resolve(), legacy, "--inspect-json"))
        if info["tbc"] != f"1.{minor}" or (minor == 8 and info["permissions"] != ["native"]):
            raise SystemExit(f"unexpected inspection for {legacy}")
    for name, (bytecode, expected) in manifest.items():
        path = directory / name
        if digest(path.read_bytes()) != bytecode or digest(run(runner.resolve(), path)) != expected:
            raise SystemExit(f"mismatch on {name}")
        print(f"verified {name} {bytecode}")


if __name__ == "__main__":
    {"build": build, "test": test}[sys.argv[1]](Path("portable"))
