[Guide](README.md) / Packages · [Imports](modules.md) · [Native libraries](native.md) · [Commands](tools.md)

# Install and share Tara libraries

## Install once and import anywhere

With [Tara](README.md#start-here) and Git on your PATH, run this command
in a folder without a `tara.toml` project.

```sh
Tara install TA2x/LibraryTara
```

Save this as `app.tara` in the same folder or another one.

```text
import LibraryTara
show(LibraryTara.Add(2, 3))
```

Run `Tara run app.tara`. The example prints `5`. Use the import name
printed by the installer, including its capitalization.

Tara reads the public repository's default branch, checks the library and
installs it for your user account. It creates **no files in your project**.
The author only needs a `lib.tara` with public declarations at the
repository root or in the [selected folder](#choose-a-branch-or-folder). No release, tag, manifest or lockfile is required.

- `Tara list` shows what is installed and which commit you have.
- `Tara update LibraryTara` checks the latest default branch and replaces
  the installed copy only after validation. This affects scripts sharing
  your installation. Repeating the original install reuses the saved copy.
- `Tara uninstall LibraryTara` removes the import from your installation.
- [Standard modules](standard.md) such as `IO` and `Math` are built in.

**Already have a `tara.toml`?** Your project still uses its own dependencies.
To try the shared installation without changing that project, run the
install command and example in a separate folder outside the project.
See [isolated projects](#optional-isolated-projects) for team builds.

## Run the example offline

From the repository root, [build Tara](README.md#start-here) and try the
[packaged score parser](../examples/packages/). Run these commands in
PowerShell or a Linux or macOS shell. Cargo finds the compiler project in
the parent directories. The first build may download Rust dependencies.

```sh
cargo build --release --locked
cd examples/packages
cargo run --release --locked -- install ./libs/scores --offline
cargo run --release --locked -- run app.tara
cargo run --release --locked -- test
```

The `--locked` flag belongs to Cargo. Everything after `--` goes to Tara.
The app prints `85`. The test summary reads `1 passed, 0 failed`. The
example includes the local package sources, so even a new Tara cache works
offline. If you plan to follow the next tutorial in a new folder, run
`cargo run --release --locked -- uninstall scores` first to free the name.
Return to the repository root with `cd ../..`.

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

The compiler validates the library as an imported module before making it
available to scripts. A top-level `show` in `lib.tara` is an error. Put executable
statements in the app or in functions. A successful install checks the
declared package graph. Check the actual app too, since its arguments and
generic specializations depend on the calls you write.

Run `Tara update scores` to pick up edits to the library, even from another
folder. Tara remembers the original source directory. To work with live edits
inside one project, use [local modules](modules.md). You can run
`Tara uninstall scores` after the example.

## Install from GitHub

Install Git and check `git --version`. Substitute a real public repository
with a `lib.tara` at its root for `owner/scores`. These commands illustrate
alternative ways to add the same package.

| Command | Choice |
| --- | --- |
| `Tara install owner/scores` | Current commit of the default branch, even if the repository has tags |
| `Tara install owner/scores@dev` | Track the branch named `dev`. Slashes work too, as in `@feature/parser`. |
| `Tara install owner/tools/libs/Scores` | Use `libs/Scores/lib.tara` on the default branch and import `Scores`. |
| `Tara install owner/tools/libs/Scores@dev` | Use that same folder on `dev`. |
| `Tara install owner/scores@1.2.0` | Exact `1.2.0` or `v1.2.0` tag |
| `Tara install owner/scores@<commit>` | Replace `<commit>` with the complete 40-character commit ID, including for an untagged project |
| `Tara install owner/score-kit --as scores` | Use `scores` as the import name for a repository containing a hyphen |

## Choose a branch or folder

Put the folder **before** `@` and the branch **after** it. For example,
`owner/tools/libs/Scores@feature/parser` means the `libs/Scores` folder
on the `feature/parser` branch of `owner/tools`. Omit the folder to use
the repository root. Omit `@feature/parser` to use the default branch.

Try this example outside a manifest project. It uses the
[score parser](../examples/packages/libs/scores/lib.tara) from Tara itself.
The alias `ScoreParser` lets you keep the local `scores` example installed.

```sh
Tara install TA2x/Tara-Lang/examples/packages/libs/scores@integration/tara-0.18 --as ScoreParser
```

Save this as `app.tara` and run `Tara app.tara` to print `85`.

```text
import ScoreParser

try ScoreParser.Parse("85") as value {
    show(value)
} catch message {
    show(message)
}
```

The last folder name becomes the import name unless you supply `--as`.
Use `/` on every platform. Match the case of each folder and avoid empty
components, `.`, `..` and `.git`. The selected folder needs its own `lib.tara`.
Tara resolves helpers and an optional `tara.toml` relative to that folder.
Sibling libraries and the parent manifest stay outside the package.
Different folders of one repository can be installed together, each with
its own branch, release tag or commit. A folder can use one revision per
installation. An alias only changes the import name.

`Tara update ScoreParser` follows the branch you chose. `Tara list` shows its
name and the installed commit. Running a script, repeating the install or
restoring a missing snapshot keeps that commit. To switch branches, repeat
the install command with the new branch after `@` and the same alias. If the
branch is missing, Tara leaves the previous installation in place.

Branch names are case-sensitive. Use ASCII letters, digits, `.`, `-`, `_`
and `/`, up to 255 bytes. Numeric release names and full commit IDs keep
their usual meaning. Use `@branch:1.2.0` for a branch named `1.2.0`.

Two people installing at different times may get different commits.
Use an exact tag or commit to select a specific version. Exact requests
stay fixed on update. To return to tracking the default branch, uninstall
the alias and install the same repository and folder without `@`.

Only public GitHub HTTPS repositories are supported. There are no registry
accounts, private repository credentials, version ranges, build hooks
or install scripts. To publish a library, push the source
to your public repository and share its `Tara install owner/repository`
command. The package manager never uploads your code.

## Optional isolated projects

If your team needs to restore the same dependencies from a checkout,
create a `tara.toml` file at the project root. An empty file opts in to
project mode. Running `Tara install ./libs/scores` there adds an entry like
this to the file.

```toml
[dependencies]
scores = { path = "libs/scores" }
```

To use a specific GitHub release instead, replace the `scores` line with
`scores = { github = "owner/scores", version = "1.2.0" }` using a real
repository. Run `Tara install` after editing. Tara writes `tara.lock` with
the dependency graph, exact commits and SHA-256 digests. Review and commit
both files and any local package sources. Teammates can run
`Tara install --locked`. User installs stay separate from these projects.

A manifest can also select a folder and branch. The `github` field includes
the folder, and `version` accepts the same selector you would place after `@`.

```toml
[dependencies]
ScoreParser = { github = "TA2x/Tara-Lang/examples/packages/libs/scores", version = "integration/tara-0.18" }
```

New unversioned entries follow the default branch on update. Existing
locks that selected a numeric release without an explicit version keep
their same-major update policy. For example, `1.10.0` sorts after `1.9.0`.
Ordinary restores use the recorded commit even if a tag moves. Conflicting
`v1.2.0` and `1.2.0` tags are rejected. A moved tag encountered during
release selection requires review.

## Commands and collaboration

| Command | Effect |
| --- | --- |
| `Tara install` | Verify and restore installed packages. In a manifest project, resolve changed requirements. |
| `Tara install --locked` | Restore exact sources from the current installation or a matching project lock. |
| `Tara install --offline` | Disable Git fetches. Local source directories can supply their snapshots. |
| `Tara install --locked --offline` | Require matching metadata and locally available sources. Useful for a second CI run. |
| `Tara list` | Display direct names, transitive sources, version or commit for Git packages, digest prefixes and cache status. |
| `Tara update scores` | Refresh one direct package. Other compatible pins stay fixed. Exact version and commit requests remain exact. |
| `Tara uninstall scores` | Remove the alias and dependencies no longer in use. Shared source blobs stay cached. |
| `Tara packages app.tara` | Print a JSON map of direct package names for an editor. |
| `Tara packages app.tara scores` | Print only public names and symbol kinds for one package. |

After installation, `Tara check`, `Tara run`, `Tara build`, `Tara test` and the
[VS Code extension](../editors/vscode/README.md) use local snapshots.
A missing dependency produces a diagnostic. These commands never invoke Git
to repair it. For a pure Tara app, `Tara build app.tara` produces a single
`app.tbc`. Distribute it with a compatible TVM. The recipient needs no Git,
cache, source files or project metadata.

## Names and project boundaries

- Package commands start at the current directory. Source commands and
  editor queries start beside the entry file. They use the nearest
  `tara.toml` up to the repository boundary. Without one, they use your
  user installation. A same-named local module takes precedence over a
  user package. An isolated project reports a conflict in this case.
- An alias starts with an ASCII letter and contains up to 96
  letters, digits and underscores. Aliases preserve case, so `--as Scores` allows `import Scores`. Use `--as` to avoid reserved
  names, standard modules and conflicting files. A library in `./scores`
  can itself use the name `scores`.
- `import scores as s` and `from scores import Parse as read` work just
  like [ordinary imports](modules.md). Each package has its own module
  root. Its helper files and dependencies are private to that package.
  Expose a function or type through `lib.tara`. A selective import alone
  does not re-export it.
- A local library can declare its own `tara.toml`. Its path dependencies
  are relative to that directory and must stay inside the project root
  or, for user installs, the folder you installed from. For example, `libs/report/tara.toml` can use
  `scores = { path = "../scores" }` under `[dependencies]`. GitHub
  packages can only declare other GitHub packages.
- Tara also tracks transitive dependencies. Two routes to the same
  origin share one package instance and the same type identities. Cycles
  and incompatible pins fail with the dependency paths. Align requirements
  to use one revision per origin. Add a transitive package directly to
  import it in the app.
- Test files see the enclosing project's packages and their own local
  entry directories. `File.Read` and other file operations still use
  the process working directory.

## Storage, verification and native code

Set `TARA_HOME` to an absolute, private directory or use the default
`~/.tara`. A different `TARA_HOME` gives you a separate installation.
Tara keeps its private list of user packages in `packages/v1/installed.json`
and replaces it atomically after successful changes. It stores source
blobs under `packages/v1/blobs`, keyed by SHA-256. A blob alone never
grants an import name. Tara normalizes CRLF to LF, hashes the source
and records a digest over the sorted paths and content hashes. Warm
compilation verifies the blobs it actually reads. `Tara list` checks all
listed blobs. Keep the original source or remote commit available for
future restores.

For manifest projects, Tara serializes installs under the same Tara home. A private
journal stores the previous pair during replacement. After interruption,
retry the package command using the same home. If you edited the files
manually in the meantime, Tara stops and reports the journal path for review.

Git fetches use a temporary bare repository and read tracked objects directly.
Selecting a folder limits what Tara installs and checks. The shallow Git
transfer can still include other files from that commit. Tara rejects
symlinks and submodules inside the selected tree. A snapshot includes `.tara` sources
and the package-root manifest. Local discovery skips `.git`, `target` and
`.tara` directories. Use portable filenames. The main limits are 256 KiB
per manifest, 4 MiB per source file, index or lock, 32 MiB per package, 1,024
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
| Cannot fetch a branch | Check the branch name and capitalization. Everything after `@` belongs to the branch, including slashes. |
| Cannot read a package folder or missing `lib.tara` | Check that the selected branch contains `folder/lib.tara`. Pass the directory path, omitting the filename. |
| Missing tag | Omit `@version` to install from the default branch. Check that the repository is public. |
| Works in a terminal but not the editor | Select the same 0.18 compiler in VS Code and ensure both processes use the same `TARA_HOME`. |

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

The [CLI benchmark](../ci/package_bench.py) uses manifest projects, local sources and a fresh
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
