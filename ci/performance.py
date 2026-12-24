"""Compare release builds, checking output before reporting median launch-to-exit times."""
import argparse
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

CASES = {
    "loop": ("""make n=0
make total=0
while(n<2000000) { n+=1 total+=n }
show(total)""", 2000001000000),
    "calls": ("""func step(n:int):int {return n+1}
make n=0
while(n<1000000) { n=step(n) }
show(n)""", 1000000),
    "range": ("""import Collections
make xs=Collections.Range(0,1000000)
show(Collections.Sum(xs))""", 499999500000),
}
EXE = ".exe" if sys.platform == "win32" else ""


def measure(folder, args, name, source, answer):
    program = folder / (name + ".tara")
    program.write_text(source, encoding="utf-8")
    current = Path("target/release").resolve()
    builds = {"TVM": current}
    if args.baseline:
        builds["baseline"] = args.baseline.resolve()
    commands = {}
    for label, directory in builds.items():
        artifact = folder / (name + label + ".tbc")
        subprocess.run([directory / ("Tara" + EXE), "build", program, "-o", artifact], check=True)
        commands[label] = [directory / ("tvm" + EXE), artifact]
    if args.native:
        exe = folder / (name + EXE)
        subprocess.run([current / ("Tara" + EXE), "native", program, "-o", exe], check=True)
        commands["native"] = [exe]
    profile = subprocess.run(commands["TVM"] + ["--profile-json"], capture_output=True, check=True)
    report = json.loads(profile.stderr)
    timings = {label: [] for label in commands}
    for i in range(args.rounds + 1):
        order = list(commands)
        for label in order[i % len(order):] + order[:i % len(order)]:
            start = time.perf_counter_ns()
            data = subprocess.check_output(commands[label])
            elapsed = time.perf_counter_ns() - start
            if data != f"{answer}\n".encode() or data != profile.stdout:
                raise RuntimeError(f"output mismatch for {name} on {label}")
            if i:
                timings[label].append(elapsed / 1e6)
    times = "  ".join(f"{label} {statistics.median(values):.3f} ms"
                      for label, values in timings.items())
    print(f"{name:6}  {times}  {report['instructions']} instructions  "
          f"{report['buffer_bytes_charged']} buffer bytes charged")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, help="older release directory with Tara and tvm")
    parser.add_argument("--native", action="store_true", help="also build and run native executables")
    parser.add_argument("--rounds", type=int, default=9)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("rounds must be positive")
    with tempfile.TemporaryDirectory() as path:
        for name, (source, answer) in CASES.items():
            measure(Path(path), args, name, source, answer)


if __name__ == "__main__":
    main()
