# Tara development roadmap

This is the proposed build order for the [architecture](ARCHITECTURE.md).
Each milestone ends with a working program or a testable specification.
Keep the interpreter usable throughout. Avoid assigning completion percentages
until a milestone has measurable acceptance criteria.

## Development status for 0.5

The [baseline grammar](spec/v0.1/README.md), [0.2 migration notes](spec/v0.2/README.md)
and complete example output snapshots cover milestone 1. A GitHub Actions
workflow runs the local checks. Milestone 2 now resolves lexical slots
before execution, checks declaration order and reports source locations.
Single-file diagnostics use byte ranges with an on-demand line lookup.
The 0.2 integration was merged into master at `9da98d6`.

Milestone 3 adds [static typing and verified IR](spec/v0.3/README.md).
The normal execution path checks types and runs the interpreter. The
`check` and `ir` commands also build and validate typed control flow.
Use the interpreter as the execution reference for the portable backend.

Milestone 4 implements the [TBC 1.0 format and TVM](spec/v0.4/README.md).
Linux builds artifacts from each bundled example. Windows and macOS test
the identical files using only their native runner and bytecode. Interpreter
comparisons and malformed input checks run in both build profiles.

Milestones 3 and 4 reached master at `b787b94`. Milestone 5 adds
[ownership and collections](spec/v0.5/README.md) to the portable backend.

### Reviewing milestone 5

The branches below form a single chain from `b787b94`. Review each against
its predecessor or merge `integration/tara-0.5` once for the complete set.

| Order | Branch | Change |
| --- | --- | --- |
| 1 | `feature/owned-buffers` | Owned integer arrays, UTF-8 text and verified transfers |
| 2 | `feature/borrowed-slices` | Shared and exclusive loans, allocator checks |
| 3 | `feature/collection-language` | Source operations, typed IR, cleanup and negative fixtures |
| 4 | `feature/ownership-diagnostics` | Source locations for ownership errors |
| 5 | `feature/buffer-slot-reuse` | Recycle temporaries and remove redundant transfers |
| 6 | `feature/collection-conformance` | Portable TBC 1.1 fixture and bytecode mutation tests |

On the [collections fixture](spec/v0.5/collections.tara), `82803b8` reduced
the entry frame from 21 to 17 slots and the artifact from 664 to 632 bytes
relative to `c0834fb`. The allocator tests measure moves, borrows, copies
and cleanup separately. See the [test method](spec/v0.5/README.md#reproducing-the-checks).

### Next deliverable

Start milestone 6 with offline local imports, explicit exports and a
deterministic module graph. Compile two source files into one artifact
and test missing imports, private names and cycles before adding package
resolution and host capabilities.

### Identifier storage measurement

Using the Linux method below on the same machine, compare `c55739d` with
`59f888d`. Both use source spans, retain source text for diagnostics and
resolve names before execution. The second shares identifier storage. The
table reports median peak resident memory for five runs per binary per input.

| Source workload | Before (KiB) | After (KiB) | Expected output |
| --- | ---: | ---: | ---: |
| Repeated assignments as generated below | 38,048 | 31,780 | 100000 |
| Distinct declarations | 30,000 | 27,244 | 99999 |

Generate the second input with one line `make xN=N` for each decimal N from
0 through 99999, then `show(x99999)`. These measurements include the
temporary identifier table. Its lifetime ends after parsing. Further work
should measure throughput separately, since interning adds hashing.

### First memory measurement

On this Linux x86-64 environment, the following single-file workload stressed
the front end by repeating a statement in the source, rather than running a
short loop. Both binaries printed `100000` on every run.

| Revision | Median peak resident memory | Samples in KiB |
| --- | ---: | --- |
| `8e4bffa` | 85.2 MiB | 87232, 87268, 87172, 87112, 87232 |
| `1602b68` | 35.5 MiB | 36376, 36372, 36388, 36496, 36412 |

Peak resident memory fell by about **58% on this input**. This includes
source loading, parsing, AST storage and execution. It does not measure
steady-state heap use, general throughput or native compiler performance.

To reproduce, compile each revision's Rust sources separately with
`rustc --edition 2021 -O src/main.rs -o Tara` using Rust 1.100.1. Generate
the same input with

```python
from pathlib import Path
Path("program.tara").write_bytes(
    b"make x = 0\n" + b"x = x + 1\n" * 100_000 + b"show(x)\n"
)
```

Alternate the binaries for five fresh processes each. Record Linux
`wait4` child `ru_maxrss` in KiB and compare medians. Use a small launcher
so its own resident memory does not dominate the child measurement.
Record OS, architecture and compiler flags with future results.

## Milestones and exit criteria

### 1. Specify the current language and approve changes

**First deliverable** — a versioned grammar, a semantics table and small
input/output fixtures. Identify cases where current examples rely on
behavior that should change.

- Record operator precedence, chained assignment, line breaks, condition
  conversion, mixed numeric equality, integer limits and string escapes.
- Decide how `make` updates migrate to `=`, how typed and generic functions
  interact, and how `nil` and `void` map to optional values and procedures.
- Specify lexical visibility, nested functions, recursion and captures.
  Decide which operations require explicit copying, borrowing or mutation.
- Establish CI for formatting, Clippy, debug and release tests. Include
  successful and failing files with expected stdout, diagnostic and status.

**Exit** — every current example has expected behavior. Every proposed
breaking change has a before/after example and migration plan. The suite
identifies which language version each fixture targets.

### 2. Diagnostics and name resolution

Add source spans to syntax nodes, stable diagnostic IDs and a source map.
Resolve declarations to symbol IDs and lexical slots. Diagnose duplicate
names, missing bindings, invalid assignment and use before initialization.
Maintain the existing execution path while comparing resolution results.

**Exit** — test failures identify a file, range and reason, including UTF-8
input and nested scopes. Changing an unrelated caller's local names cannot
change a callee's resolution.

### 3. Typed IR and control flow

Infer locals, verify explicit function contracts before execution, check
return paths and specialize simple generic functions. Lower branches,
short-circuit expressions, loops and calls to typed basic blocks. Provide a
readable IR dump and validate block arguments, edges and operation types.

**Exit** — an invalid call is diagnosed before any earlier output is printed.
The square example in the architecture has a checked integer multiply.
Factorial and nested loops have validated control flow. An untyped identity
function works for both integers and strings under the chosen generic rules.

### 4. First portable execution

Limit the first TVM slice to scalar values, immutable constants, branches,
functions and output. Write the format specification, emitter, disassembler,
bounded verifier and iterative execution loop together. Keep unrestricted
heap references out of this slice.

**Exit** — compile once on Linux, then run identical bytes on a second host
without source files. Compare output and failures with the interpreter.
Reject corrupt lengths, bad jumps, uninitialized slots and mismatched calls.
Deep recursion hits a configured TVM limit without overflowing the host stack.

### 5. Ownership and collections

Introduce moves, borrowed views and exclusive mutation in the IR. Check
loans, definite initialization and cleanup across all exits. Add owned
UTF-8 strings, arrays and slices. Extend verifier rules in the same change
as each new instruction. Document the costs of each collection operation.

**Exit** — negative fixtures cover aliasing, use after move, invalidated
views and escaped locals. Allocation instrumentation verifies that moving
a buffer never copies its elements, borrowing a slice allocates nothing,
and every initialized owner is released exactly once on tested exit paths.

### 6. Modules, standard library and portable release

Add imports, public interfaces, local packages, reproducible lockfiles and
host capabilities. Establish the minimal core and standard library. Add
file and path examples, a test runner and initial formatting support.
Define compatibility rules and publish the bytecode specification.

**Exit** — a multi-file program builds offline with pinned dependencies.
A single bytecode file passes the conformance corpus on supported Linux,
Windows and macOS hosts. Include x86-64 and ARM64 coverage, a denied host
operation, old artifact loading and explicit incompatible-version errors.

### 7. Native builds and performance

Lower the same verified IR to native objects. Start with scalar functions,
then add control flow, calls, ownership, libraries and linking. Profile
before introducing inlining, bounds-check elimination, vectorization or
specialization policies. Measure binary size alongside speed.

**Exit** — native and portable programs agree on values, output, traps and
cleanup. Publish reproducible comparisons with equivalent optimized Rust.
Investigate slow or allocation-heavy cases individually before claiming
performance parity.

### 8. Developer experience and ecosystem

Expand the formatter, language server, debugger, package tooling, docs and
embedding API on the shared compiler interfaces. Review concurrency, async,
native interop, registry distribution and optional JIT work separately.
Each needs a cost model, safety rules and a working example before adoption.

**Exit** — a fresh installation can create, check, run, test, format, debug
and distribute a small package using documented commands. Release artifacts
include compatibility information, checksums and a migration guide.

## Measurement plan

| Workload | Measure | Failure to investigate |
| --- | --- | --- |
| Empty script and short CLI | Cold startup, runtime footprint and artifact size | Loading unused libraries or initializing a large heap |
| Large generated source | Parse time, peak RSS and allocations per token | Retaining duplicate source, token or syntax storage |
| Numeric kernels and loops | Throughput, checks, allocations and code size | Allocations in scalar loops or repeated dynamic dispatch in native code |
| Recursive and iterative calls | Frame bytes, depth and calls per second | Copying function bodies or growing the host stack in TVM |
| UTF-8 parsing and buffer slices | Allocations, bytes copied and live heap | Deep copies of borrowed ranges or retained large backing buffers |
| Long-running collection workload | Peak and final live bytes, throughput and tail latency | Unbounded growth for a fixed live data set |

Pin machine, toolchain, inputs and optimization flags. Verify answers before
timing. Separate compilation, loading and execution. Report both cold and
warm results with repeated samples and spread. Compare equivalent algorithms,
overflow checks, I/O and allocation policies. Use identical input files and
consume results to prevent dead-code elimination.

Initial **targets for review** are zero heap allocations in steady-state
scalar loops, zero element copies for moves and slices, and native median
runtime within 1.5 times optimized Rust on selected compute kernels. Set
portable startup and memory budgets after the scalar TVM prototype has a
baseline. Track regressions per workload instead of averaging them away.
