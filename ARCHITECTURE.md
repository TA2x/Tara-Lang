# Tara language and runtime architecture

**Proposal for review.** The [README](README.md) describes the running
interpreter. Everything below the baseline describes future work. Examples
marked proposed are design sketches. No bytecode ABI or new syntax is frozen.

## 1. Baseline and goals

The 0.1 baseline at `3224531` reads one source file. The lexer scans UTF-8 with
a byte cursor. The parser consumes one token at a time, builds an owned
abstract syntax tree (AST) and releases the source before evaluation. The
interpreter walks that tree using maps of names to tagged values. It borrows
function bodies, shares immutable runtime strings and checks annotations at
runtime. It still pays for tree allocation, name lookup, host recursion and
dynamic operator dispatch.

The [0.2 development revision](spec/v0.2/README.md) shares identifier storage,
retains the source for diagnostic excerpts and resolves names into indexed
slots before evaluation. The [0.3 development revision](spec/v0.3/README.md)
checks types and can lower concrete function instances to validated basic
blocks. The [0.4 implementation](spec/v0.4/README.md) adds portable bytecode,
an independent verifier and a standalone scalar TVM. The AST remains the
reference executor. Native builds, ownership analysis and the broader
host interface below remain future work.

| Goal | Design choice | How we will judge it |
| --- | --- | --- |
| Python-like ease | Local inference, familiar blocks, useful errors, one command to run a file | Write and run the existing examples without package metadata or ownership annotations on scalars |
| Explicit control | Visible mutation, moves, views, copying, fallible operations and layout choices | A programmer can identify allocations and copies from the source or a compiler report |
| Rust-class performance | Statically typed operations, contiguous data, specialization and optimized native code | Compare matched release workloads, including memory use and startup, against Rust |
| Java-like distribution | Versioned portable bytecode plus a small TVM for each supported host | Run the identical artifact across the target matrix and compare observable results |
| Low memory | Value storage, deterministic cleanup, borrowed views and reusable frames | Measure peak resident memory, live heap, allocation counts and bytes per operation separately |

The first release should optimize for scripts and small command-line tools.
A fast native build and a compact portable build serve different workloads.
An interpreter incurs dispatch overhead. A JIT would also cost startup time,
memory and platform support. Defer it until profiles justify a third backend.

## 2. One language, two delivery formats

```text
.tara files + package graph
         |
         v
 source map -> lexer -> parser -> AST
                                   |
                       names and module resolution
                                   |
                       typed high-level IR (HIR)
                                   |
                    control-flow IR with explicit moves
                                   |
                   initialization, loans, drops, checks
                                   |
                       validated, optimized IR
                       /                     \
             bytecode emitter             native lowering
                     |                          |
             portable .tbc file          object files + linker
                     |                          |
               verifier -> TVM           target executable
                       \                     /
                  core operations + host adapters
```

Keep the existing interpreter as a reference while migrating the common
subset. Compare stdout, returned values, errors and side-effect order. New
static restrictions get their own compile-fail fixtures. Eventually
`tara run file.tara` should compile to memory and enter TVM. A portable build
writes the same verified module to disk. A native build consumes the same
checked intermediate representation (IR) before bytecode encoding. Each
native target needs its own executable. A deployed TVM needs neither the
parser nor a native compiler.

### Component boundaries

Start with modules in the existing Cargo package. Split crates only where
deployment, dependencies or build isolation make that useful.

| Proposed component | Owns | Boundary |
| --- | --- | --- |
| Source and diagnostics | File IDs, UTF-8 byte spans, line indexes, symbols, diagnostic codes | Render text or structured output at the CLI boundary |
| Syntax | Streaming lexer, parser, AST and error recovery | Syntax nodes carry spans. Keep trivia available for a formatter |
| Semantics | Package graph, imports, lexical scopes, type inference, exhaustiveness | Replace names with definition IDs and attach a type to each expression |
| Middle end | Basic blocks, dataflow, ownership, cleanup, optimization | No parser pointers or host-dependent layout in portable IR |
| Bytecode | Encoder, bounded decoder, verifier, disassembler | Share the format specification between compiler and runtime |
| TVM | Instruction dispatch, frames, managed resources, traps | Accept only verified modules and an explicit host interface |
| Native | Target layout, code generation, linking, debug info | Optional build dependency. Keep it out of TVM |
| Libraries and host | Fundamental types, collections, I/O and platform bindings | Core works without an OS. Host effects use declared interfaces |
| Driver and tools | CLI, build cache, package manager, test runner, formatter, language server | Reuse the compiler's syntax and semantic queries |

A compiler session owns its source map, intern table and per-module arenas.
Use compact IDs for recurring names, nodes and types. Release syntax storage
once lowering and diagnostic requirements allow. Bound caches in long-lived
editor sessions. A runtime instance owns its modules, frame storage, heap and
host handles. Instances share immutable verified code where possible.

## 3. Language rules to settle before code generation

### Writing ordinary code

Keep braces, `make`, `func`, `show`, `if`, `else`, `while`, `for`, `return` and
optional statement semicolons. Preserve left-to-right evaluation, lazy logical
operators and integer division toward zero. Specify precedence, statement
boundaries across line breaks, escapes and identifier rules in a checked
grammar. Keep the existing integer, float, string and Boolean spellings.

Proposed default rules for compiled Tara follow.

- Infer local types from initializers. A binding keeps its type. Infer private
  signatures where constraints determine a unique type. Require annotations
  on exported signatures and ambiguous recursion. Compile a generic identity
  function separately for each concrete type used by the program.
- Give `make` a single meaning as a declaration and use `=` for assignment.
  Same-block redeclaration is an error. Inner blocks may shadow explicitly.
  First migrate repeated `make` updates in examples with diagnostics and a
  fix suggestion. A blind rewrite would break loops by shadowing counters.
- Resolve names lexically before execution. Collect module signatures before
  checking bodies. Define top-level script execution order independently of
  declaration discovery. Reject reads before initialization on any path.
- Specify `int` as signed 64-bit and `float` as IEEE binary64. Keep checked
  integer overflow, divide-by-zero errors and the minimum integer edge case
  consistent across profiles. Offer wrapping operations explicitly. Add
  fixed-width types for storage and interop. Require explicit lossy numeric
  conversions in strict code. Decide mixed equality and truthiness in the
  specification before changing the interpreter's existing behavior.
- Prefer Boolean conditions for compiled code. Provide migration diagnostics
  for numeric truthiness. Keep strings valid UTF-8. Distinguish byte length,
  scalar iteration and text segmentation. Validate slice boundaries.
- Introduce value records for state, methods for actions, tagged variants
  and exhaustive matching for alternatives. Prefer composition and generic
  interfaces over inheritance. Use static dispatch unless the programmer
  asks for a dynamic interface. Document field layout only for explicitly
  stable interop types.
- Model absence with `Option<T>` and recoverable failures with `Result<T,E>`.
  Keep bare return for procedures. Decide how existing `nil` values migrate
  before removing their current behavior. A trap includes a code and source
  location for arithmetic, bounds or invalid runtime operations.

The sample test helpers currently accept unrelated types at different calls.
Use them as a test for generic inference. Avoid silently introducing a boxed
dynamic fallback whenever inference fails.

### Executable example of the intended pipeline

This source already runs in the interpreter.

```tara
func int square(n: int) {
    return n * n
}
show(square(7))
```

Resolution gives both uses of `n` the same parameter ID. Type checking selects
checked integer multiplication. The parameter is copyable, so the function
needs no heap allocation or drop. An illustrative unoptimized register
listing follows.

```text
square(i64) -> i64
    r1 = mul.checked.i64 r0, r0
    return r1

entry() -> void
    r0 = const.i64 7
    r1 = call square, r0
    show.i64 r1
    return
```

Both backends must print `49` followed by a newline. The optimizer may fold
this call if it proves the result and preserves effects. For a value that
overflows, the operation must still produce the specified error at the
multiplication site. Tests must exercise a nonconstant input too.

## 4. Ownership and memory

**Recommendation** — use ownership with compiler-checked, inferred borrows
for ordinary code. Keep a tracing collector out of the default runtime.
A borrow checker prevents invalid access. Allocation count and peak memory
also depend on layout, lifetimes, sharing and workload.

| Value | Storage and transfer | Cost visible to the author |
| --- | --- | --- |
| Numbers, booleans and small copyable records | Inline in slots, arrays or registers | Value copy |
| Owned string or growable array | Small descriptor plus contiguous backing buffer | Assignment transfers ownership. Explicit clone duplicates data |
| Borrowed text or array slice | View of owner and range | No element copy. Owner must outlive view |
| Large object with stable address | Explicit owned box | Allocation and deterministic release |
| Shared immutable object | Opt-in reference-counted handle | Retain and release. Weak links for cycles |
| Many short-lived objects | Optional arena with a region lifetime | Bulk release. Long-lived references cannot escape the region |

Treat ordinary read-only parameters as borrowed where the signature permits.
Make consumption and exclusive mutation visible in a public signature.
Infer local loan lifetimes from last use. Avoid lifetime syntax on routine
calls. Require an explicit relationship or an owned result if the origin of
a returned view is ambiguous.

**Proposed syntax sketch** for ownership review only.

```text
make data = read_bytes(path)?     # owns the buffer
make head = data.view(0, 4)?     # borrows a range
show(head)                       # last read ends the loan
data.push(0)                     # may now reallocate
consume(move data)               # transfers the buffer
show(data)                       # compile error, moved above
```

Moving `data.push(0)` before the final read of `head` must fail. The error
should point to the borrow, mutation and later use. A compiler must never
insert a deep clone just to make this program type-check.

### Checking and releasing memory

1. Lower each function into basic blocks of reads, writes, moves, borrows,
   calls, branches and exits. A place identifies a local plus field or index
   projections. Initially treat unknown indices as overlapping.
2. Compute definite initialization at joins by intersection. Compute live
   loans backward from uses and propagate conflicts across loops to a fixed
   point. Allow many readers or one writer. Reject incompatible access,
   use after move, returning a local view and partial moves the checker
   cannot yet prove safe.
3. Insert cleanup on fallthrough, early return, error propagation and loop
   exits. Drop initialized owners once in reverse construction order. Use
   flags for conditional initialization. Traps must release owned resources
   through a defined unwind path or instance teardown. Do not rely on
   user code running after a fatal host failure.
4. Reuse nonoverlapping slots. Keep unboxed values in contiguous storage.
   Use escape analysis to avoid temporary heap objects. Elide bounds checks
   only with proof. Specialize common generic calls while tracking code size.
5. Start with safe Rust and a measured allocator baseline. Add pooling,
   small-string storage or custom allocators only where profiles show a win.
   Never expose raw host pointers in portable artifacts.

Reference counting is for explicit sharing. Unrestricted strong cycles can
leak. Prefer owner trees, weak back-references or arena indices for graphs.
For concurrency, transfer owned messages and allow sharing only of proven
thread-safe values. Start single-threaded. Defer async, atomic shared handles
and parallel scheduling until cancellation, cleanup and data races are
specified. A borrowed callback cannot outlive its source. An escaping closure
must own its captures or use explicit safe sharing.

## 5. TVM and bytecode

Use a register VM with typed virtual slots. A register is a frame index.
This makes temporaries explicit and can reduce dispatches compared with a
stack machine. Measure the cost of larger operands and verify instruction
density before freezing the encoding.

- **Container.** Specify magic, major and minor format versions, feature
  flags, section directory, lengths and entry point. Use fixed-width
  little-endian fields, length-prefixed UTF-8 and explicit alignment.
  Separate types, constants, imports, exports, functions, code and optional
  source maps. Never serialize Rust enums, pointers or native structs.
- **Functions.** Record parameter and result types, register types, frame
  size, block boundaries and cleanup metadata. Start with constants, moves,
  checked arithmetic, comparisons, branches, calls, returns and a typed
  output import. Add allocation and borrowing only with verifier support.
- **Loading.** Bound lengths and allocations before decoding. Reject
  overlapping sections, integer overflow, invalid UTF-8, bad indices,
  missing features, incompatible versions and unresolved signatures.
  Unknown optional metadata may be skipped. Unknown instructions fail.
- **Verification.** Check every function, jump target, register, call
  signature and return. Run dataflow across all reachable paths for
  initialization, ownership, aliasing and cleanup. Reject instructions for
  which safety cannot be established. Source-level checking alone cannot
  establish that externally supplied bytecode is safe.
- **Execution.** Use an iterative dispatch loop, a contiguous slot stack and
  explicit frames containing return PC, base and function ID. Save indices
  across stack growth. Keep scalar tags in function metadata. Represent
  opaque resources by checked handles with generations. Enforce frame,
  allocation, output and optional instruction budgets at the host boundary.
- **Portability.** Pin observable numeric behavior, text encoding, newline
  rules and diagnostics. Define NaN handling, signed zero and float formatting
  before claiming reproducibility. Avoid target-specific fast math by default.
  OS paths, time, entropy and I/O are explicit host services. Verify the same
  artifact on Linux, macOS and Windows, starting with x86-64 and ARM64.
- **Isolation.** The embedder supplies permitted imports. Default-deny
  filesystem, network and process access for restricted instances. Do not
  promise a sandbox until resource exhaustion, host calls and isolation
  have been independently tested. Native binaries carry normal OS privileges.

## 6. Native code, libraries and tooling

Start with an optional LLVM-based ahead-of-time backend after the portable
semantics pass conformance. LLVM offers mature optimization and target support
at the cost of build size and compile time. Isolate it behind an IR consumer
and measure alternatives such as Cranelift if incremental builds suffer.
Lower checks and cleanup explicitly. Avoid undefined behavior on overflow,
invalid shifts or division. Use target data layouts for private types.
Emit debug maps and link a minimal runtime with only used services.

Build the library in layers. Core supplies primitives, options, results,
iteration and borrowing. Collections add buffers, strings, maps and sets.
Standard modules wrap files, paths, time and other host calls. Define output
as a normal host effect so test runners can capture it. Keep native interop
behind audited adapters with explicit lengths, ownership, calling convention,
error mapping and handle release. Native library imports limit portability.

Use one module per file initially. Explicit imports and exports form a graph.
Reject initialization cycles with a path through the graph. Cache compiled
modules by compiler version, source digest, configuration, target and imported
interface hashes. Begin with local packages, then add a manifest, exact
lockfile, checksums and offline builds. Defer a public registry until
versioning and package integrity are specified.

Plan a single CLI with `run`, `check`, `build`, `test`, `fmt` and `disassemble`.
Return stable diagnostic codes, primary spans, related locations and suggested
fixes. Use the same source mapping for stack traces and debugger breakpoints.
Share parsing, resolution and incremental invalidation with the language
server. A REPL can load small modules once persistent bindings and redefinition
semantics are defined.

## 7. Compatibility and review

Version source semantics, bytecode and library interfaces separately. Keep
a corpus of valid programs, rejected programs and old bytecode artifacts.
Breaking changes require a migration example, release notes and a decision
on the supported compatibility window. Freeze the first format only after
two hosts exchange modules and the verifier passes malformed-input tests.

The highest-impact choices to review first are declaration versus update,
strict conditions and numeric conversions, inference boundaries, and the
syntax for mutation and ownership transfer. The [roadmap](ROADMAP.md)
sequences those decisions before implementation depends on them.
