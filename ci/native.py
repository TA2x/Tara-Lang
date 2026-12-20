"""Run Linux-built TBC on each host with only locally compiled native adapters."""
import hashlib
import shutil
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk"))
sys.dont_write_bytecode = True
from build import ARCH, OS, SDK, SUFFIX, build

BIN = ROOT / "target/release"
TARA = BIN / ("Tara.exe" if os.name == "nt" else "Tara")
TVM = BIN / ("tvm.exe" if os.name == "nt" else "tvm")
DEMO = ROOT / "examples/native/demo.tara"
TBC = ROOT / "portable/native.tbc"
EXPECTED = b"Square root = 9\nSquare root requires a nonnegative number\nSTRASSE uses 7 bytes\n"


def run(*args, error=None, expected=b""):
    with tempfile.TemporaryDirectory() as staging:
        env = dict(os.environ, TMPDIR=staging, TMP=staging, TEMP=staging)
        p = subprocess.run(args, capture_output=True, timeout=30, env=env)
        if list(Path(staging).glob("tara-*")):
            raise RuntimeError(f"Staged libraries left behind by {args}")
    if p.returncode != int(bool(error)) or (expected is not None and p.stdout != expected) or (error and error.encode() not in p.stderr):
        raise RuntimeError((args, p.returncode, p.stdout, p.stderr))


def project_test(directory, math, words):
    # Isolate approvals and make the project independent of the working directory.
    os.environ["TARA_HOME"] = str(directory / "private")
    libs = directory / "native"
    libs.mkdir()
    for manifest in [math, words]:
        shutil.copy(manifest, libs)
        shutil.copy(manifest.with_suffix(SUFFIX), libs)
    for source in DEMO.parent.glob("*.tara"):
        shutil.copy(source, directory)
    app = directory / DEMO.name
    out = app.with_suffix(".tbc")
    run(TARA, "check", app)
    run(TARA, "libs", app, expected=None)
    run(TARA, "run", app, error="explicit trust")
    run(TARA, "trust", app, expected=None)
    run(TARA, app, expected=EXPECTED)
    run(TARA, "run", app, expected=EXPECTED)
    run(TARA, "build", app)
    run(TVM, out, expected=EXPECTED)
    run(TARA, "run", out, expected=EXPECTED)
    other = directory / "other.tbc"
    shutil.copy(out, other)
    run(TVM, other, error="explicit trust")
    binary = libs / ("words" + SUFFIX)
    binary.write_bytes(b"changed")
    run(TARA, "check", app, error="SHA-256 mismatch")
    run(TVM, out, error="SHA-256 mismatch")
    manifest = libs / words.name
    manifest.write_text(words.read_text().split("sha256=")[0] +
                        "sha256=" + hashlib.sha256(b"changed").hexdigest())
    run(TVM, out, error="explicit trust")
    shutil.copy(words, libs)
    shutil.copy(words.with_suffix(SUFFIX), libs)
    run(TARA, "untrust", out)
    run(TARA, app, error="explicit trust")
    # Starting in a source folder (VS Code) must find the same build as the CLI.
    (directory / "tara.toml").touch()
    (directory / "target").mkdir()
    libs.rename(directory / "target/native")
    sub = directory / "src"
    sub.mkdir()
    for source in DEMO.parent.glob("*.tara"):
        shutil.copy(source, sub)
    run(TARA, "trust", sub / DEMO.name, expected=None)
    output = subprocess.run([TARA, "run", DEMO.name], cwd=sub, capture_output=True, check=True)
    assert output.stdout == EXPECTED
    run(TARA, "untrust", sub / DEMO.name)


def test(directory, compile_source):
    math = build("math", SDK / "examples/math.c")
    words = build("words", SDK / "examples/words.rs")
    grants = ["--trust", math, "--trust", words]
    if compile_source:
        run(TARA, "build", DEMO, "-o", TBC)
        run(TARA, "run", DEMO, *grants, expected=EXPECTED)
        run(TARA, "run", TBC, *grants, expected=EXPECTED)
        run(TARA, "verify", TBC)
    run(TVM, TBC, *grants, expected=EXPECTED)
    run(TVM, TBC, error="explicit trust")
    run(TVM, TBC, "--trust", math, error="explicit trust")
    run(TVM, TBC, *grants, "--trust", math, error="duplicate trust")
    run(TVM, TBC, *grants, "--fuel", "1", error="instruction limit")
    text = math.read_text(encoding="utf8")
    bad = directory / "bad.manifest"
    for old, new, reason in [
        ("abi=1", "abi=2", "ABI version"),
        ("arch=" + ARCH, "arch=unknown", "requires a build"),
        ("os=" + OS, "os=unknown", "requires a build"),
        ("library=", "library=../", "plain library filename"),
        ("name=math", "name=math\nname=math", "duplicate"),
        ("sha256=", "sha256=x", "SHA-256"),
        ("sha256=", "hash=", "unknown"),
    ]:
        bad.write_text(text.replace(old, new), encoding="utf8")
        run(TVM, TBC, "--trust", bad, "--trust", words, error=reason)
    bad.write_text(text, encoding="utf8")
    (directory / ("math" + SUFFIX)).write_bytes(b"changed binary")
    run(TVM, TBC, "--trust", bad, "--trust", words, error="SHA-256 mismatch")
    if not compile_source:
        return
    project_test(directory, math, words)
    app = directory / "test.tara"
    for signature, call in [
        ("sqrt(x: int): float throws", "sqrt(4)"),
        ("sqrt(x: float): int throws", "sqrt(4.0)"),
        ("sqrt(x: float): float", "sqrt(4.0)"),
        ("missing(): void", "missing()"),
    ]:
        app.write_text(f'native "math" func {signature}\nshow("before")\n{call}\n')
        run(TARA, "run", app, "--trust", math, error="native signature mismatch")
    probe = build("probe", ROOT / "ci/native.c")
    app.write_text('native "probe" func checkValues(a:int8,b:uint8,c:float32,d:bool,e:char,f:uint64):int16\n'
                   "show(checkValues(-1,255,1.5,true,'π',18446744073709551615))", encoding="utf8")
    run(TARA, "run", app, "--trust", probe, expected=b"-32768\n")
    for value, reason in enumerate(["UTF-8", "capacity", "without throws", "adapter failed"]):
        app.write_text('native "probe" func invalid(x:int):String\n' + f"show(invalid({value}))")
        run(TARA, "run", app, "--trust", probe, error=reason)
    app.write_text('native "words" func byteCount(x:String):int\nshow(byteCount("a\0π"))', encoding="utf8")
    run(TARA, "run", app, "--trust", words, expected=b"4\n")
    for size in [4096, 4097]:
        app.write_text('native "words" func uppercase(x:String):String throws\n'
                       'try uppercase("' + "a" * size + '") as s { show(s) } catch message { show(message) }')
        expected = b"A" * size + b"\n" if size == 4096 else b"Uppercase text exceeds 4096 bytes\n"
        run(TARA, "run", app, "--trust", words, expected=expected)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        test(Path(tmp), {"build": True, "test": False}[sys.argv[1]])
    print(f"Passed native adapter and trust tests on {OS}/{ARCH}")
