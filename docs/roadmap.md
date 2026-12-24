# Tara language roadmap

See [Tara’s design principles and library plan](philosophy.md) for the decisions behind this roadmap.

Tara supports procedural, object-oriented, functional, and generic programming
as a design goal. The [language reference](reference.md) describes the syntax
available in 0.21. Later entries here are plans, and their order may change.

## 0.6 · Scalar types and function signatures

The compiler checks explicit types alongside inferred ones. A single generic
body can specialize its literals for different argument widths. Both the
interpreter and the TVM compiler use those decisions. TBC 1.2 adds portable
constants and numeric instructions while keeping older bytecode readable.

Use `func name(parameter: Type): Result` for both free functions and struct
methods. `public` marks a file-level declaration. The [module system](modules.md) uses it for visibility. The [function guide](functions.md#public-functions-and-captured-variables)
shows how to write a working version of `damage` now.

## 0.7 · Packed collections

[Packed arrays](collections.md#choose-an-element-type) carry a single element
type through function signatures, owned buffers, shared and mutable slices,
and the TBC 1.3 verifier. The compiler still infers `int64` for `array(1, 2)`.
The allocation tests measure payload sizes, moves, borrows and explicit
copies. The bytecode tests run a million `uint8` elements with a one-million-byte
payload budget.

## 0.8 · Structs, methods, enums and match

[Value structs](records.md) use copy-on-write storage for copyable fields
and move semantics for owned buffers. Methods receive exclusive access
to `self`. The compiler checks enum identities and exhaustive matches.
[TBC 1.4](bytecode.md#tbc-14-extension) adds checked layouts and method calls.

## 0.9 · Classes and shared identity

[Classes](classes.md) add typed constructors, public and private members,
reference identity and automatic reference counting. Weak references let a
scoreboard observe a player without extending its lifetime. TBC 1.5
verifies the target layouts, initialization and reference operations.
See the [class](../examples/classes.tara) and [observer](../examples/weak.tara)
examples.

## 0.10 · Inheritance and traits

[Single inheritance and traits](inheritance.md) let classes share behavior
through abstract methods, virtual methods, overrides and trait defaults.
Each object stores its fields in one allocation. The compiler resolves
calls directly when possible. [TBC 1.6](bytecode.md#tbc-16-extension)
shares dispatch tables across instances.

## 0.11 · Explicit generics

[Generic functions and methods](generics.md) accept named type parameters,
numeric constraints, classes and combinations of traits. Callers can infer
types or select them explicitly. The compiler bounds specialization work
and reuses checked instances. The [benchmarks](generics.md#measure-the-cost)
cover elapsed time, peak live heap usage and bytecode size.

## 0.12 · Enum payloads and error handling

[Enum variants](results.md) carry typed data. `Option<T>` expresses absence,
`Result<T, E>` reports failures and `?` propagates them. The compiler checks
coverage, ownership and error types. [TBC 1.7](bytecode.md#tbc-17-extension)
keeps scalar payloads in the existing slot. Try the
[battery example](../examples/results.tara).

## 0.13 · Local modules

[Imports and aliases](modules.md) connect local files through explicit
`public` declarations. The compiler resolves shared dependencies once
and removes unused functions from the portable artifact. The
[scoreboard](../examples/modules/scoreboard.tara) combines three files.

## 0.14 · Native libraries

[Native packages](native.md) expose C and Rust code through ordinary Tara
imports and typed declarations. [TBC 1.8](bytecode.md#tbc-18-extension)
records signatures independently of the host. TVM requires explicit
manifest trust and verifies the platform, ABI and artifact hash. Try the
[math and Unicode example](../examples/native/demo.tara).

## 0.15 · Core standard library and tests

[Standard modules](standard.md) provide console and UTF-8 file I/O, math,
strings, array algorithms and testing. `Tara test` runs test files.
[TBC 1.9](bytecode.md#tbc-19-extension) adds verified runtime services
and in-place array operations. [Native package review](native.md#review-once-and-run)
checks local builds and remembers approvals outside the repository.

### 0.15.2 · Standard library names

This release used lowercase names throughout, including `io.input` and
`file.read`. See [how the library works](../stdlib/README.md) for the Tara
declarations and their TVM implementations. The [migration table](standard.md#updating-older-code) lists
each rename. The [scorebook tutorial](scorebook.md) combines terminal
input, local modules, tests and file storage.

## 0.16 · Packages

[Install a package](packages.md) from a directory or a public GitHub
release. Tara checks the graph, pins each source in `tara.lock`, verifies
cached snapshots and completes imports in VS Code. The
[score parser example](../examples/packages/) runs without a registry.
See [performance measurements](packages.md#measure-the-cost).

## 0.17 · Functions and iteration

[Closures and lambdas](functions.md#lambdas) can be passed and returned on
TVM. [Iter](standard.md#iter) builds lazy sequences in Tara. Use `for item in source`
to consume a sequence. Standard library names use PascalCase again, including
`IO.Input` and `Strings.ParseInt`. See the [migration table](standard.md#updating-older-code).

## 0.17.1 · Simpler package installs

`Tara install owner/repository` installs the default branch for the current
user. A [library](packages.md) can be a single `lib.tara` file. New scripts
need no project files. Existing manifest projects remain isolated.

## 0.17.2 · GitHub branches and library folders

[Choose a branch or folder](packages.md#choose-a-branch-or-folder) with
`Tara install owner/repository/libs/Kit@dev`. Multiple libraries can share
one repository and update independently.

## 0.18 · Concurrent tasks

[Tasks](tasks.md) use `spawn`, `await`, `yield()` and `sleep(ms)`. TVM schedules
independent stacks on one thread. The compiler and verifier check ownership
at task boundaries. [TBC 1.11](bytecode.md#tbc-111-extension) carries these
operations to the standalone runner. Try the [task example](../examples/tasks.tara).

## 0.19 · Networking, web services and storage

[JSON and Dict](network.md#json-and-dict) provide immutable `Json` values.
[TCP and UDP](network.md#tcp-and-udp), the [HTTP client and server](network.md#http)
and [SQLite](network.md#sqlite) use bounded workers. TVM can run another
task during I/O. The [books example](../examples/network/books.tara)
exercises a request from the client through the database and back.
[TBC 1.12](bytecode.md#tbc-112-extension) runs these programs independently.

Future work includes cancellation, parallel CPU execution, streaming,
richer server routing and additional database drivers. Existing file and
native calls remain synchronous.

## 0.20 · Profiling, optimization and native compilation

[Profile a program](performance.md) from source or bytecode. TVM reports
work by function, block and opcode, plus peak frames, slots and metered
bytes. Scalar updates avoid unnecessary value copies and [TBC 1.13](bytecode.md#tbc-113-extension)
can sum a range without materializing it. The first native backend
builds supported scalar programs for the host via `rustc`. Run the
[comparison script](../ci/performance.py) to measure all three workloads.

## 0.21 · Permissions, compatibility and deployment

[Inspect source or bytecode](deployment.md) before execution, restrict
host services per run, apply budgets to tests and check the target TBC
version during a build. The editor exposes inspection and restricted
runs. [Archived programs](../tests/compatibility) cover TBC 1.0–1.13.
The [inventory app](../examples/inventory) exercises persistent storage,
input validation, pagination and restarts.

## Future milestones

| Milestone | Focus |
| --- | --- |
| 0.22 candidate | Task cancellation and bounded streaming for longer-running applications |
| 1.0 | Stable language, runtime, library and package contracts |
| After 1.0 | Gradual compiler self-hosting and ecosystem expansion |

Each milestone should ship with runnable examples, diagnostics, editor
support, and tests that compare execution modes. New bytecode features
must specify their wire representation, validation rules, and runtime cost.
