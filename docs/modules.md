[Guide](README.md) / Local modules

# Split a Tara program into files

Start with one file. Once a function or type has a second caller, move
it into a `.tara` file and mark it `public`. A file is a module. Its path
gives it a name, so you can skip project setup and package registration.

## Run a three-file scoreboard

The [scoreboard project](../examples/modules/) uses one rule for awarding
points. Both the report and the player use that rule. Change `winPoints`
in one file and run the project again to see both output lines change.

```text
modules/
  scoreboard.tara
  players.tara
  rules/
    points.tara
```

Run from the repository root. The commands assume the release binaries
are [on your PATH](tools.md).

```sh
Tara check examples/modules/scoreboard.tara
Tara run examples/modules/scoreboard.tara
Tara build examples/modules/scoreboard.tara
tvm examples/modules/scoreboard.tbc
```

### Define a rule in `rules/points.tara`

```tara
# Module rules/points.tara
public const winPoints: int32 = 3

func valid(wins: int32): bool {
    return wins >= 0
}

public func total(wins: int32): int32 throws {
    if (!valid(wins)) { throw "Wins cannot be negative" }
    return wins * winPoints
}
```

The constant and `total` form the public API. Other modules cannot call
`valid` directly. The compiler checks the type of `winPoints` and can
use its value inside `total` without capturing a global variable.

### Use the rule in `players.tara`

```tara
# Module players.tara
from rules.points import total

public struct Player {
    name: String
    wins: int32

    func score(): int32 throws {
        return try total(wins)
    }
}
```

`from rules.points import total` brings just `total` into scope.
The method uses [`try`](results.md) to pass any error from `total` to
the caller. The entry file chooses how to display the message.

### Print the report in `scoreboard.tara`

```tara
import rules.points as points
from players import Player as Competitor

func report(player: Competitor): void {
    try player.score() as pointsEarned {
        show(player.name, " scored ", pointsEarned)
    } catch message {
        show(message)
    }
}

show("Points per win = ", points.winPoints)
report(Competitor("Lina", 4))
report(Competitor("Omar", -1))
```

```text
Points per win = 3
Lina scored 12
Wins cannot be negative
```

`points` names a module and `Competitor` names a type. The same rules
module is reachable through two imports. Tara loads it once. The example
uses a struct so each player has independent values. Imported classes
retain their ordinary [shared identity and access rules](classes.md).

## Choose an import form

| Write | Use it as |
| --- | --- |
| `import rules.points` | `rules.points.total(4)` |
| `import rules.points as points` | `points.total(4)` |
| `from rules.points import total, winPoints` | `total(4)` and `winPoints` |
| `from rules.points import total as score` | `score(4)` |
| `from players import Player as Competitor` | `Competitor("Lina", 4)` |

Put imports first, after any introductory comments. An alias is local
to the importing file. Two aliases for the same declaration share its
identity. Importing a type also makes it usable in annotations, generic
arguments, inheritance and enum patterns. A selective import does not
re-export its names. Use different aliases for colliding names.

## Where Tara looks for a file

The directory of the **entry file** is the root for every import in the
project. `rules.points` resolves to `rules/points.tara` under that root,
even inside a nested module. Use dots between identifier components.
The shell's working directory only affects the path you pass on the
command line. Use the same capitalization as the file on disk for
portability. Symlinks must resolve to regular files inside the root.

Use `Tara check` on the entry file to validate the entire dependency graph.
An imported file checked separately becomes the root of its own project.
The VS Code extension checks unsaved entry text and reads dependencies
from disk. Save edits in imported modules before checking the entry.

### Installed packages

[Tara packages](packages.md) are available to scripts under your user
account. Local modules take precedence. A `tara.toml` selects an isolated
project with its own direct dependencies. Inside an installed package,
each local import starts beside its own `lib.tara`. Clients can import the
package's public declarations by name. They cannot import its internal
files or undeclared dependencies. For a folder of live project files,
continue using local imports.

## What belongs in a module

- Export functions, literal constants, structs, enums, classes, abstract
  classes and traits with `public`. Other top-level declarations stay
  local. A class still controls visibility of its own fields and methods.
- Imported files contain declarations and imports. Put top-level `make`,
  calls, loops and printing in the entry file. To compute a value or
  allocate a buffer, provide a function. Importing a file runs no user code.
- A shared `const` accepts a scalar literal, a negative numeric literal or
  a plain enum variant. The compiler checks its annotation. Local variables
  inside functions keep the normal [declaration rules](values.md).
- Declare helpers before calling them. Direct recursion works. Break a
  dependency cycle by moving shared definitions into a third file that
  depends on neither module.
- A local file wins for an ordinary import. The compiler falls back to the
  [standard library](standard.md) when a local name is absent. Use
  `import std.Math as Math` to select the bundled module explicitly.
  A module can declare [native functions](native.md).
  Importing needs no registry, network access or manifest. Running linked
  native functions requires a reviewed host library and an explicit trust grant.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| `E4700` | Move the import above declarations and executable code. |
| `E4701` | Check the entry directory and file name. Use `import rules.points` without a file extension. |
| `E4702` | Look for a cycle. The project can contain 1,024 files and 64 active files per chain. |
| `E4703` | Check spelling and add `public` to the declaration you intend to share. |
| `E4704` | Choose an unused name with `as`. An import reserves its name in that file. |
| `E4706` | Check package aliases, manifests and cache. Restore a pinned package with `Tara install --locked`. |
| `E4705` | Move execution to a function or the entry file. Use a literal for exported constants. |

## Distribution and performance

For a pure Tara project, ship the single compiled `.tbc` file. A compatible TVM can run it without
the project directory. [Linking](bytecode.md#linking-local-modules) checks
the full program before removing unused functions, constants and dispatch
tables. A module needs no runtime dictionary or name lookup.

Run the allocation test and the timed comparison from the repository root.

```sh
cargo test --release --locked --test allocations imported_calls -- --nocapture
cargo build --release --locked
python3 ci/dispatch.py --modules --rounds 7
```

On one 64-bit Linux host, the imported and single-file counters used
identical VM instructions. One and 100,000 iterations each used three
allocations and 304 peak live bytes inside `execute`. This excludes
compilation, verification and the loaded program. In the separate timing
test the imported program occupied 210 bytes and the single-file program
206 bytes. The four extra bytes identify the module in a function label.
Median times for one million calls were 102 ms and 100 ms respectively,
including process startup, loading and verification. These timings vary
by machine and run.
