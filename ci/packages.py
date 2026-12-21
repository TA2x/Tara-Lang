"""Exercise the release CLI using disposable Git repositories and no GitHub credentials."""
from pathlib import Path
from tempfile import TemporaryDirectory
from subprocess import run, PIPE
import os
import json
import shutil

ROOT = Path(__file__).resolve().parents[1]
TARA = ROOT / "target/release/Tara"
GIT = shutil.which("git")


def exercise(work):
    app = work / "app"
    repo = work / "remote"
    tools = work / "tools"
    home = work / "home"
    for directory in [app, repo, tools]:
        directory.mkdir()

    def git(*args):
        return run([GIT, "-c", "user.name=Tara CI", "-c", "user.email=test@example.invalid",
                    *args], cwd=repo, check=True, stdout=PIPE, text=True).stdout.strip()

    git("init", "-q")

    def release(number, tag):
        (repo / "lib.tara").write_text(f"public const n = {number}\n")
        git("add", ".")
        git("commit", "-qm", tag)
        git("tag", "-a", tag, "-m", "release")
        return git("rev-parse", "HEAD")

    # Only the test double redirects the exact GitHub URL. Production Git
    # ignores user configuration and accepts HTTPS only.
    shim = tools / "git"
    shim.write_text('''#!/bin/sh
echo git >> "$CALLS"
case " $* " in
  *" fetch "*) if [ "$INTERRUPT_FETCH" = yes ]; then exit 1; fi ;;
esac
export GIT_ALLOW_PROTOCOL=file
exec "$REAL_GIT" -c "url.$FIXTURE.insteadOf=https://github.com/demo/points.git" "$@"
''')
    shim.chmod(0o700)
    calls = work / "calls"
    env = dict(os.environ, TARA_HOME=str(home), PATH=str(tools) + os.pathsep + os.environ["PATH"],
               REAL_GIT=GIT, FIXTURE=repo.as_uri(), CALLS=str(calls))

    def tara(*args, failure=None):
        result = run([TARA, *args], env=env, cwd=app, stdout=PIPE, stderr=PIPE, text=True, timeout=30)
        if failure is None:
            assert result.returncode == 0, (args, result.stderr)
        else:
            assert result.returncode == 1 and failure in result.stderr, (args, result.stderr)
        return result.stdout

    (app / "app.tara").write_text("import points\nshow(points.n)\n")
    git("symbolic-ref", "HEAD", "refs/heads/trunk")
    # A newly published library with no tags and a nonstandard default branch.
    first = release(1, "points")
    git("tag", "-d", "points")
    path = env["PATH"]
    env["PATH"] = str(work / "empty")
    tara("install", "demo/points", failure="Install Git")
    env["PATH"] = path
    assert not (app / "tara.toml").exists() and not (app / "tara.lock").exists()
    tara("install", "demo/points")
    assert tara("run", "app.tara") == "1\n"
    assert sorted(p.name for p in app.iterdir()) == ["app.tara"]
    old_app = app
    app = work / "other"
    app.mkdir()
    shutil.copy(old_app / "app.tara", app)
    before = calls.read_bytes()
    tara("install", "demo/points")
    assert tara("run", "app.tara") == "1\n"
    assert before == calls.read_bytes()
    git("tag", "v1.0.0")
    (repo / "lib.tara").write_text("public const n = 11\n")
    git("commit", "-qam", "untagged change")
    shutil.rmtree(home / "packages/v1/blobs")
    tara("install", "--locked")
    assert tara("run", "app.tara") == "1\n"
    tara("update", "points")
    assert tara("run", "app.tara") == "11\n"
    tara("uninstall", "points")
    tara("install", "demo/points")
    assert tara("run", "app.tara") == "11\n"
    assert sorted(p.name for p in app.iterdir()) == ["app.tara"]
    env["INTERRUPT_FETCH"] = "yes"
    tara("update", "points", failure="fetch failed")
    del env["INTERRUPT_FETCH"]
    assert tara("run", "app.tara") == "11\n"
    tara("uninstall", "points")
    print("Tag-free install, cross-directory imports, offline reuse and default branch updates passed")

    # A tag of the same name must never win over a requested branch.
    git("checkout", "-qb", "Feature/Calc")
    (repo / "lib.tara").write_text("public const n = 21\n")
    git("commit", "-qam", "branch only")
    git("branch", "1.0.0")
    git("checkout", "-q", "trunk")
    git("tag", "Feature/Calc")
    tara("install", "demo/points@Feature/Calc")
    assert "Feature/Calc@" in tara("list")
    assert tara("app.tara") == "21\n"
    git("tag", "-d", "Feature/Calc")
    git("checkout", "-q", "Feature/Calc")
    (repo / "lib.tara").write_text("public const n = 22\n")
    git("commit", "-qam", "advance branch")
    git("checkout", "-q", "trunk")
    before = calls.read_bytes()
    tara("install", "demo/points@Feature/Calc", "--offline")
    assert tara("app.tara") == "21\n"
    for bad in ["", "-option", "a..b", "a/.git", "bad.lock", "dev:foo", "dev//foo", "dev~1", "dev*"]:
        tara("install", "demo/points@" + bad, failure="invalid Git branch")
    assert before == calls.read_bytes()
    shutil.rmtree(home / "packages/v1/blobs")
    tara("install")
    assert tara("app.tara") == "21\n"
    tara("update", "points")
    assert tara("app.tara") == "22\n"
    tara("install", "demo/points@missing", failure="branch 'missing'")
    assert tara("app.tara") == "22\n"
    tara("install", "demo/points@trunk")
    assert tara("app.tara") == "11\n"
    tara("install", "demo/points@branch:1.0.0")
    assert tara("app.tara") == "21\n"
    tara("uninstall", "points")
    git("branch", "-D", "1.0.0")
    print("Named branches, exact restores, branch changes and explicit updates passed")
    (app / "tara.toml").write_text("[dependencies]\n")
    tara("install", "demo/points@1.0.0")
    assert first in (app / "tara.lock").read_text()
    # A pre-existing release pin keeps its update policy.
    (app / "tara.toml").write_text('[dependencies]\npoints={github="demo/points"}\n')
    tara("install")
    assert tara("run", "app.tara") == "1\n"
    before = calls.read_bytes()
    lock = (app / "tara.lock").read_bytes()
    tara("install", "--locked", "--offline")
    tara("check", "app.tara")
    tara("build", "app.tara")
    assert before == calls.read_bytes()
    release(2, "1.2.0")
    release(3, "1.10.0")
    release(4, "2.0.0")
    tara("install")
    assert (app / "tara.lock").read_bytes() == lock
    env["INTERRUPT_FETCH"] = "yes"
    tara("update", "points", failure="fetch failed")
    del env["INTERRUPT_FETCH"]
    assert (app / "tara.lock").read_bytes() == lock
    assert tara("run", "app.tara") == "1\n"
    assert "major" in tara("update", "points")
    assert tara("app.tara") == "3\n"
    git("tag", "-f", "1.10.0", "HEAD")
    tara("update", "points", failure="tag moved")
    shutil.rmtree(home / "packages/v1/blobs")
    before = calls.read_bytes()
    tara("install", "--locked", "--offline", failure="offline")
    assert before == calls.read_bytes()
    tara("install", "--locked")
    assert tara("app.tara") == "3\n"
    tara("install", "demo/points@2.0.0")
    assert tara("app.tara") == "4\n"
    tara("install", "demo/points@" + first)
    assert tara("app.tara") == "1\n"
    (repo / "tara.toml").write_text('[dependencies]\nx={path="host"}\n')
    release(5, "3.0.0")
    tara("install", "demo/points@3.0.0", failure="host paths")
    assert tara("app.tara") == "1\n"
    # Two local packages impose incompatible pins on the same Git origin.
    tara("uninstall", "points")
    for name, version in [("a", "1.2.0"), ("b", "2.0.0")]:
        lib = app / name
        lib.mkdir()
        (lib / "lib.tara").write_text("import points\n")
        (lib / "tara.toml").write_text(
            '[dependencies]\npoints={github="demo/points",version="' + version + '"}\n')
    tara("install", "./a")
    tara("install", "./b", failure="conflicting revisions")
    print("Git restore, updates, lock integrity, isolation and conflicts passed")

    # Compare the exact same score parser with three sources for its import.
    app = work / "scorebook"
    example = ROOT / "examples/packages"
    app.mkdir()
    shutil.copy(example / "app.tara", app)
    source = example / "libs/scores/lib.tara"
    shutil.copy(source, app / "scores.tara")
    tara("build", "app.tara")
    control = (app / "app.tbc").read_bytes()
    (app / "scores.tara").unlink()
    shutil.copytree(example / "libs", app / "libs")
    tara("install", "./libs/scores")
    tara("build", "app.tara")
    assert control == (app / "app.tbc").read_bytes()
    tara("uninstall", "scores")
    (repo / "tara.toml").unlink()
    shutil.copy(source, repo / "lib.tara")
    git("add", ".")
    git("commit", "-qm", "score parser")
    git("tag", "4.0.0")
    env["TARA_HOME"] = str(work / "fresh")
    tara("install", "demo/points@4.0.0", "--as", "scores")
    env["PATH"] = str(work / "empty")
    tara("install", "--locked", "--offline")
    tara("build", "app.tara")
    assert control == (app / "app.tbc").read_bytes()
    assert tara("run", "app.tbc") == "85\n"
    print(f"Local module, path and Git installs produced identical {len(control)}-byte artifacts")


    # Different folders in the same repository can be independent libraries.
    # Only the chosen folder's manifest, helper modules and entry are visible.
    app = work / "folders"
    app.mkdir()
    env["PATH"] = path
    env["TARA_HOME"] = str(work / "folder-home")
    libs = repo / "libs"
    for folder in ("Calc", "Data", "Empty"):
        (libs / folder).mkdir(parents=True)
    (repo / "tara.toml").write_text("invalid parent manifest")
    (libs / "Empty/helper.tara").write_text("public const n = 42\n")
    (libs / "Data/lib.tara").write_text("public const n = 3\n")
    (libs / "Calc/lib.tara").write_text(
        "import Data\nimport Helper\npublic func Total(): int {return Data.n + Helper.n}\n")
    (libs / "Calc/Helper.tara").write_text("public const n = 4\n")
    (libs / "Calc/tara.toml").write_text(
        '[dependencies]\nData={github="demo/points/libs/Data"}\n')
    git("add", ".")
    git("commit", "-qm", "multiple packages")
    git("tag", "5.0.0")
    git("checkout", "-qb", "dev/parser")
    (libs / "Calc/Helper.tara").write_text("public const n = 8\n")
    git("commit", "-qam", "change just one library")
    branch_commit = git("rev-parse", "HEAD")
    git("checkout", "-q", "trunk")
    before = calls.read_bytes()
    for bad in ["", "/Calc", "../Calc", "libs/./Calc", ".Git/config", "Calc:lib", "libs/Calc/"]:
        tara("install", "demo/points/" + bad, failure="invalid package folder")
    assert before == calls.read_bytes()
    tara("install", "Demo/Points/libs/Calc@dev/parser")
    (app / "app.tara").write_text("import Calc\nshow(Calc.Total())\n")
    assert tara("app.tara") == "11\n"
    assert json.loads(tara("packages", "app.tara", "Calc")) == {"Total": "Function"}
    assert json.loads(tara("packages", "app.tara")) == {"Calc": "Module"}
    tara("install", "demo/points/libs/Data", "--as", "Numbers")
    (app / "app.tara").write_text("import Calc\nimport Numbers\nshow(Calc.Total() + Numbers.n)\n")
    assert tara("app.tara") == "14\n"
    assert "github:demo/points/libs/Calc" in tara("list")
    tara("install", "demo/points/libs/calc", failure="cannot read package folder")
    tara("install", "demo/points/libs/Empty", failure="libs/Empty/lib.tara")
    tara("install", "demo/points/libs/Calc@5.0.0")
    assert tara("app.tara") == "10\n"
    tara("install", "demo/points/libs/Calc@" + branch_commit)
    assert tara("app.tara") == "14\n"
    assert sorted(p.name for p in app.iterdir()) == ["app.tara"]

    (app / "tara.toml").touch()
    (app / "app.tara").write_text("import Calc\nshow(Calc.Total())\n")
    tara("install", "demo/points/libs/Calc@dev/parser")
    lock = json.loads((app / "tara.lock").read_text())
    calc = lock["packages"]["github:demo/points/libs/Calc"]
    assert sorted(calc["files"]) == ["Helper.tara", "lib.tara", "tara.toml"]
    assert calc["revision"]["branch"] == "dev/parser"
    assert calc["revision"]["commit"] == branch_commit
    env["TARA_HOME"] = str(work / "new-folder-home")
    tara("install", "--locked")
    before = calls.read_bytes()
    tara("install", "--locked", "--offline")
    assert tara("app.tara") == "11\n"
    assert calls.read_bytes() == before
    print("Subfolder imports, private helpers, separate packages, tags, commits and project restores passed")


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        exercise(Path(directory))
