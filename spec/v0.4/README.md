# Tara 0.4 and portable TBC 1.0

TBC is the distribution format for the scalar subset of the
[0.3 source language](../v0.3/README.md). Its version is independent of
the source language. A host needs only the standalone `tvm` executable
and the compiled artifact. No source path, native pointer, Rust struct
layout, platform word size or compiler-local ID is serialized.

## Running and inspecting programs

From the checkout, build both executables and try an example.

```sh
cargo build --release --locked
target/release/Tara build examples/functions_test.tara -o target/functions.tbc
target/release/Tara verify target/functions.tbc
target/release/Tara disassemble target/functions.tbc
target/release/tvm target/functions.tbc
```

Use `.exe` on Windows. Without `-o`, the compiler replaces the source
extension with `.tbc`. A successful build replaces an existing output
file. The compiler writes a new file in the destination directory before
renaming it. Failed compilation preserves a previous build.

`Tara run file.tara` runs verified instructions in memory. `Tara run file.tbc`
loads and runs an artifact. `Tara file.tara` remains the reference interpreter.
`Tara check` and `Tara ir` check the full source language. Use `Tara build`
to check portability. Errors exit 1. A trap identifies the zero-based
function, block and instruction in the disassembly. Source maps are deferred.

### Supported programs

Numbers, Booleans, nil, immutable UTF-8 strings, typed slots, nested control
flow, lazy logic, calls, direct recursion, specialized generic functions and
`show` work on TVM. Each specialized call has a statically resolved target.
Function aliases used only to call a known target require no runtime handle.
Nonlocal scalar access, passing or returning functions and treating a function
as a printable or comparable value require the interpreter. No external
imports, mutable heap references, native calls or implicit file access exist.

## Wire format

All multibyte fields are little-endian and packed without padding. Counts
are unsigned. A string is a u32 byte count followed by exactly that many
valid UTF-8 bytes. A vector uses a u16 count unless another width is given.
Indices start at zero. Slot 65535 is reserved as NONE. The two sections
are consecutive and must consume the whole file.

| Offset | Field |
| --- | --- |
| 0 | Four bytes 54 42 43 00 in hexadecimal |
| 4 | Major u16 = 1 |
| 6 | Minor u16 = 0 |
| 8 | Flags u16 = 0 |
| 10 | Entry function u16 = 0 |
| 12 | Constant section byte length u32, including its count |
| 16 | Function section byte length u32, including its count |
| 20 | Constant section, immediately followed by function section |

The loader rejects unknown versions, flags and tags. The constant section
is a vector of tagged literals. Kinds are single bytes.

| Kind | Payload |
| --- | --- |
| 0 Nil | Empty |
| 1 Int | Signed two's complement i64 |
| 2 Float | Finite IEEE 754 binary64 bits |
| 3 Bool | One byte, 0 or 1 |
| 4 Str | String |

The function section is a vector of records. Each contains, in order,

1. Name string, arity u16 and result kind.
2. Vector of slot kinds. The first arity slots receive parameters.
3. Vector of argument lists, each a vector of slot indices.
4. Vector of blocks, starting at block zero.

Each block contains a u16 parameter destination or NONE, a u32 instruction
count, that many seven-byte instructions, and one terminator. Each
instruction contains a u8 opcode and three u16 operands A, B, C.
Reserved operands must be zero. Reads happen before the destination write.

| Opcode | Meaning | A | B | C |
| --- | --- | --- | --- | --- |
| 0 | Const | destination | pool index | 0 |
| 1 | Move | destination | source | 0 |
| 2 | ToFloat | float destination | integer | 0 |
| 3, 4, 5 | NegI, NegF, Not | destination | source | 0 |
| 10–14 | AddI, SubI, MulI, DivI, RemI | int destination | int | int |
| 20–24 | AddF, SubF, MulF, DivF, RemF | float destination | float | float |
| 25 | Concat | string destination | string | string |
| 30, 31 | Eq, Ne | bool destination | any | any |
| 32–35 | LtI, LeI, GtI, GeI | bool destination | int | int |
| 36–39 | LtF, LeF, GtF, GeF | bool destination | float | float |
| 40 | Call | result slot | function | argument list |
| 41 | Show | argument list | 0 | 0 |

Integer operations check overflow. Integer division truncates toward zero.
Division and remainder by either signed zero trap. Mixed arithmetic and
ordering insert ToFloat, while equality preserves the distinction between
integer and float. Strings compare by content. Show writes the concatenated
values and one LF. Floats use Rust's binary64 display convention.

An edge contains a u16 target block and u16 argument slot or NONE. Transfer
copies the argument to the destination parameter if present. Terminators
have a one-byte tag and the following payloads.

| Tag | Payload |
| --- | --- |
| 0 Return | One u16 result slot, or NONE for nil |
| 1 Jump | One edge |
| 2 Branch | Boolean slot u16, true edge, false edge |

## Validation and limits

Only an immutable verified module can enter TVM. Verify all functions
before executing any instruction. The entry takes no arguments and returns
nil. Calls to the entry and jumps to block zero are invalid. Check each
operand, slot kind, constant, call, edge, block argument and return type.
Start with only the argument slots initialized. Intersect incoming
initialization sets at joins and revisit loops until stable. Reject
unreachable blocks and any read that lacks initialization on every path.

Files are limited to 16 MiB, 4,097 functions, 8,192 blocks per function,
and one million instructions, terminators and argument lists combined.
The verifier bounds its dataflow state at two million 64-bit words per
function and charges a separate work budget of 32 million units per module.

The default runtime limits are 4,096 frames including entry, 1,048,576
live slots, 100 million fuel units, 16 MiB output and 64 MiB cumulative
concatenated string bytes. Fuel charges one per instruction or terminator
plus one per callee slot or output argument. Use, for example,
`tvm file.tbc --frames 128 --fuel 1000000` to change the frame and fuel
budgets. Embedders can set every budget through `tara::Limits`.
Fuel does not measure wall time. Verification does not prove provenance or
integrity. A modified literal can still be valid code. These controls do
not constitute a security sandbox.

## Performance and portability checks

The compiler interns constants, reuses temporary slots after their last
use and coalesces redundant transfers within a block. Values live across
edges and values observed across mutations keep independent storage.
Frames use offsets into a contiguous slot stack. Calls use an iterative
dispatch loop and an explicit return stack.

Run `cargo test --locked --release` for interpreter comparisons, mutation
checks, limits and recursion. CI compiles the seven examples once on Linux,
then verifies SHA-256 of both the artifacts and program output on Windows
and macOS. The runtime jobs have no Tara source files.

### Initial release measurements

Local Linux x86-64, Rust 1.100.1, release profile at `da5f7af`. These are
fresh process wall times including startup, file loading and output capture.
The interpreter reads source. TVM reads precompiled bytecode and verifies it
on every run. TVM compilation time is excluded. The earlier TVM column uses
the same workloads compiled and run before slot coalescing at `4054267`.

| Program | Interpreter | Earlier TVM | Optimized TVM | TBC bytes |
| --- | ---: | ---: | ---: | ---: |
| Print 42 | 1.43 ms | 1.28 ms | 1.40 ms | 79 |
| Sum 0 through 999999 | 234.56 ms | 175.41 ms | 73.93 ms | 181 |
| Sum 250000 calls to square | 96.10 ms | 56.97 ms | 31.74 ms | 229 |

Rotate the three commands each round, discard one warmup round and compare
medians of 11 timed subprocess runs per program, or 31 for startup. Verify
stdout after each run. Median Linux child peak RSS from five separate
`wait4` measurements was 1,396 KiB vs 1,076 KiB for the loop and 1,424 KiB
vs 1,100 KiB for calls, comparing the interpreter with optimized TVM.
These small workloads do not predict performance for large programs.

The first workload is `show(42)`. The other two programs follow.

```tara
make sum = 0
for (make i = 0; i < 1000000; i = i + 1) {
    sum = sum + i
}
show(sum)
```

```tara
func int square(n:int) { return n*n }
make sum=0
for(make i=0;i<250000;i=i+1){sum=sum+square(i)}
show(sum)
```
