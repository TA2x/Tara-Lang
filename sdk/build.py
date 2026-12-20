"""Build the local ABI v1 examples. No downloads or environment installation."""
import hashlib
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys


SDK = Path(__file__).resolve().parent
OUTPUT = SDK.parent / "target" / "native"
OS, SUFFIX = {
    "linux": ("linux", ".so"),
    "darwin": ("macos", ".dylib"),
    "win32": ("windows", ".dll"),
}[sys.platform]
machine = platform.machine().lower()
ARCH = {"amd64": "x86_64", "arm64": "aarch64"}.get(machine, machine)


def build(package, source):
    OUTPUT.mkdir(parents=True, exist_ok=True)
    library = OUTPUT / (package + SUFFIX)
    if source.suffix == ".rs":
        command = ["rustc", "--edition=2021", "--crate-type=cdylib", "-O", source, "-o", library]
    elif OS == "windows" and shutil.which("cl") and not os.getenv("CC"):
        command = ["cl", "/nologo", "/std:c11", "/O2", "/LD", source, "/Fe:" + str(library)]
    else:
        compiler = os.getenv("CC", "clang" if OS == "windows" else "cc")
        command = [compiler, "-std=c11", "-O2", "-dynamiclib" if OS == "macos" else "-shared"]
        if OS != "windows":
            command.extend(["-fPIC", "-fvisibility=hidden"])
        command.extend([source, "-o", library])
        if OS != "windows":
            command.append("-lm")
    subprocess.run(command, cwd=OUTPUT, check=True)
    digest = hashlib.sha256(library.read_bytes()).hexdigest()
    manifest = OUTPUT / (package + ".manifest")
    manifest.write_text(
        f"name={package}\nabi=1\nos={OS}\narch={ARCH}\nlibrary={library.name}\nsha256={digest}\n",
        encoding="utf8",
    )
    print(manifest)
    return manifest


if __name__ == "__main__":
    build("math", SDK / "examples/math.c")
    build("words", SDK / "examples/words.rs")
