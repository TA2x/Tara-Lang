use std::{
    fs,
    process::{Command, Output},
};
struct App(tempfile::TempDir);
impl App {
    fn new() -> Self {
        let app = Self(tempfile::tempdir().unwrap());
        app.put(".git/HEAD", "fixture");
        app
    }
    fn put(&self, file: &str, text: &str) {
        let path = self.0.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn read(&self, file: &str) -> Vec<u8> {
        fs::read(self.0.path().join(file)).unwrap()
    }
    fn cmd(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_Tara"));
        cmd.current_dir(self.0.path())
            .env("TARA_HOME", self.0.path().join("home"));
        cmd
    }
    fn run(&self, args: &[&str]) -> Output {
        self.cmd().args(args).output().unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
    fn error(&self, args: &[&str], msg: &str) {
        let out = self.run(args);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && error.contains(msg) && !error.contains("panicked"),
            "{args:?}: {error}"
        );
    }
}
#[test]
fn package_workflow_preserves_code_and_pins() {
    let app = App::new();
    app.put("app.tara","from scores import Parse as read\ntry read(\" 85 \") as score {show(score)} catch e {show(e)}");
    let scores = include_str!("../examples/standard/scorebook/Scores.tara");
    app.put("scores.tara", scores);
    app.ok(&["build", "app.tara", "-o", "before.tbc"]);
    app.put("libs/scores/lib.tara", scores);
    app.error(&["install", "./libs/scores"], "conflicts");
    fs::remove_file(app.0.path().join("scores.tara")).unwrap();
    app.put("tara.toml", "# keep me\n");
    assert!(!app.ok(&["install", "./libs/scores"]).contains("Native"));
    assert!(String::from_utf8(app.read("tara.toml"))
        .unwrap()
        .contains("# keep me"));
    let lock = app.read("tara.lock");
    app.ok(&["install", "--locked", "--offline"]);
    assert_eq!(lock, app.read("tara.lock"));
    app.ok(&["build", "app.tara"]);
    assert_eq!(app.read("before.tbc"), app.read("app.tbc"));
    app.put(
        "tests/demo_test.tara",
        "import scores\ntry scores.Parse(\"1\") as v {show(v)} catch e { show(e) }",
    );
    app.ok(&["test"]);
    app.put("libs/scores/lib.tara", "show(1)");
    app.error(&["update", "scores"], "E4705");
    assert_eq!(lock, app.read("tara.lock"));
    assert_eq!(app.ok(&["run", "app.tara"]), "85\n");
    app.put(
        "libs/scores/lib.tara",
        "public func Parse(s:String): int throws {return 3}",
    );
    app.ok(&["update", "scores"]);
    assert_eq!(app.ok(&["app.tara"]), "3\n");
    assert!(app.ok(&["list"]).contains("ready"));
    app.ok(&["uninstall", "scores"]);
    app.error(&["check", "app.tara"], "E4701");
}
#[test]
fn verifies_blobs_and_refuses_unsafe_packages() {
    let app = App::new();
    app.put("lib/lib.tara", "public const x = 4");
    app.put("app.tara", "import lib\nshow(lib.x)");
    app.error(&["install", "./lib", "--as", "io"], "reserved");
    app.error(&["install", "./lib", "--as", "IO"], "reserved");
    app.error(&["install", "../escape"], "relative");
    app.ok(&["install", "./lib"]);
    let file = fs::read_dir(app.0.path().join("home/packages/v1/blobs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(&file, "public const x = 5").unwrap();
    app.error(&["run", "app.tara"], "integrity");
    app.ok(&["install", "--locked"]);
    assert_eq!(app.ok(&["run", "app.tara"]), "4\n");
    fs::remove_file(file).unwrap();
    app.put("lib/lib.tara", "public const x = 6");
    app.error(&["install", "--locked"], "differs");
    app.put("tara.toml", "[dependencies]\nbad={path='../escape'}");
    app.error(&["check", "app.tara"], "relative");
}

#[test]
fn failed_install_preserves_previous_metadata() {
    let app = App::new();
    app.put(
        "libs/bad/lib.tara",
        "public func wrong(): int {return true}",
    );
    app.error(&["install", "./libs/bad"], "E4");
    assert!(!app.0.path().join("tara.toml").exists());
    assert!(!app.0.path().join("tara.lock").exists());
    app.put("libs/bad/lib.tara", "import host");
    app.put("host.tara", "public const n=1");
    app.error(&["install", "./libs/bad"], "inside path:");
}

#[test]
fn diamond_shares_type_identity_and_isolates_scopes() {
    let app = App::new();
    app.put("tara.toml", "");
    app.put("libs/data/lib.tara", "public struct Point { x:int }");
    for branch in ["left", "right"] {
        app.put(
            &format!("libs/{branch}/tara.toml"),
            "[dependencies]\ndata={path='../data'}",
        );
    }
    app.put(
        "libs/left/lib.tara",
        "from data import Point\npublic func point(): Point {return Point(5)}",
    );
    app.put("libs/right/lib.tara","from data import Point\nimport helper\npublic func value(p: Point): int {return p.x+helper.n}");
    app.put("libs/right/helper.tara", "public const n=7");
    app.put("helper.tara", "public const n=1");
    app.put(
        "app.tara",
        "import left\nimport right\nshow(right.value(left.point()))",
    );
    app.ok(&["install", "./libs/left"]);
    app.ok(&["install", "./libs/right"]);
    assert_eq!(app.ok(&["run", "app.tara"]), "12\n");
    let list = app.ok(&["list"]);
    assert_eq!(list.matches("path:libs/data").count(), 1);
    assert!(list.contains("transitive"));
    app.put("app.tara", "import data");
    app.error(&["check", "app.tara"], "E4701");
    app.put("app.tara", "import libs.data.lib");
    app.error(&["check", "app.tara"], "private");
    app.put("app.tara", "import right.helper");
    app.error(&["check", "app.tara"], "only lib.tara");
    app.ok(&["uninstall", "left"]);
    assert!(app.ok(&["list"]).contains("path:libs/data"));
    app.ok(&["uninstall", "right"]);
    assert!(!app.ok(&["list"]).contains("path:libs/data"));
}

#[test]
fn graph_rejects_cycles_and_escaping_edges() {
    let app = App::new();
    app.put("tara.toml", "");
    app.put("libs/a/lib.tara", "");
    app.put("libs/b/lib.tara", "");
    app.put("libs/a/tara.toml", "[dependencies]\nb={path='../b'}");
    app.put("libs/b/tara.toml", "[dependencies]\na={path='../a'}");
    app.error(
        &["install", "./libs/a"],
        "path:libs/a -> path:libs/b -> path:libs/a",
    );
    app.put("libs/b/tara.toml", "[dependencies]\na={path='../../../a'}");
    app.error(&["install", "./libs/a"], "inside the project");
}

#[test]
fn concurrent_installs_keep_both_dependencies() {
    let app = App::new();
    app.put("libs/a/lib.tara", "public const n=1");
    app.put("libs/b/lib.tara", "public const n=2");
    let mut a = app.cmd().args(["install", "./libs/a"]).spawn().unwrap();
    let mut b = app.cmd().args(["install", "./libs/b"]).spawn().unwrap();
    assert!(a.wait().unwrap().success() && b.wait().unwrap().success());
    app.put("app.tara", "import a\nimport b\nshow(a.n+b.n)");
    assert_eq!(app.ok(&["run", "app.tara"]), "3\n");
}

#[test]
fn editor_queries_are_scoped_and_read_only() {
    let app = App::new();
    app.put("libs/colors/lib.tara","func hidden(){} public const red = 7 public func blue():int{return 3} public struct Color {x:int} public enum Theme {Dark,Light}");
    app.ok(&["install", "./libs/colors"]);
    app.put("src/other.tara", "");
    let before = app.read("home/packages/v1/installed.json");
    assert_eq!(
        app.ok(&["packages", "src/new.tara"]).trim(),
        r#"{"colors":"Module"}"#
    );
    let exports = app.ok(&["packages", "src/new.tara", "colors"]);
    assert_eq!(
        exports.trim(),
        r#"{"Color":"Struct","Theme":"Enum","blue":"Function","red":"Constant"}"#
    );
    assert_eq!(before, app.read("home/packages/v1/installed.json"));
}

#[test]
fn malformed_locks_cannot_silently_replace_the_project() {
    let app = App::new();
    app.put("tara.toml", "");
    app.put("lib/lib.tara", "public const n=3");
    app.ok(&["install", "./lib"]);
    app.put("app.tara", "import lib\nshow(lib.n)");
    let lock = app.read("tara.lock");
    app.put("tara.toml", "[dependencies]\nother={path='lib'}");
    app.error(&["install", "--locked"], "out of date");
    app.error(&["check", "app.tara"], "E4706");
    assert_eq!(app.read("tara.lock"), lock);
    let mut parsed: serde_json::Value = serde_json::from_slice(&lock).unwrap();
    parsed["packages"]["path:lib"]["files"]["lib.tara"] = "../escape".into();
    app.put("tara.lock", &parsed.to_string());
    app.error(&["install", "--locked"], "invalid");
    app.put("tara.lock", "{");
    app.error(&["check", "app.tara"], "invalid tara.lock");
}

#[test]
fn limits_and_native_approval_apply_to_installed_modules() {
    let app = App::new();
    app.put("big/lib.tara", "");
    fs::File::create(app.0.path().join("big/large.tara"))
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    app.error(&["install", "./big"], "at most");
    app.put(
        "binding/lib.tara",
        "public native \"adapter\" func answer():int",
    );
    assert!(app.ok(&["install", "./binding"]).contains("adapter"));
    app.put(
        "demo.tara",
        "import binding\nshow(\"started\")\nshow(binding.answer())",
    );
    app.ok(&["build", "demo.tara"]);
    let out = app.run(&["run", "demo.tara"]);
    assert!(!out.status.success() && out.stdout.is_empty());
    assert!(!app.0.path().join("home/trust-v1").exists());
}

#[cfg(unix)]
#[test]
fn links_cannot_escape_snapshots() {
    let app = App::new();
    app.put("libs/lib.tara", "public const n=1");
    app.put("host.tara", "public const secret=7");
    std::os::unix::fs::symlink("../host.tara", app.0.path().join("libs/helper.tara")).unwrap();
    app.error(&["install", "./libs"], "links");
}

#[test]
fn graph_depth_is_bounded() {
    let app = App::new();
    for i in 0..65 {
        app.put(&format!("p{i}/lib.tara"), "");
        app.put(
            &format!("p{i}/tara.toml"),
            &format!("[dependencies]\nchild={{path='../p{}'}}", i + 1),
        );
    }
    app.error(&["install", "./p0"], "64 levels");
}

#[test]
fn user_install_crosses_project_boundaries_and_respects_local_imports() {
    let app = App::new();
    app.put("libs/data/lib.tara", "public const n = 8");
    app.put(
        "libs/mathkit/lib.tara",
        "import data\npublic func Get(): int {return data.n}",
    );
    app.put(
        "libs/mathkit/tara.toml",
        "[dependencies]\ndata={path='../data'}",
    );
    app.put("other/.git/HEAD", "fixture");
    app.put("other/main.tara", "import Kit\nshow(Kit.Get())");
    app.ok(&["install", "./libs/mathkit", "--as", "Kit"]);
    assert_eq!(app.ok(&["run", "other/main.tara"]), "8\n");
    for file in [
        "tara.toml",
        "tara.lock",
        ".tara",
        "other/tara.toml",
        "other/tara.lock",
    ] {
        assert!(!app.0.path().join(file).exists());
    }
    let isolated = app
        .cmd()
        .env("TARA_HOME", app.0.path().join("fresh"))
        .args(["check", "other/main.tara"])
        .output()
        .unwrap();
    assert!(!isolated.status.success());
    assert!(!app.0.path().join("fresh").exists());
    app.put("libs/mathkit/lib.tara", "public func Get(): int {return 9}");
    assert_eq!(app.ok(&["run", "other/main.tara"]), "8\n");
    let update = app
        .cmd()
        .current_dir(app.0.path().join("other"))
        .args(["update", "Kit"])
        .output()
        .unwrap();
    assert!(
        update.status.success(),
        "{}",
        String::from_utf8_lossy(&update.stderr)
    );
    assert_eq!(app.ok(&["run", "other/main.tara"]), "9\n");
    app.put(
        "libs/mathkit/lib.tara",
        "public func Get(): int {return true}",
    );
    app.error(&["update", "Kit"], "path:");
    assert_eq!(app.ok(&["run", "other/main.tara"]), "9\n");
    app.put("other/Kit.tara", "public func Get(): int {return 10}");
    assert_eq!(app.ok(&["run", "other/main.tara"]), "10\n");
    assert_eq!(app.ok(&["packages", "other/main.tara", "Kit"]).trim(), "{}");
    app.put("private/main.tara", "import Kit\nshow(Kit.Get())");
    app.put("private/tara.toml", "[dependencies]");
    app.error(&["check", "private/main.tara"], "E4701");
    app.ok(&["uninstall", "Kit"]);
    assert_eq!(app.ok(&["packages", "app.tara"]).trim(), "{}");
}

#[test]
fn user_only_host_paths_cannot_be_injected_from_project_files() {
    let app = App::new();
    app.put("lib/lib.tara", "public const n=1");
    app.put(
        "lib/tara.toml",
        "[dependencies]\nother={path='other',base='/tmp'}",
    );
    app.error(&["install", "./lib"], "invalid local package base");
    app.put("lib/tara.toml", "");
    app.put("tara.toml", "[dependencies]\nlib={path='lib'}");
    app.ok(&["install"]);
    let mut lock: serde_json::Value = serde_json::from_slice(&app.read("tara.lock")).unwrap();
    lock["dependencies"]["lib"]["base"] = "/tmp".into();
    app.put("tara.lock", &lock.to_string());
    app.error(&["install", "--locked"], "invalid local package base");
}

#[test]
fn uninstall_preserves_shared_dependencies_without_reading_sources() {
    let app = App::new();
    app.put("libs/Shared/lib.tara", "public const n = 2");
    for name in ["One", "Two"] {
        app.put(
            &format!("libs/{name}/lib.tara"),
            "import Shared\npublic func Get(): int {return Shared.n}",
        );
        app.put(
            &format!("libs/{name}/tara.toml"),
            "[dependencies]\nShared={path='../Shared'}",
        );
        app.ok(&["install", &format!("./libs/{name}")]);
    }
    app.ok(&["uninstall", "One"]);
    app.put("main.tara", "import Two\nshow(Two.Get())");
    assert_eq!(app.ok(&["run", "main.tara"]), "2\n");
    app.ok(&["install", "./libs/Shared"]);
    fs::remove_dir_all(app.0.path().join("home/packages/v1/blobs")).unwrap();
    fs::remove_dir_all(app.0.path().join("libs")).unwrap();
    app.ok(&["uninstall", "Two"]);
    assert!(app.ok(&["list"]).contains("missing or damaged"));
    app.ok(&["uninstall", "Shared"]);
    assert!(app.ok(&["list"]).contains("No packages"));
}

#[test]
fn github_folder_and_branch_are_checked_before_network_access() {
    let app = App::new();
    for source in [
        "Owner/Tools/Kit@dev",
        "Owner/Tools/Kit@feature/parser",
        "Owner/Tools/Kit@branch:1.2.3",
        "Owner/Tools/Kit@v1.2.3",
        "Owner/Tools/Kit@0123456789012345678901234567890123456789",
    ] {
        app.error(
            &["install", source, "--offline"],
            "github:owner/tools/Kit: unavailable offline",
        );
    }
    app.error(&["install", "demo/points/sub-dir@dev", "--offline"], "--as");
    for path in ["..", ".git", "a//b", "a/./b", "outer/../inner", "dir\\lib"] {
        app.error(
            &["install", &format!("demo/points/{path}@dev"), "--offline"],
            "invalid package folder",
        );
    }
    for branch in [
        "",
        "HEAD",
        "-d",
        "dev:main",
        "/dev",
        "f/.hidden",
        "dev..next",
        "a@{1}",
        "a.lock",
    ] {
        app.error(
            &["install", &format!("demo/points/Kit@{branch}"), "--offline"],
            "invalid Git branch",
        );
    }
    assert!(!app.0.path().join("tara.toml").exists());
    assert!(!app.0.path().join("tara.lock").exists());
}
