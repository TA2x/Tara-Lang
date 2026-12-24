[Guide](README.md) / Performance

# Profile Tara and build a native program

Run [performance.tara](../examples/performance.tara) to see the difference
between building a collection and computing a single answer.

```tara
import Collections

func Total(limit: int): int {
    return Collections.Sum(Collections.Range(1, limit + 1))
}

make n = 1000000
show("Sum from 1 to ", n, " = ", Total(n))
```

```text
Sum from 1 to 1000000 = 500000500000
```

## Find work with the profiler

Use the [release build](tools.md). Profiling executes your program once.
Input, file writes, database transactions and network calls still happen.
The same native package approvals apply as for `Tara run`.

```sh
Tara profile examples/performance.tara
Tara build examples/performance.tara -o total.tbc
tvm total.tbc --profile
Tara disassemble total.tbc
```

Both profile commands keep program output on stdout. The report goes
to stderr. A typical run on a 64-bit machine includes these lines.

```text
Peak stack  2 frames  8 slots (192 bytes of values)
Budget charged  0 buffer bytes  0 string bytes  37 output bytes
Instructions        Calls    Hottest block    Function
           6            1    bb0 (1)    @0 "entry"
           5            1    bb0 (1)    @1 "Total"
```

The counts describe TVM work. A single instruction can sort a large
array or wait for a server, so a high count alone cannot tell you which
function took the longest. Compare elapsed times separately.

- **Instructions** include block terminators. A call counts in the caller.
  The callee's instructions appear in its own row. The ten busiest functions
  are ordered by instruction count. Match `@1` and `bb0` to the function
  and basic block in the disassembly.
- **Calls** include the initial entry and spawned invocations. Resuming a
  suspended task continues the same call. Completing a worker operation
  counts the service once. **Fuel** also covers argument lists, call
  setup, I/O, timers and other metered work.
- **Peak stack** tracks the maximum number of live frames and slots across
  all active and suspended tasks. Slot bytes describe the value storage.
  Additional heap allocations, compiler memory, native code, worker stacks
  and unused vector capacity lie outside that figure.
- **Budget charged** tracks cumulative payload bytes against TVM's buffer,
  string and output limits. Output includes metered writes to files and
  sockets. Releasing a value frees storage without refunding budget.
  See the [allocation tests](../tests/allocations.rs) for measured peak
  live heap bytes and allocation counts.
- **Elapsed time** covers instrumented execution and output flushing.
  Compilation, bytecode verification, library setup and report formatting
  happen outside that interval. Regular execution compiles out the
  profiling callbacks. Use regular release runs for benchmarks.

### Save a machine-readable report

```sh
Tara profile examples/performance.tara --json 2> profile.json
Tara profile total.tbc --json 2> compiled.json
tvm total.tbc --profile-json 2> standalone.json
```

Check the exit status first. On success stderr contains one JSON object.
On failure stderr may also include diagnostics. `elapsed_ns` is wall time
in nanoseconds. `instructions`, `fuel_used`, `peak_frames`, `peak_slots`,
`slot_bytes`, `buffer_bytes_charged`, `string_bytes_charged` and
`output_bytes_charged` are integers. `opcodes` maps instruction names
to counts, grouping control-flow endings under `Terminator`.
`functions` includes every function, with `id`, `name`, `calls`,
`instructions` and a `block_entries` array indexed by block number.

## Sum a range without an array

`Collections.Sum(Collections.Range(start, stop))` sums consecutive
integers, including `start` and excluding `stop`. A single bound starts
at zero. Reversed and empty ranges sum to zero. Bounds run once in source
order. Check the disassembly for `SumRange`.

TVM uses a constant-time formula with 128-bit intermediates. It checks
the lowest partial sum as well as the final answer. For example, summing
from −5,000,000,000 through 5,000,000,000 would give zero mathematically.
Tara reports integer overflow because the negative prefix exceeds the
range of `int` before the positive terms cancel it.

The compiler also handles a named range immediately followed by its sum
when it can prove the range dies in that block. If you later read or
modify the array it keeps ordinary collection semantics. Complex control
flow can prevent the optimization. In that case use the nested call when
you need only the sum.

## Build a native executable

Use `Tara native` to compile a supported program for the current host.
The build requires stable `rustc` and a system linker on PATH. Running
the executable requires neither Cargo nor TVM.

```sh
Tara native examples/performance.tara
```

On Linux or macOS run `./examples/performance`. In PowerShell run
`.\examples\performance.exe`. Choose a different output name with
`Tara native examples/performance.tara -o total` or `-o total.exe` on
Windows. Use an existing directory and a fresh filename. Publication
uses a hard link so an existing file is never replaced.

The compiler type-checks the program and verifies its bytecode. It then
lowers supported operations to temporary Rust source, runs the host Rust
compiler with optimizations and removes the temporary directory. The
executable contains the program's logic and a small runtime for checked
arithmetic, fuel and output limits.

| Supported in 0.20 | Use `Tara build` and TVM for |
| --- | --- |
| `int`, `float`, `bool`, `char`, string literals and `void` | Explicit narrow or wide numeric operations, dynamic string concatenation and buffers |
| Arithmetic, comparisons, branching, loops and `show` | General arrays, objects, closures, payload enums and tasks |
| Direct calls with an acyclic call graph and fused range sums | Recursion, dynamic dispatch, I/O services, database calls and external adapters |

A native function may have up to 64 parameters and 256 slots. The
maximum static call depth is 64. The backend rejects unsupported programs
before publishing an executable. It accepts source entry files only.
For a portable artifact, `Tara build` still writes a `.tbc` file. For
calling C or Rust from a TVM program, see [native packages](native.md).

## Reproduce the measurements

```sh
cargo build --locked --release
python3 ci/performance.py --native --rounds 11
cargo test --locked --release --test allocations summing_a_range -- --nocapture
```

Add `--baseline /path/to/0.19/target/release` to compare an older
compiler and runner. The [benchmark](../ci/performance.py) builds each
program with each compiler, warms it once, rotates execution order,
checks stdout and reports median process times including startup.
Compilation and profiling are excluded. One Linux x86-64 run gave these
results in milliseconds with 11 measured rounds.

| Workload | 0.19 TVM | 0.20 TVM | 0.20 native |
| --- | ---: | ---: | ---: |
| Two million counter and accumulation steps | 184.286 | 69.636 | 2.165 |
| One million calls to increment an integer | 121.859 | 85.833 | 1.611 |
| Sum of one million consecutive integers | 5.982 | 1.554 | 1.195 |

The last TVM case went from an 8,000,000-byte array to zero charged
buffer bytes. In the separate allocator test, ranges of 8 and 1,000,000
elements both took three allocations and 352 peak live heap bytes on
this host. The test measures execution on the VM thread after verification.
These small, fixed-input programs allow the native optimizer to simplify
loops. Startup can dominate their timings. Measure your own workload
before choosing a backend.
