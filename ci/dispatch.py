"""Compare equivalent TVM call loops. Build release binaries first.

python ci/dispatch.py [--baseline /path/to/0.9/release]
python ci/dispatch.py --generics
python ci/dispatch.py --results
python ci/dispatch.py --modules
Times include startup, loading, verification and execution, excluding compilation.
"""
import argparse
import random
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

LOOPS = 1_000_000
BODY = """
    private n: int
    init() { n = 0 }
    public func tick(): void { n += 1 }
    public func value(): int { return n }
"""


def program(mode):
    prefix = ""
    receiver = "Counter"
    if mode == "trait":
        receiver = "Tick"
        prefix = "trait Tick { func tick(): void }\nclass Other: Tick {" + BODY + "}\n"
    elif mode == "virtual":
        receiver = "Base"
        prefix = "class Base { virtual func tick(): void {} }\n"
    parent = "" if mode == "direct" else ": " + receiver
    body = BODY.replace("public func tick", "override func tick") if mode == "virtual" else BODY
    return prefix + f"""
class Counter{parent} {{ {body} }}
func run(c: {receiver}) {{
    make i = 0
    while (i < {LOOPS}) {{
        c.tick()
        i += 1
    }}
}}
make counter = Counter()
run(counter)
show(counter.value())
"""


def binary(directory, name):
    return directory / (name + (".exe" if sys.platform == "win32" else ""))


def generic_runs(temp, release):
    compiler = binary(release, "Tara")
    runner = binary(release, "tvm")

    def build(name, source):
        path = temp / (name + ".tara")
        path.write_text(source, encoding="utf-8")
        subprocess.run([compiler, "build", path], check=True)
        return path.with_suffix(".tbc")

    loop = f" make i=0 while(i<{LOOPS}){{i=step(i)}} show(i)"
    generic = "func step<T:Number>(x:T):T{return x+1}"
    concrete = "func step(x:int):int{return x+1}"
    direct = build("direct", concrete + loop)
    inferred = build("generic", generic + loop)
    if direct.read_bytes() != inferred.read_bytes():
        raise RuntimeError("generic and concrete artifacts differ")
    print(f"Equivalent counter loops: {direct.stat().st_size} identical bytes each")

    widths = "int int8 int16 int32 int128 uint8 uint16 uint32 uint64 uint128 float32 float64".split()
    double = "func step<T:Number>(x:T):T{return x+x}"
    for n in (1, 4, 8, 12):
        # Keep 12 call sites constant while varying the number of concrete types.
        calls = []
        for i in range(12):
            ty = widths[i % n]
            literal = "1.0" if ty.startswith("float") else "1"
            calls.append(f"step<{ty}>({literal})")
        path = build(f"widths{n}", double + " " + " ".join(calls))
        dump = subprocess.check_output([compiler, "disassemble", path])
        if dump.count(b'"step"/1') != n:
            raise RuntimeError(f"expected {n} specializations")
        subprocess.run([runner, path], check=True)
        print(f"{n:2} step bodies, 12 calls: {path.stat().st_size} bytes")
    return {"concrete": [runner, direct], "generic": [runner, inferred]}


def module_runs(temp, release):
    runs = {}
    definition = "public const one=1 public func step(n:int):int{return n+one}"
    unused = "public func unused():String{return \"unused\"}"
    (temp / "ops.tara").write_text(unused + " " + definition, encoding="utf-8")
    for name, header in (("single", definition), ("imported", "from ops import step")):
        path = temp / (name + ".tara")
        path.write_text(f"{header}\nmake i=0 while(i<{LOOPS}){{i=step(i)}} show(i)", encoding="utf-8")
        subprocess.run([binary(release, "Tara"), "build", path], check=True)
        artifact = path.with_suffix(".tbc")
        if b"unused" in artifact.read_bytes():
            raise RuntimeError("unused module declaration was emitted")
        print(f"{name}: {artifact.stat().st_size} bytes")
        runs[name] = [binary(release, "tvm"), artifact]
    return runs


def result_runs(temp, release):
    runs = {}
    for name, body in {
        "match": "match step(n){Ok(x)=>{return Ok(x)} Err(e)=>{return Err(e)}}",
        "propagate": "return Ok(step(n)?)",
    }.items():
        path = temp / (name + ".tara")
        path.write_text(f"""
func step(n:int):Result<int>{{if(n<0){{return Err("negative")}} return Ok(n+1)}}
func inc(n:int):Result<int>{{{body}}}
make i=0
while(i<{LOOPS}){{match inc(i){{Ok(next)=>{{i=next}} Err(_)=>{{i={LOOPS+1}}}}}}}
show(i)
""", encoding="utf-8")
        subprocess.run([binary(release, "Tara"), "build", path], check=True)
        artifact = path.with_suffix(".tbc")
        print(f"{name}: {artifact.stat().st_size} bytes")
        runs[name] = [binary(release, "tvm"), artifact]
    return runs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--baseline", type=Path)
    modes.add_argument("--generics", action="store_true")
    modes.add_argument("--results", action="store_true")
    modes.add_argument("--modules", action="store_true")
    parser.add_argument("--rounds", type=int, default=9)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("rounds must be positive")
    with tempfile.TemporaryDirectory() as temp:
        runs = {}
        release = Path("target/release")
        if args.modules:
            runs = module_runs(Path(temp), release)
        elif args.results:
            runs = result_runs(Path(temp), release)
        elif args.generics:
            runs = generic_runs(Path(temp), release)
        else:
            for mode in ["direct", "virtual", "trait"] + (["baseline"] if args.baseline else []):
                directory = args.baseline if mode == "baseline" else release
                path = Path(temp) / (mode + ".tara")
                path.write_text(program("direct" if mode == "baseline" else mode), encoding="utf-8")
                compiler = binary(directory, "Tara")
                subprocess.run([compiler, "build", path], check=True)
                artifact = path.with_suffix(".tbc")
                dump = subprocess.check_output([compiler, "disassemble", artifact])
                if (b"Dispatch " in dump) != (mode in ("virtual", "trait")):
                    raise RuntimeError(f"unexpected call path for {mode}")
                runs[mode] = [binary(directory, "tvm"), artifact]
        times = {name: [] for name in runs}
        order = list(runs)
        rng = random.Random(10)
        for index in range(args.rounds + 1):
            rng.shuffle(order)
            for name in order:
                start = time.perf_counter_ns()
                output = subprocess.check_output(runs[name])
                elapsed = time.perf_counter_ns() - start
                if int(output) != LOOPS:
                    raise RuntimeError(f"wrong counter result in {name}")
                if index:
                    times[name].append(elapsed / 1e6)
        for name, samples in times.items():
            print(f"{name:10} {statistics.median(samples):8.2f} ms median "
                  f"({len(samples)} runs of {LOOPS:,} calls)")


if __name__ == "__main__":
    main()
