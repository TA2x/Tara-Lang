"""Exercise portable standard services with isolated working directories."""
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
examples = root / "examples/standard"
compiler = root / "target/release/Tara"
runner = root / ("target/release/tvm.exe" if sys.platform == "win32" else "target/release/tvm")
notes = root / "portable/notes.tbc"
scorebook = root / "portable/scorebook.tbc"

if sys.argv[1] == "build":
    project = examples / "scorebook"
    guide = (root / "docs/scorebook.md").read_text(encoding="utf8")
    for filename in ("scores.tara", "app.tara", "scores_test.tara"):
        path = project / filename
        if path.read_text(encoding="utf8") not in guide:
            raise RuntimeError(f"Update docs/scorebook.md to match {path.name}")
    subprocess.run([compiler, "test", project], check=True)
    for source, target in [(examples / "notes.tara", notes), (project / "app.tara", scorebook)]:
        subprocess.run([compiler, "build", source, "-o", target], check=True)


def check(artifact, work, line, expected):
    out = subprocess.run([runner, artifact], input=line.encode(), cwd=work,
                         capture_output=True, timeout=10)
    if out.returncode or out.stderr or out.stdout != expected.encode():
        raise RuntimeError((artifact, line, out.returncode, out.stdout, out.stderr))


with tempfile.TemporaryDirectory() as work:
    check(notes, work, "  first  \r\n", "Note: first\n")
    check(notes, work, "π\n", "Note: first\nπ\n")
    check(notes, work, "", "Note: End of input\n")
    assert (Path(work) / "notes.txt").read_bytes() == "first\nπ\n".encode()

    check(scorebook, work, " 085 \r\n", "Score: Saved 85\n")
    check(scorebook, work, "101\n", "Score: Use a score from 0 to 100\n")
    check(scorebook, work, "bad\n", "Score: Expected a signed 64-bit integer\n")
    check(scorebook, work, "", "Score: End of input\n")
    check(scorebook, work, "0", "Score: Saved 0\n")
    assert (Path(work) / "scores.txt").read_bytes() == b"85\n0\n"
