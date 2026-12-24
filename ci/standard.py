"""Exercise portable standard services with isolated working directories."""
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
examples = root / "examples/standard"
compiler = root / "target/release/Tara"
runner = root / ("target/release/tvm.exe" if sys.platform == "win32" else "target/release/tvm")
inventory = root / "portable/inventory.tbc"
notes = root / "portable/notes.tbc"
scorebook = root / "portable/scorebook.tbc"

if sys.argv[1] == "build":
    stock = root / "examples/inventory"
    subprocess.run([compiler, "test", stock], check=True)
    subprocess.run([compiler, "build", stock / "app.tara", "--target-tbc", "1.12", "-o", inventory], check=True)
    project = examples / "scorebook"
    guide = (root / "docs/scorebook.md").read_text(encoding="utf8")
    for filename in ("Scores.tara", "app.tara", "scores_test.tara"):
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


def stock_session(directory, commands):
    out = subprocess.run([runner, inventory, "--allow", "stdin,sqlite"],
                         input=commands.encode(), cwd=directory, capture_output=True,
                         check=True, timeout=20)
    if out.stderr:
        raise RuntimeError(out.stderr)
    return out.stdout.decode()


with tempfile.TemporaryDirectory() as work:
    denied = subprocess.run([runner, inventory, "--allow", "stdin"], cwd=work,
                            input=b"quit\n", capture_output=True, timeout=10)
    assert denied.returncode and b"denied before execution: sqlite" in denied.stderr
    assert not denied.stdout and not (Path(work) / "inventory.db").exists()
    first = stock_session(work, "add\nReader's pen\n8\nsell\nReader's pen\n3\nsell\nReader's pen\n9\nquit\n")
    assert first.count("Saved.") == 2 and "insufficient stock" in first
    assert "Reader's pen x 5" in stock_session(work, "list\nquit\n")
    entries = "".join(f"add\nitem{i:03}\n1\n" for i in range(101))
    assert stock_session(work, entries + "quit\n").count("Saved.") == 101
    listing = stock_session(work, "list\n")
    assert listing.count(" x ") == 102 and "item100 x 1" in listing
    assert "Expected a signed 64-bit integer" in stock_session(work, "add\npen\nbad\nquit\n")
    assert stock_session(work, "sell\n").endswith("Item > ")
