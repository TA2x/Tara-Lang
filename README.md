<p align="center">
  <img src="docs/assets/tara.svg" width="600" alt="Tara logo">
</p>

# Tara

**Tara is a statically typed programming language for writing portable
programs with explicit control over memory.** Tara infers types, checks
ownership before your code runs, and compiles to bytecode for the
**Tara Virtual Machine (TVM)** on Windows, Linux, and macOS.

[Get started](#get-started) · [Language guide](docs/README.md) · [Examples](examples/) · [Reference](docs/reference.md) · [VS Code](#vs-code) · [Contributing](#contributing)

## Why Tara?

I want to write a short script and still know what happens to a million
items when I pass an array to a function. Does the function take ownership?
Can I keep the original? How much memory does that choice cost?

In Tara, passing an array transfers ownership without copying its elements.
If you need to keep a separate copy, you write `clone`. If you just need to
read part of the array, you can borrow a view.

**Tara is a lifelong project for me.** I’m committed to developing and
maintaining the language, the runtime, and the tools around them. My
long-term goal is to combine Python’s ease of use, Rust’s performance and
memory efficiency, and Java’s portability through a virtual machine.

Read the [design principles and library plan](docs/philosophy.md) and the [roadmap](docs/roadmap.md).

## Tara at a glance

```tara
func twice(value) {
    return value + value
}

make points = 21
show(twice(points))
show(twice("ha"))
```

```text
42
haha
```

`make` introduces a variable. `func` defines a function. `show` prints a
line. Tara checks `twice` separately for each argument type. The first call
adds integers and the second joins strings. Try `twice(false)` and Tara
will report `E4001` because `+` is undefined for booleans.

When a function needs a specific type, say so in its signature.

```tara
func with_bonus(score: int32, bonus: int32): int32 {
    make total = score + bonus
    if (total > 100) {
        return 100
    }
    return total
}

show(with_bonus(97, 5))
```

```text
100
```

## Get started

Install [Git](https://git-scm.com/downloads) and [stable Rust](https://rustup.rs/),
which includes Cargo. Cargo downloads the locked Rust dependencies on the
first build. Building the TLS and SQLite dependencies also needs a C toolchain. See the [build prerequisites](docs/README.md#start-here). Run these commands in PowerShell or a Linux
or macOS terminal.

```sh
git clone --branch integration/tara-0.21 https://github.com/TA2x/Tara-Lang.git
cd Tara-Lang
cargo build --locked --release
cargo run --locked --release -- examples/demo.tara
```

The [demo](examples/demo.tara) adds five points to the first two scores,
then appends a new score. You should see

```text
[75, 85, 90, 100]
```

To run your own program, save either example above as `hello.tara` in the
repository root. The build produces two executables in `target/release`.

| Task | Windows PowerShell | Linux and macOS |
| --- | --- | --- |
| Run your source | `.\target\release\Tara.exe hello.tara` | `./target/release/Tara hello.tara` |
| Check without running | `.\target\release\Tara.exe check hello.tara` | `./target/release/Tara check hello.tara` |
| Compile to bytecode | `.\target\release\Tara.exe build hello.tara` | `./target/release/Tara build hello.tara` |
| Run the compiled file | `.\target\release\tvm.exe hello.tbc` | `./target/release/tvm hello.tbc` |

A successful `check` is silent. By default, `build` writes the `.tbc` file
next to the source. See the [setup guide](docs/README.md#start-here) for
Windows build tools and first-run instructions.

## Ownership in practice

The demo uses a mutable view to edit two scores in place.

```tara
make scores = array(70, 80, 90)
make first_two = view_mut(scores, 0, 2)

for (make i = 0; i < len(first_two); i = i + 1) {
    set(first_two, i, get(first_two, i) + 5)
}

push(scores, 100)
show(scores)
```

`view_mut(scores, 0, 2)` lets the loop edit elements 0 and 1. While the
view is in use, it has exclusive access to the array. Creating the view
takes constant time and allocates no new buffer. The borrow ends at the
last use of `first_two`, so the program can grow `scores` after the loop.

Try adding `show(first_two)` after `push`. Appending can move the array to
a new location while the view still points to the old one. Tara catches
that conflict before execution and reports **`E4102`**. Move the print
before the append or create a fresh view afterward.

| What you need | What to write | Cost |
| --- | --- | --- |
| Transfer ownership | `make result = scores` | Constant time. The old name is unavailable until reassigned. |
| Read a range | `view(scores, 0, 2)` | No element copies. Multiple readers can share the data. |
| Edit a range | `view_mut(scores, 0, 2)` | No element copies. The view has exclusive access until its last use. |
| Keep an independent snapshot | `clone(scores)` | Copies every element. Clone a view to copy just its range. |

The same ownership model applies to growable UTF-8 text. Text views are
read-only and their bounds count bytes. The [collections example](examples/collections.tara)
shows how to borrow the character `π` from a text buffer and why its length
is two bytes.

## How Tara runs

The compiler parses the source, resolves names, and checks types. For TVM
programs, it generates and verifies bytecode instructions. The standalone
`tvm` runner also verifies each bytecode file it loads.

- **Direct execution** with `Tara app.tara` uses the interpreter for scalar
  programs. Files with collection operations, structs, classes, enums or `match` run on TVM.
- **In-memory compilation** with `Tara run app.tara` runs the program on
  TVM without writing a bytecode file.
- **Portable builds** with `Tara build app.tara` produce a `.tbc` file.
  Ship that file to a machine with a compatible `tvm` executable. The
  recipient can run it without the source code, compiler, or Rust toolchain.
- **Native builds** with `Tara native app.tara` use `rustc` to produce a
  standalone executable for the current host. This first backend accepts
  scalar programs, direct calls and fused integer range sums.
- **Profiling** with `Tara profile app.tara` runs the program on TVM and
  reports instruction counts, stack peaks and allocation charges on stderr.

Try `Tara profile examples/performance.tara`. It sums a million integers
without allocating a million-element array. See the [profiling and native
build guide](docs/performance.md) for limits and reproducible measurements.

The [portability tests](ci/portable.py) compile examples on Linux and run
the same bytecode on Windows and macOS. They compare both the file contents
and the program output across systems.

To look inside a program, use `Tara ir app.tara` to inspect the intermediate
representation, `Tara verify app.tbc` to check a compiled file, or
`Tara disassemble app.tbc` to read its instructions. The [command guide](docs/tools.md)
covers diagnostics, runtime limits, and execution modes.

## VS Code

The [Tara extension](editors/vscode/README.md)
provides syntax highlighting with your current theme, completion, snippets,
hover help, formatting, and live compiler and ownership diagnostics.

After installing the extension, use **Tara: Select Compiler** to choose the
`Tara` executable you built above (`Tara.exe` on Windows). Open
[examples/comprehensive.tara](examples/comprehensive.tara) and use the
editor’s Run or Build button to try the complete score report.

## Install a package

With Tara and Git on your PATH, install a public repository in one command.

```sh
Tara install TA2x/LibraryTara
```

Use `import LibraryTara` in a script, then call `LibraryTara.Add(2, 3)`.
Tara checks the repository's default branch and saves a copy for your
user account. No tags, project manifest or lockfile are required.
Run `Tara update LibraryTara` to get newer code.

You can also pick a branch, a folder, or both. For example, install this
repository's score parser directly and use `import scores`.

```sh
Tara install TA2x/Tara-Lang/examples/packages/libs/scores@master
```

Projects with `tara.toml` keep their own dependencies. See the
[package guide](docs/packages.md#choose-a-branch-or-folder) for details.

Try the [included project](examples/packages/) after the release build.
These commands work in PowerShell and Unix shells from the repository root.

```sh
cd examples/packages
cargo run --release --locked -- install ./libs/scores --offline
cargo run --release --locked -- run app.tara
cargo run --release --locked -- test
cd ../..
```

The app prints `85`. Running and building stay offline. A pure Tara
package compiles into the caller's bytecode, so the receiving machine
needs only TVM.

## Concurrent tasks

Use `spawn` to queue an ordinary function call and `await` to collect its
result. Both calls below can be in progress at once. The compiler checks
that each array moves to one task and each handle is awaited at most once.

```tara
func Total(scores: Array<int>): int {
    sleep(1)
    return get(scores, 0) + get(scores, 1)
}

make morning = spawn Total(array(10, 20))
make evening = spawn Total(array(15, 25))
show(await morning + await evening)
```

```text
70
```

TVM schedules tasks on one thread. A timer pauses only its caller.
Read the [task guide](docs/tasks.md) for ownership and error handling,
or run [examples/tasks.tara](examples/tasks.tara).

## Build a local JSON API

The [books example](examples/network/books.tara) starts a local HTTP server,
sends a book title to `POST /books`, saves it in SQLite using a bound
parameter and reads the response. One process runs both sides. It picks
a free loopback port and uses an in-memory database.

```sh
cargo run --locked --release -- run examples/network/books.tara
```

```text
201 [{"id":1,"title":"A Reader's Guide"}]
```

The [network and database guide](docs/network.md) covers `JSON`, `Dict`,
`TCP`, `UDP`, `HTTP` and `SQLite`, including timeouts and memory limits.

## Inspect a program before running it

The [inventory app](examples/inventory) tracks stock across sessions. Inspect
it first to see which services it uses. Then let it read from the terminal
and save changes to `inventory.db` in the current directory.

```sh
Tara inspect examples/inventory/app.tara
Tara run examples/inventory/app.tara --allow stdin,sqlite
```

Try `add`, `Tea` and `8` on separate lines, then `list` and `quit`.
TVM checks the entire compiled program before it runs. Access controls
are opt-in. See [permissions and deployment](docs/deployment.md) for
Windows commands, runtime budgets, safety limits and compatible builds.

## Explore Tara 0.21.0

The [standard library](docs/standard.md) ships with Tara. Import `IO`,
`File`, `Math`, `Strings`, `Collections`, `Iter` or `Testing` directly.
Try a [lazy iterator](examples/iterators.tara) with a [lambda](docs/functions.md#lambdas).
This prints `4`, `16` and `36` after examining only the first six integers.

```tara
import Iter

make evens = Iter.Filter(Iter.Range(1, 1000000000), n => n % 2 == 0)
make squares = Iter.Map(evens, n => n * n)
for value in Iter.Take(squares, 3) {
    show(value)
}
```

```text
4
16
36
```

Start with [an interactive scorebook](docs/scorebook.md) to read, validate,
save and test input. If you wrote code for 0.15.2 or 0.16, follow the
[standard library migration table](docs/standard.md#updating-older-code).

Run the [score example](examples/standard.tara) and its
[tests](examples/standard/scores_test.tara) with no package setup.

```sh
./target/release/Tara run examples/standard.tara
./target/release/Tara test examples/standard
```

Use `try File.Read("notes.txt")` in a throwing function or handle a
failure with `catch`. The [notes example](examples/standard/notes.tara)
reads a line with `IO.Input("Note: ")` and saves it with `File.Append`.

[Call a C or Rust library](docs/native.md) through an ordinary Tara module.
The [native demo](examples/native/demo.tara) uses `NativeMath.Sqrt(81.0)` and
`Uppercase("Straße")`. It handles errors with `try` and `catch`.
For external native packages, inspect the builds with `Tara libs app.tara`,
approve reviewed code once with `Tara trust app.tara`, then use
`Tara run app.tara`. TVM rechecks the builds before every run.
Native libraries run with your operating system permissions.

Split a program into [local modules](docs/modules.md) with `import rules.points as points`
or `from players import Player`. Use `public` to share a declaration.
The [scoreboard example](examples/modules/scoreboard.tara) compiles three
source files into a single portable program.

```sh
./target/release/Tara build examples/modules/scoreboard.tara
./target/release/tvm examples/modules/scoreboard.tbc
```

[Follow a battery reading](examples/results.tara) from a sensor to the
display. Use `Option<int>` for a reading that may be missing. A function
declared with `: int throws` returns the percentage or reports an invalid
reading. [Handle the error](docs/results.md) with `try` and `catch`, or
pass it to the caller with `make level = try percentage(value)`.

Use `larger(12, 18)` for inferred integers or `larger<int32>(12, 18)`
to choose the width. The [generics example](examples/generics.tara)
also shows how `winner<T: Scored>` can compare scores and return the
winning player with its name and other fields intact.

A function that needs a score can take a `Scored` trait. A function that
needs the full player can take a `Player`. Either way you pass the same
object and call `p.score()`. Try [polymorphism.tara](examples/polymorphism.tara)
or read about [inheritance, traits and their cost](docs/inheritance.md).

Use a [class](docs/classes.md) when several parts of a program need to
work with the same object. Run [classes.tara](examples/classes.tara) to
see two names share one player's health. The [scoreboard](examples/weak.tara)
uses a weak reference so a player can leave without staying in memory.

[Run the player example](examples/player.tara) to see a `Player` struct,
a `damage` method and an exhaustive `match` over a status enum. Copying a
player gives you an independent health value. Add an owned inventory array
and assignment transfers the whole player instead.

Choose the width of a whole array with `make pixels: Array<uint8> = array(0, 255)`.
A million such values use one million bytes of element data. A borrowed slice
shares those bytes and a clone copies just its selected range. Try
[packed.tara](examples/packed.tara) or see the [roadmap](docs/roadmap.md)
for upcoming work on concurrency and asynchronous programming.

| Topic | Where to start |
| --- | --- |
| Numbers, booleans, strings, and type inference | [Values and expressions](docs/values.md) |
| Conditions, loops, and block scope | [Control flow](docs/control-flow.md) |
| Typed functions, recursion, and generic functions | [Functions and types](docs/functions.md) · [Example](examples/functions.tara) |
| Classes, constructors, private fields and weak references | [Shared objects](docs/classes.md) |
| Type parameters, constraints and specialization | [Generics](docs/generics.md) |
| Inheritance, abstract classes, virtual methods and traits | [Share behavior](docs/inheritance.md) |
| Console, files, text, math, collection algorithms and tests | [Standard library](docs/standard.md) |
| Install, pin and update dependencies | [Package guide](docs/packages.md) · [Example](examples/packages/) |
| C and Rust libraries | [Native packages and trust](docs/native.md) · [Example](examples/native/) |
| Local files, imports and visibility | [Modules](docs/modules.md) · [Example](examples/modules/) |
| Missing values, errors and payloads | [Checked errors, Result and Option](docs/results.md) |
| Structs, methods, enums and pattern matching | [Model a player](docs/records.md) |
| Typed arrays, UTF-8 text, moves, and borrowing | [Collections and ownership](docs/collections.md) · [Example](examples/collections.tara) |
| A complete program with a step-by-step explanation | [Build a score report](docs/README.md#build-a-score-report) |
| Keywords, grammar, built-ins, and operation costs | [Language reference](docs/reference.md) |
| Bytecode layout, verification, and execution limits | [TVM bytecode reference](docs/bytecode.md) |

Tara 0.21.0 runs scripts and multi-file projects. Borrowed views stay within the function that creates them. TVM supports [closures and higher-order functions](docs/functions.md#first-class-functions-and-closures). See
[which programs compile to TVM](docs/tools.md#which-programs-can-i-compile)
and the [current language limits](docs/reference.md#scope-of-this-version).

## Contributing

Try an [example](examples/), improve the guide, or [report a bug](https://github.com/TA2x/Tara-Lang/issues).
For a bug report, include the smallest Tara program that reproduces the
problem, the command you ran, your operating system, and what you expected
to happen.

If you’re working on the [compiler or runtime](src/), the [test suite](tests/)
covers language behavior, diagnostics, bytecode verification, and memory
allocation. Run the same Rust checks as [CI](.github/workflows/ci.yml)
from the repository root.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release
```

## License

Tara is distributed under the [GNU General Public License v3.0](LICENSE.txt).
