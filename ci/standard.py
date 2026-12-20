"""Exercise portable standard services with isolated working directories."""
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
artifact = root / "portable/notes.tbc"
if sys.argv[1] == "build":
    subprocess.run([root / "target/release/Tara", "build", root / "examples/standard/notes.tara",
                    "-o", artifact], check=True)
runner = root / ("target/release/tvm.exe" if sys.platform == "win32" else "target/release/tvm")
with tempfile.TemporaryDirectory() as work:
    for line, expected in [(b"  first  \r\n", b"first\n"), ("π\n".encode(), "first\nπ\n".encode()),
                           (b"", b"End of input\n")]:
        out = subprocess.run([runner, artifact], input=line, cwd=work, capture_output=True, timeout=10)
        if out.returncode or out.stderr or out.stdout != b"Note: " + expected:
            raise RuntimeError((out.returncode, out.stdout, out.stderr))
    assert (Path(work) / "notes.txt").read_bytes() == "first\nπ\n".encode()
