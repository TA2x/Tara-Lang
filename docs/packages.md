[Guide](README.md) / Packages · [Imports](modules.md) · [Native libraries](native.md) · [Commands](tools.md)

# Install and share Tara libraries

Tara 0.16 includes a package manager in the `Tara` executable. Use it to
share libraries between projects and pin their source. A script using
`IO`, `Math` or any other [standard module](standard.md) still needs
only the compiler and the script.

## Run the example offline

From the repository root, [build Tara](README.md#start-here) and try the
[packaged score parser](../examples/packages/). Run these commands in
PowerShell or a Linux or macOS shell. Cargo finds the compiler project in
the parent directories. The first build may download Rust dependencies.

```sh
cargo build --release --locked
cd examples/packages
cargo run --release --locked -- install --locked --offline
cargo run --release --locked -- run app.tara
cargo run --release --locked -- test
```

The first `--locked` belongs to Cargo. Everything after `--` goes to Tara.
The app prints `85`. The test summary reads `1 passed, 0 failed`. The
example includes the local package sources, so even a new Tara cache works
offline. Return to the repository root with `cd ../..`.

If the release directory is on your [PATH](scorebook.md#run-the-finished-program),
you can use the shorter commands throughout this chapter.

## Make your first package

Start in an empty project folder. Save these two files with the indicated
names. The app can use any filename. A package exposes its API in `lib.tara`.

**libs/scores/lib.tara**

```text
import Strings

public func Parse(line: String): int throws {
    make score = try Strings.ParseInt(line)
    if (score < 0 or score > 100) {
        throw "Use a score from 0 to 100"
    }
    return score
}
```

**app.tara**

```text
import scores

try scores.Parse(" 85 ") as score {
    show(score)
} catch message {
    show(message)
}
```

Install the directory, check the app and run it.

```sh
Tara install ./libs/scores
Tara list
Tara check app.tara
Tara run app.tara
```

The compiler validates the library as an imported module before saving the
project files. A top-level `show` in `lib.tara` is an error. Put executable
statements in the app or in functions. A successful install checks the
declared package graph. Check the actual app too, since its arguments and
generic specializations depend on the calls you write.

`Tara install` creates two files in the project. Commit both.

- **tara.toml** records the dependencies you directly requested. It is
  editable and supports a `[dependencies]` table. Run `Tara install`
  again after editing it.
- **tara.lock** records the resolved dependency graph, SHA-256 digests and
  exact Git revisions as deterministic JSON. Let Tara manage it. Review
  changes before committing. Paths are relative to the project and cache
  locations stay out of the file.

The [example manifest](../examples/packages/tara.toml) is complete.

```toml
[dependencies]
scores = { path = "libs/scores" }
```

**Changes to an installed directory are deliberate.** Edit the source
and run `Tara update scores` to replace its snapshot. A warm restore
continues to use the old snapshot until you update it. Commit the local
package's source with the lock so another developer can restore it.
For live edits within one project, use [local modules](modules.md).

## Install from GitHub

Install Git and check `git --version`. Substitute a real public repository
with a `lib.tara` at its root for `owner/scores`. These commands illustrate
alternative ways to add the same package.

| Command | Choice |
| --- | --- |
| `Tara install owner/scores` | Highest stable numeric release tag at first install |
| `Tara install owner/scores@1.2.0` | Exact `1.2.0` or `v1.2.0` tag |
| `Tara install owner/scores@<commit>` | Replace `<commit>` with the complete 40-character commit ID, including for an untagged project |
| `Tara install owner/score-kit --as scores` | Use `scores` as the import name for a repository containing a hyphen |

The manifest entry for an exact release looks like this.

```toml
[dependencies]
scores = { github = "owner/scores", version = "1.2.0" }
```

If you omit `version`, an explicit `Tara update scores` can select a newer
stable release in the same major series. For example, `1.10.0` sorts after
`1.9.0`. Install `owner/scores@2.0.0` explicitly to cross a major boundary.
Remove the exact `version` field and run `Tara install` to allow subsequent
same-major updates from a tagged pin. Ordinary restores use the locked
commit even if the original tag moves. Conflicting `v1.2.0` and `1.2.0`
tags are rejected. A moved tag encountered during update requires review.

Only public GitHub HTTPS repositories are supported in this version.
There are no registry accounts, private repository credentials, branch
selectors, version ranges, build hooks or install scripts. Publishing a
library means sharing its repository and tagging a commit. Git is only
needed to fetch remote source. The package manager never uploads your code.

## Commands and collaboration

| Command | Effect |
| --- | --- |
| `Tara install` | Restore from the lock. Resolve changed requirements and reuse compatible pins. |
| `Tara install --locked` | Require an existing matching lock and restore missing sources without rewriting the project files. |
| `Tara install --offline` | Disable Git fetches. Local source directories can supply their snapshots. |
| `Tara install --locked --offline` | Require matching metadata and locally available sources. Useful for a second CI run. |
| `Tara list` | Display direct names, transitive sources, version or commit for Git packages, digest prefixes and cache status. |
| `Tara update scores` | Refresh one direct package. Other compatible pins stay fixed. Exact version and commit requests remain exact. |
| `Tara uninstall scores` | Remove the direct alias and unreachable lock entries. Shared snapshots stay available for other projects. |
| `Tara packages app.tara` | Print a JSON map of direct package names for an editor. |
| `Tara packages app.tara scores` | Print only public names and symbol kinds for one package. |

A teammate with a fresh clone normally runs `Tara install --locked` once.
Then `Tara check`, `Tara run`, `Tara build`, `Tara test` and the
[VS Code extension](../editors/vscode/README.md) use local snapshots.
A missing dependency produces a diagnostic. These commands never invoke Git
to repair it. For a pure Tara app, `Tara build app.tara` produces a single
`app.tbc`. Distribute it with a compatible TVM. The recipient needs no Git,
cache, source files or project metadata.

## Names and project boundaries

- Package commands start at the current directory. Source commands and
  editor queries start beside the entry file. They use the nearest
  `tara.toml` up to the repository boundary. The first install creates a
  project in the current directory when none exists.
- An alias starts with an ASCII letter and contains up to 96
  letters, digits and underscores. Aliases preserve case, so `--as Scores` allows `import Scores`. Use `--as` to avoid reserved
  names, standard modules and conflicting files. A library in `./scores`
  can itself use the name `scores`.
- `import scores as s` and `from scores import parse as read` work just
  like [ordinary imports](modules.md). Each package has its own module
  root. Its helper files and dependencies are private to that package.
  Expose a function or type through `lib.tara`. A selective import alone
  does not re-export it.
- A local library can declare its own `tara.toml`. Its path dependencies
  are relative to that directory and must stay within the enclosing app
  project. For example, `libs/report/tara.toml` can use
  `scores = { path = "../scores" }` under `[dependencies]`. GitHub
  packages can only declare other GitHub packages.
- The application's lock covers transitives. Two routes to the same
  origin share one package instance and the same type identities. Cycles
  and incompatible pins fail with the dependency paths. Align requirements
  to use one revision per origin. Add a transitive package directly to
  import it in the app.
- Test files see the enclosing project's packages and their own local
  entry directories. `File.Read` and other file operations still use
  the process working directory.

## Storage, verification and native code

Set `TARA_HOME` to an absolute, private directory or use the default
`~/.tara`. Source blobs live under `packages/v1/blobs`, keyed by SHA-256.
Two projects can share identical files without exposing undeclared
dependencies to each other. Tara normalizes CRLF to LF, hashes the source
and records a digest over the sorted paths and content hashes. Warm
compilation verifies the blobs it actually reads. `Tara list` checks all
listed blobs. Keep the original source or remote commit available for
future restores.

The project writer serializes installs under the same Tara home. A private
journal stores the previous pair during replacement. After interruption,
retry the package command using the same home. If you edited the files
manually in the meantime, Tara stops and reports the journal path for review.

Git fetches use a temporary bare repository, read tracked objects directly
and reject symlinks and submodules. A snapshot includes `.tara` sources
and the package-root manifest. Local discovery skips `.git`, `target` and
`.tara` directories. Use portable filenames. The main limits are 256 KiB
per manifest, 4 MiB per source file or lock, 32 MiB per package, 1,024
snapshot files across the graph and 64 levels including the application.
The [compiler limits](reference.md#implementation-limits) also apply.

**Review code before running it.** A digest detects changes to locked
content. It cannot determine whether an author is trustworthy. Tara code
can use file operations. A package may declare a C or Rust binding.
Installing its Tara source neither builds nor approves the native library.
Supply a compatible adapter and manifest, run `Tara libs app.tara`,
review the builds and only then use `Tara trust app.tara`. See the
[native guide](native.md#review-once-and-run).

## Troubleshooting

| Message or symptom | Next step |
| --- | --- |
| `E4706`, missing or damaged cache | Run `Tara install --locked` in the project. If only a local copy exists and it changed, restore the old source or review and update the dependency. |
| Stale lock | Review `tara.toml` and run `Tara install`. Commit the resulting lock. |
| `E4701`, unknown module | Check the spelling, entry directory and direct aliases in `Tara list`. Install from a source you know. |
| `E4703`, missing export | Check `public` in `lib.tara` and refresh an edited local snapshot. |
| Package name conflicts | Pick a new alias with `--as`. Avoid a local module of the same name. |
| Missing tag | Use a stable release or a complete commit ID. Check that the repository is public. |
| Works in a terminal but not the editor | Select the same 0.16 compiler in VS Code and ensure both processes use the same `TARA_HOME`. |

## Measure the cost

From the repository root, build the two release binaries, then run these
checks. Use `python` in place of `python3` if needed.

```sh
cargo build --release --locked
cargo test --release --locked --test allocations installed_package -- --nocapture
python3 ci/package_bench.py
```

The [allocation test](../tests/allocations.rs) compiles the same score
parser as a local module and an installed package. It requires identical
bytecode and execution costs. On Linux x86-64 both artifacts were 502 bytes.
Each execution made five heap allocations and peaked at 1,024 live heap
bytes. This counts TVM execution with an output sink, excluding compilation,
verification, bytecode loading and process memory.

The [Git test](../ci/packages.py) also compares the score parser from a
disposable tagged Git repository with both local builds. All three produce
identical bytecode.

The [CLI benchmark](../ci/package_bench.py) uses local sources and a fresh
cache per row. Cold install is one run. Other times are medians of seven
runs including process startup. Cache bytes count file contents only.
The synthetic libraries differ from the score parser above.

| Graph | Cold install ms | Warm restore ms | Check ms | Build ms | Cache bytes | TBC bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| One file | — | — | 1.23 | 1.60 | 0 | 79 |
| 1 package | 4.28 | 1.28 | 1.87 | 1.65 | 33 | 119 |
| 10 packages | 14.02 | 1.80 | 1.44 | 1.73 | 330 | 722 |
| 100 packages | 93.62 | 3.79 | 2.73 | 3.02 | 3,390 | 6,842 |
| Two packages sharing a third | 5.05 | 1.22 | 1.21 | 1.62 | 112 | 177 |

During TVM execution, the one-file example used two allocations and peaked
at 32 live heap bytes. The four package examples each used four allocations
and peaked at 264 live heap bytes. They make sequential calls that reuse
the same storage. Nested calls and larger data can use more memory.

These are measurements from one Linux machine. Disk synchronization,
filesystem caching and host load affect timings. Network time is excluded.
