"""Time equivalent TVM reductions. Include process launch, verification and range construction."""
from pathlib import Path
from statistics import median
from subprocess import check_output, run
from tempfile import TemporaryDirectory
from time import perf_counter_ns
import sys

BIN = Path(__file__).resolve().parents[1] / "target/release"
EXE = ".exe" if sys.platform == "win32" else ""
SIZE = 1_000_000
programs = {
    "sum": "show(Sum(data))",
    "loop": """
make total = 0
make i = 0
while (i < len(data)) {
    total += get(data, i)
    i += 1
}
show(total)
""",
}
expected = f"{SIZE * (SIZE - 1) // 2}\n".encode()
times = {key: [] for key in programs}
with TemporaryDirectory() as tmp:
    for key, body in programs.items():
        path = Path(tmp) / (key + ".tara")
        path.write_text(f"from Collections import Sum, Range\nmake data = Range({SIZE})\n{body}")
        run([BIN / ("Tara" + EXE), "build", path], check=True)
    for iteration in range(8):
        for key in (list(programs) if iteration % 2 else reversed(list(programs))):
            args = [BIN / ("tvm" + EXE), Path(tmp) / (key + ".tbc")]
            start = perf_counter_ns()
            value = check_output(args)
            elapsed = perf_counter_ns() - start
            if value != expected:
                raise RuntimeError((key, value, expected))
            if iteration:
                times[key].append(elapsed / 1e6)
for key, measurements in times.items():
    print(f"{key} median {median(measurements):.2f} ms for {SIZE:,} values")
