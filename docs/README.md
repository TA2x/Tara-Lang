# The Tara 0.21.0 language guide

Tara runs a UTF-8 entry file from top to bottom. You can start with
one line, add types to functions where they help, and compile a program to
portable bytecode when you want to share it.

| I want to… | Read |
| --- | --- |
| Install Tara and run my first program | [Start here](#start-here) |
| Build a real project with input, files and tests | [Interactive scorebook](scorebook.md) |
| Update code using `io.input` or `console.prompt` | [Library migration table](standard.md#updating-older-code) |
| Set up completion, highlighting and tasks | [VS Code](../editors/vscode/README.md) |
| Choose numeric widths and convert data | [Explicit types](values.md#explicit-types-and-constants) |
| Work with numbers, strings and variables | [Values and expressions](values.md) |
| Choose between paths or repeat work | [Control flow and scope](control-flow.md) |
| Transform a sequence lazily | [Iterators](standard.md#iter) · [Lambdas](functions.md#lambdas) |
| Start background work and wait for a result | [Concurrent tasks](tasks.md) |
| Build a JSON API with HTTP and SQLite | [Networking and databases](network.md) |
| Write reusable code | [Functions and types](functions.md) |
| Require matching types or a trait | [Generic functions and methods](generics.md) |
| Share an object and control access | [Classes and weak references](classes.md) |
| Share behavior across classes | [Inheritance and traits](inheritance.md) |
| Use the console, files, math, strings and tests | [Standard library](standard.md) |
| Find a function's source and see how TVM runs it | [Inside the standard library](../stdlib/README.md) |
| Install a library from a directory or public GitHub repository | [Packages and offline builds](packages.md) |
| Call C or Rust from Tara | [Native packages and trust](native.md) |
| Split a project into files | [Modules, aliases and public declarations](modules.md) |
| Handle a missing value or report an error | [Checked errors, Result and Option](results.md) |
| Model values and handle every case | [Structs, methods, enums and match](records.md) |
| Store, edit and share data efficiently | [Arrays, text and ownership](collections.md) |
| Find hot code, measure memory and compile a native executable | [Performance](performance.md) |
| Inspect a program and limit host access | [Permissions, deployment and the inventory app](deployment.md) |
| Check a file, ship bytecode or fix an error | [Tools and diagnostics](tools.md) |
| Look up a keyword, operator, built-in or syntax rule | [Language reference](reference.md) |
| Inspect the binary format, verification and limits | [TVM bytecode](bytecode.md) |
| Put everything together | [Build a score report](#build-a-score-report) |

### Library index

[IO](standard.md#io) · [File](standard.md#file) · [Strings](standard.md#strings) ·
[Math](standard.md#math) · [Collections](standard.md#collections) ·
[Iter](standard.md#iter) · [Testing](standard.md#test-your-project) ·
[JSON and Dict](network.md#json-and-dict) · [TCP and UDP](network.md#tcp-and-udp) ·
[HTTP](network.md#http) · [SQLite](network.md#sqlite)

See [design principles](philosophy.md) and the [roadmap](roadmap.md) for future work.

## Start here

Install [Git](https://git-scm.com/downloads) and the current stable
[Rust toolchain](https://rustup.rs/), which includes Cargo. On Windows,
accept the installer’s prompt for the Visual Studio C++ build tools and
Windows SDK if required. Open a fresh terminal and check that
`cargo --version` works. The TLS and SQLite dependencies compile native
code. Install a C compiler, CMake and build tools if absent. On Debian or
Ubuntu use `sudo apt install build-essential cmake`. On macOS install the
Xcode command line tools. On Windows select Desktop development with C++
and the CMake tools in Visual Studio Installer.

For a fresh checkout, run these commands in PowerShell or in a Linux or
macOS shell.

```sh
git clone --branch integration/tara-0.21 https://github.com/TA2x/Tara-Lang.git
cd Tara-Lang
cargo build --locked --release
```

For an existing clone, save your changes first. From the repository root,
update the branch and rebuild the compiler and runner together.

```sh
git fetch --prune origin
git switch integration/tara-0.21
git pull --ff-only
cargo build --locked --release
```

This guide uses `IO.Input` and the PascalCase library names. A previously
built `target/debug` executable does not change during a release build.
Cargo creates two programs in `target/release`. **Tara**
reads source files and compiles them. **tvm** runs compiled files.

### Your first file

Create `hello.tara` in the repository root. Save it as UTF-8 with the
`.tara` extension. In Windows editors, check that the name did not acquire
an extra `.txt` extension.

```tara
make name = "World"
show("Hello, ", name, "!")
```

```text
Hello, World!
```

Run the program in PowerShell with

```powershell
.\target\release\Tara.exe hello.tara
```

On Linux or macOS, use

```sh
./target/release/Tara hello.tara
```

You can also let Cargo rebuild Tara as needed on any platform.

```sh
cargo run --locked --release -- hello.tara
```

`make` creates a name for a value. `show` prints its arguments side by
side and ends the line. The space after the comma in `"Hello, "` belongs
to the string. Change the name and run the file again.

**How to use the examples.** Each standalone Tara code block is a separate program.
For multi-file projects, follow the filenames given in the chapter. Replace the contents of `hello.tara` with one example at
a time. The next block shows its output. Examples labeled **Expected error**
or **Runtime error** deliberately fail and explain the fix.

## Build a score report

Suppose the first two scores need a five-point adjustment. Keep the original
scores for comparison, edit just the first two entries, and calculate the
average of the adjusted scores. Save this program as `scores.tara`.

```tara
func with_bonus(scores, points: int) {
    if (len(scores) >= 2) {
        make pair = view_mut(scores, 0, 2)
        for (make i = 0; i < len(pair); i = i + 1) {
            set(pair, i, get(pair, i) + points)
        }
    }
    return scores
}

make original = array(70, 80, 90)
make adjusted = with_bonus(clone(original), 5)
make total = 0
for (make i = 0; i < len(adjusted); i = i + 1) {
    total = total + get(adjusted, i)
}

show("Before ", original)
show("After  ", adjusted)
show("Mean   ", total / (len(adjusted) * 1.0))
```

```text
Before [70, 80, 90]
After  [75, 85, 90]
Mean   83.33333333333333
```

1. `clone(original)` gives the function an independent array. If you only
   need the adjusted scores, pass `original` directly and remove the line
   that prints it. That saves a full copy.
2. `view_mut(scores, 0, 2)` gives the loop permission to edit indices 0
   and 1. The upper bound is excluded. The guard handles shorter inputs.
3. `return scores` transfers the array back to the caller. The temporary
   view stays inside the function.
4. The input has three scores. Multiplying the count by `1.0` makes the
   division floating point. With integer division the result would be `83`.
   If you change the input to an empty array, guard the division with
   `if (len(adjusted) > 0)`.

### Compile and share it

Run these commands from the repository root on any supported host.

```sh
cargo run --locked --release -- check scores.tara
cargo run --locked --release -- build scores.tara -o target/scores.tbc
cargo run --locked --release --bin tvm -- target/scores.tbc
```

The first command checks the source without executing it. The second
writes one bytecode file. The third runs that file. To share the result,
send `scores.tbc` to a machine with a compatible, locally built `tvm`.
The recipient can run it without the Tara source or Rust compiler. See
[portable execution](tools.md#run-bytecode-on-another-machine) for details.

## Where to go next

- Follow the guide in order, starting with [values and expressions](values.md).
- Try [functions and recursion](../examples/functions.tara), [arrays and UTF-8 text](../examples/collections.tara)
  or the [complete score report](../examples/comprehensive.tara).
- Read the [portable bytecode reference](bytecode.md) for the file format
  and verification rules.
