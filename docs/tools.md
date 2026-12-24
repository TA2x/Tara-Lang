[Guide](README.md) / Tools and diagnostics · [Next → Reference](reference.md)

# Tools and diagnostics

Build from the repository root with `cargo build --locked --release`.
The tables below abbreviate the paths to the two programs.

| Program | Windows PowerShell | Linux or macOS |
| --- | --- | --- |
| `Tara` | `.\target\release\Tara.exe` | `./target/release/Tara` |
| `tvm` | `.\target\release\tvm.exe` | `./target/release/tvm` |

`cargo build` without `--release` writes separate binaries to
`target/debug`. Rebuild the version you actually invoke after switching
branches. The [installation instructions](README.md#start-here) target 0.21.0.

## Choose an execution mode

| Command | What it does |
| --- | --- |
| `Tara --version` or `tvm --version` | Show tool and TBC versions. Use `--help` for syntax |
| `Tara inspect app.tara` or `Tara inspect app.tbc` | Verify and [report required permissions](deployment.md) without execution. Add `--json` for tooling |
| `tvm app.tbc --inspect` | Inspect without the compiler. Use `--inspect-json` for JSON |
| `Tara run app.tara --allow none` | Permit computation and console output. [Permissions and limits](deployment.md) also work on `Tara profile`, `Tara test` and standalone TVM |
| `Tara build app.tara --target-tbc 1.12` | Require compatibility with TBC 1.12 or earlier |
| `Tara app.tara` | Run the source directly. Uses the interpreter for scalar programs and TVM for closures, collection operations, structs, classes, traits, enums and `match` |
| `Tara check app.tara --stdin` | Read the entry text from standard input and resolve saved modules beside `app.tara` |
| `Tara check app.tara` | Check syntax, names, types and control flow, including ownership where applicable. Success is silent |
| `Tara ir app.tara` | Print the checked intermediate representation without executing the program |
| `Tara run app.tara` | Compile to verified instructions in memory and execute on TVM |
| `Tara profile app.tara` or `Tara profile app.tbc` | [Profile TVM execution](performance.md). Add `--json` for a machine-readable report on stderr |
| `tvm app.tbc --profile` | Run standalone with counters. Use `--profile-json` to save the same JSON format |
| `Tara native app.tara` | [Build a standalone executable](performance.md#build-a-native-executable) with the host Rust compiler. Use `-o` for a fresh output path |
| `Tara build app.tara` | Write `app.tbc` next to the source without running it |
| `Tara build app.tara -o target/out.tbc` | Choose an output file in an existing directory |
| `Tara verify app.tbc` | Check the compiled file without executing it. Success is silent |
| `Tara disassemble app.tbc` | Verify the file and print the constants, functions, slots and instructions |
| `Tara run app.tbc` | Load, verify and execute the compiled file |
| `Tara install ./libs/scores` | Validate a [local package](packages.md) and pin its source |
| `Tara install owner/repository` | Install the default branch for your user or the current manifest project |
| `Tara install owner/repository@dev` | Track the `dev` branch and refresh it with `Tara update repository` |
| `Tara install owner/repository/libs/Kit@dev` | Install [one folder from a branch](packages.md#choose-a-branch-or-folder) as `Kit` |
| `Tara install owner/repository@1.2.0` | Install a public GitHub release |
| `Tara install --locked --offline` | Restore pinned sources without network access |
| `Tara list` | Inspect package sources and cache health |
| `Tara update scores` | Refresh a direct dependency |
| `Tara uninstall scores` | Remove the installed alias and unused dependencies |
| `Tara packages app.tara scores` | Inspect a direct package's public exports as JSON |
| `Tara test` | Run [test files](standard.md#test-your-project) in this directory and its `tests` folder |
| `Tara test path` | Select a single file or directory |
| `Tara libs app.tara` | Require and check local native manifests and library hashes without loading code |
| `Tara trust app.tara` | Load explicitly reviewed packages, check their signatures and save approval for this entry |
| `Tara untrust app.tara` | Remove saved approval |
| `Tara run app.tara --trust math.manifest` | Grant a reviewed native package for this run. Accepts `.tbc` too |
| `tvm app.tbc --trust math.manifest` | Repeat `--trust` for each [native package](native.md). Native code runs with full process permissions |
| `tvm app.tbc` | Run the same file with just the standalone runtime |
| `tvm app.tbc --frames 128 --fuel 1000000` | Set shared frame and instruction budgets for this execution |

The three native management commands also accept `.tbc` files. Direct
execution, `run` and `tvm` all honor saved approvals. Ordinary `check`
validates discovered native builds. It permits missing builds for
cross-compilation. Use `libs` for strict preflight.

Use the lowercase file extensions `.tara` and `.tbc`. Quote paths containing
spaces. A successful build replaces any previous artifact at that path.
A compilation failure preserves the previous file. Check the build result
before running an existing artifact. Successful commands exit 0. Errors go
to standard error and exit 1. Program output goes to standard output.

### Which programs can I compile?

- Scalar values, typed and inferred functions, direct recursion, known
  function aliases, loops, conditions, printing, structs, classes, traits, enums, `match` and collections work on TVM.
- [First-class functions and closures](functions.md#first-class-functions-and-closures)
  can be passed, returned, stored and printed. A function retains its definition's
  identity. Function comparison is unsupported.
- Closures, collection built-ins, structs, classes, traits, enums, `Option`,
  `Result`, `throws`, native declarations and `match` select TVM during direct execution.
- Use `build` to confirm a program can ship as bytecode. Runtime errors
  can still occur after a successful build.

## Work with a project

Give each source command the entry file. The compiler discovers [local
modules](modules.md) relative to its directory and reports the original
file, line and column on errors. Build once and distribute the resulting
`.tbc`. An imported file checked on its own becomes the entry file, which
can change where its own imports are resolved.

## Run bytecode on another machine

The compiler produces Tara bytecode (TBC). The Tara virtual machine
(TVM) reads it. The bytecode is portable across supported hosts. Each host
needs a runtime built for its own operating system and processor.

**On the build machine**, compile the bundled collection example and
verify the artifact. Here are the PowerShell commands.

```powershell
cargo build --locked --release
.\target\release\Tara.exe build examples\collections.tara -o target\collections.tbc
.\target\release\Tara.exe verify target\collections.tbc
.\target\release\tvm.exe target\collections.tbc
```

Run the same steps on Linux or macOS with

```sh
cargo build --locked --release
./target/release/Tara build examples/collections.tara -o target/collections.tbc
./target/release/Tara verify target/collections.tbc
./target/release/tvm target/collections.tbc
```

The program prints

```text
[22, 30]
[10, 22, 30] -> [10, 22, 30, 40]
π takes 2 bytes
hello π!
```

**On the receiving machine**, put the downloaded `Collections.tbc` next
to a compatible `tvm.exe` or `tvm`. In that directory run
`.\tvm.exe collections.tbc` on Windows or `./tvm collections.tbc` on Linux
or macOS. To build just the runner from a 0.21 checkout, use
`cargo build --locked --release --bin tvm`. The runner works without
the checkout once built.

0.21 emits TBC 1.0 for the original scalar operations, TBC 1.1 for
text and `int64` arrays, TBC 1.2 for fixed-width scalars or casts, and
TBC 1.3 for other array types. Structs require TBC 1.4. Classes and weak references require TBC 1.5. Inheritance, abstract types and
dynamic dispatch use TBC 1.6. Payload enums, `Option` and `Result` use
[TBC 1.7](bytecode.md#tbc-17-extension). Linked native declarations require
[TBC 1.8](bytecode.md#tbc-18-extension). [TBC 1.9](bytecode.md#tbc-19-extension)
adds [standard services](standard.md) and collection algorithms.
[TBC 1.10](bytecode.md#tbc-110-extension) supports shared closure environments.
[TBC 1.11](bytecode.md#tbc-111-extension) adds concurrent tasks and timers.
[TBC 1.12](bytecode.md#tbc-112-extension) adds Json and network and database services.
[TBC 1.13](bytecode.md#tbc-113-extension) adds checked integer range sums.
The 0.21 runner reads all fourteen versions. Use `disassemble` to
inspect the version in the first line. Verification checks structure,
types, control flow and ownership. It cannot establish who wrote the
program or whether it is safe to trust. Run artifacts from trusted sources.

## Read the intermediate representation

Save this short example as `cost.tara`.

```tara
make price = 6
show(price * 7)
```

```text
42
```

Run `Tara ir cost.tara`. The compiler prints a typed intermediate
representation (IR) for inspection. The entry function looks like this.

```text
func @0 entry() -> nil
bb0:
    r0: int = const.i64 6
    store s0.0, r0
    r1: int = load s0.0
    r2: int = const.i64 7
    r3: int = mul.checked.i64 r1, r2
    show(r3)
    return
end
```

- `@0` identifies the entry function. Each concrete version of a generic
  function gets an ID. `fn#` identifies a source function definition.
- `bb0` is a basic block, a sequence of instructions with one exit.
  `branch` chooses between blocks, `jump` transfers control and `return`
  finishes a call.
- `s0.0` is the first named storage slot in scope 0. `r0` through `r3`
  are temporary values. `mul.checked.i64` multiplies two integers with
  overflow checking.
- For collections, look for `move`, `access`, `View`, `ViewMut` and `drop`.
  They identify ownership transfers, access to named storage, borrows
  and cleanup.

Run `Tara build cost.tara` followed by `Tara disassemble cost.tbc`. The
emitter can reuse temporary slots and skip redundant transfers. In this
example, multiplication appears as `MulI r2, r0, r1`. Use the disassembly
of the exact artifact you ran when interpreting TVM instruction numbers.

## Diagnose a failure

### Source errors

Save this program as `cost.tara` and run `Tara check cost.tara`.

```tara
make price = 6
price = "six"
```

**Expected error** `E4001`. A string cannot replace an integer.
The diagnostic reports the path, one-based line and column, error code,
message and source excerpt.

```text
cost.tara:2:1: E4001 [TypeError line 2, col 1] price: expected int, got String
price = "six"
^^^^^
```

The carets mark the operation or name involved. Columns count Unicode
scalar values. A second location can point to an earlier declaration.
Fix the first reported error and run `check` again. Source checks happen
before the program prints anything. A runtime failure can leave earlier
output visible.

| Code | What to check |
| --- | --- |
| `E1001` | Syntax, missing delimiters, literal ranges, duplicate parameters, misplaced `return` or excessive nesting |
| `E2001` | Unknown name. Check spelling, capitalization, declaration order and scope |
| `E2002` | Duplicate declaration. Use assignment to update a variable |
| `E2003` | Expression nesting exceeds the resolver limit. Introduce intermediate values |
| `E3001` | Interpreter runtime failure. Check arithmetic and recursion depth |
| `E4001` | Type mismatch. Check operators, Boolean conditions, arguments and all return paths |
| `E4002` | Invalid call. Check the target and the number of arguments |
| `E4004` | Unknown recursive result. Add a return annotation or put a typed base case first |
| `E4006` | Literal outside the requested range. Choose a wider type or correct the value |
| `E4005` | Type-checking depth or specialization limit. Simplify nested expressions or reduce distinct call signatures |
| `E4100` | Invalid collection operation. Check the [operand types](reference.md#collection-operations) and use a named collection |
| `E4101` | Illegal view transfer. Keep the view local or return owned data |
| `E4801` | Check the arguments to [spawn, await, sleep or yield](tasks.md#common-diagnostics). |
| `E4102` | Ownership check failed. Trace the previous move, conflicting access or missing initialization on another path |
| `E4200` | Check field types and the number of constructor arguments |
| `E4201` | Check the field name and whether the receiver is mutable |
| `E4202` | Check the method name and receiver type |
| `E4203` | Check the enum declaration and qualified variant name |
| `E4204` | Check pattern syntax, omitted cases, duplicates and unreachable arms |
| `E4300` | Check the constructor signature and avoid returning or reassigning `self` |
| `E4301` | A private member is visible only inside its declaring class |
| `E4302` | Initialize the named field on every path through `init` before reading it |
| `E4400` | Start the child initializer with `super(...)` and supply the parent’s arguments |
| `E4401` | Check method visibility, explicit parameter and result types, and whether the base method allows an override |
| `E4402` | Construct a concrete class and implement all required methods |
| `E4403` | Match the public trait signature or provide one implementation for competing defaults |
| `E4500` | Check for duplicate or unused type parameters, invalid constraints and generic virtual methods |
| `E4501` | Check the number of type arguments, conflicting inferences and packed array element types |
| `E4502` | The type fails a constraint. Check the numeric family, base class or explicitly implemented traits |
| `E4600` | Check the case payload, including whether it needs a value. Keep views and nested payload enums out of variants |
| `E4601` | Give `None` or `Err` a success type through a binding or function signature |
| `E4602` | Pass the same error type with `try` or handle it with `catch`. Use `?` to pass on `None` in an `Option` function |
| `E4603` | Check the `throws` signature and the success or error value. A `try … as` block needs a following `catch` |
| `E4700` | Move imports to the start of the file |
| `E4701` | Check the path, spelling, UTF-8 encoding and project directory |
| `E4702` | Break an import cycle or reduce the import depth or file count |
| `E4703` | Check the imported name and its `public` declaration |
| `E4704` | Give conflicting imports unique aliases and avoid reserved names |
| `E4705` | Move executable code into the entry file or a function. Use literal constants for shared data |
| `E4800` | Use a concrete [native declaration](native.md#declare-a-function) with explicit supported types and no body |
| `E5001` | Internal IR failure. Save a minimal reproducing file and the compiler revision for a bug report |

### TVM traps

Upgrading an expired weak reference stops execution. Check `alive(w)`
before `upgrade(w)` and keep the resulting handle while you use the object.
See [weak references](classes.md#observe-without-keeping-an-object-alive).

Save this example as `index.tara`. It passes `check` because the index is
an integer. The bounds check happens on execution.

```tara
make values = array(1)
show(get(values, 1))
```

**Runtime error** `index out of bounds`. The only valid index is zero.
`Tara run index.tara` reports

```text
index.tara: TVM: function 0 block 0 instruction 3: index out of bounds
```

Build and disassemble the same program. Find `func @0`, then `bb0`, then
instruction `0003`. That instruction is `Get`. TVM counts from zero. For
a text boundary trap, check that both offsets fall between whole UTF-8
characters. For a budget failure, check the
[runtime limits](reference.md#implementation-limits) and look for a loop
or recursive call that never stops.

### Common setup problems

| Symptom | Action |
| --- | --- |
| PowerShell cannot find `Tara.exe` | Use `.\target\release\Tara.exe` from the repository root after a release build |
| `console` or `prompt` fails to resolve | Update to `IO.Input`. Check the [migration table](standard.md#updating-older-code) for the remaining names. |
| `IO` fails to resolve | Rebuild from `integration/tara-0.21`. Check `Get-Command Tara` in PowerShell or `command -v Tara` in a shell, then select the same binary in VS Code. |
| Usage only lists `check` and `ir` | Run `git switch integration/tara-0.21`, then `git pull --ff-only` and `cargo build --locked --release`. Use the new binary in `target/release` |
| Cargo cannot find `Cargo.toml` | Change into the `Tara-Lang` repository directory |
| Native package requires explicit trust | [Review and approve the build](native.md#review-once-and-run) before running |
| Unsupported TBC version | Rebuild the receiver's `tvm` from the compiler's source revision |
| Cannot capture an owner or view | Pass the owned value explicitly or capture a scalar from it |
| A path or extension fails | Verify the exact file name, quote paths with spaces and create the output directory first |

[Next → Language reference](reference.md)
