"""Release CLI measurements with local sources, no network and a fresh cache per case."""
from pathlib import Path
from statistics import median
from subprocess import run, PIPE
from tempfile import TemporaryDirectory
from time import perf_counter_ns
import os

TARA = Path("target/release/Tara.exe" if os.name == "nt" else "target/release/Tara").resolve()


def measure(size):
    with TemporaryDirectory() as directory:
        root = Path(directory)
        app = root / "app.tara"
        home = root / "home"
        env = dict(os.environ, TARA_HOME=str(home))

        def timed(*args, repeats=7):
            samples = []
            for _ in range(repeats):
                start = perf_counter_ns()
                run([TARA, *args], cwd=root, env=env, check=True, stdout=PIPE)
                samples.append((perf_counter_ns() - start) / 1e6)
            return median(samples)

        packages = ["left", "right"] if size == "diamond" else [f"p{i}" for i in range(size)]
        code = ""
        manifest = "[dependencies]\n"
        for i, name in enumerate(packages):
            lib = root / "libs" / name
            lib.mkdir(parents=True)
            manifest += f'{name} = {{ path = "libs/{name}" }}\n'
            code += f"import {name}\n"
            if size == "diamond":
                common = lib.parent / "common"
                common.mkdir(exist_ok=True)
                (common / "lib.tara").write_text("public const n=1\n")
                (lib / "tara.toml").write_text('[dependencies]\ncommon={path="../common"}\n')
                (lib / "lib.tara").write_text("import common\npublic func getn():int{return common.n}\n")
            else:
                (lib / "lib.tara").write_text(f"public func getn():int{{return {i}}}\n")
        code += "".join(f"show({name}.getn())\n" for name in packages) or "show(0)\n"
        app.write_text(code)
        cold = warm = 0
        if packages:
            (root / "tara.toml").write_text(manifest)
            cold = timed("install", repeats=1)
            warm = timed("install", "--locked", "--offline")
        check = timed("check", "app.tara")
        build = timed("build", "app.tara")
        payload = sum(p.stat().st_size for p in home.rglob("*") if p.is_file())
        artifact = (root / "app.tbc").stat().st_size
        expected = [1, 1] if size == "diamond" else list(range(size)) or [0]
        output = run([TARA, "run", "app.tbc"], cwd=root, env=env, check=True, stdout=PIPE)
        assert list(map(int, output.stdout.splitlines())) == expected
        print(f"{str(size):8} {cold:7.2f} {warm:7.2f} {check:7.2f} {build:7.2f} {payload:8} {artifact:8}")


print("graph    cold-ms warm-ms check-ms build-ms home-B    tbc-B")
for case in (0, 1, 10, 100, "diamond"):
    measure(case)
