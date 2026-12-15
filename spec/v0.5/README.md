# Tara 0.5 · Ownership, collections and TBC 1.1

Run the [complete example](collections.tara) from the repository root.

```sh
cargo build --locked --release
target/release/Tara check spec/v0.5/collections.tara
target/release/Tara ir spec/v0.5/collections.tara
target/release/Tara build spec/v0.5/collections.tara -o target/collections.tbc
target/release/Tara disassemble target/collections.tbc
target/release/tvm target/collections.tbc
```

## When does a value move?

```tara
make data = array(10, 20, 30)
make front = view(data, 0, 2)
show(front)                 # [10, 20]
push(data, 40)              # safe after the last read of front
make saved = clone(data)    # independent storage
make result = move(data)    # transfers storage
set(result, 0, 99)
show(saved)                 # [10, 20, 30, 40]
show(result)                # [99, 20, 30, 40]
```

`array` creates an owned vector of signed 64-bit integers. `text` creates
owned, growable UTF-8 text from an immutable `String`. Literals and string
concatenation retain their 0.4 behavior. Local collection types are inferred.
Use unannotated parameters and inferred returns for collection functions.
A lexical binding takes priority over a built-in name.

An owner transfers on initialization, assignment, function argument passing
and return. Writing `make result = data` has the same effect as the explicit
move above. Reinitialize a moved binding with the same type before reading
it again. Assignment to an owner evaluates to `nil`. The old buffer is
released on replacement. `show` borrows a named owner through the last
argument. For example, `show(data, push(data, 5))` would change a value
still being printed and fails verification. Collection equality and
arithmetic are unsupported.

## Views and costs

Use a named collection as the first argument to all operations below
except constructors. Ranges are zero-based and half-open. Omitting both
bounds borrows the whole buffer. Text positions count UTF-8 bytes. Both
ends must be character boundaries. Negative indices, reversed ranges,
out-of-range access and split characters trap at runtime. An empty range
at the end is valid.

| Operation | Result or effect | Work and storage |
| --- | --- | --- |
| `array(1, 2)`, `array()` | Array | O(n) to store n integers, 8n payload bytes |
| `text("π")` | Text | O(n) to copy n UTF-8 bytes |
| `move(a)`, owner argument or return | Transfer the owner | O(1), zero element copies |
| `view(a, lo, hi)` | Shared Slice or TextSlice | O(1), inline descriptor, no heap allocation |
| `view_mut(a, lo, hi)` | Exclusive MutSlice over an Array | O(1), inline descriptor, no heap allocation |
| `clone(a)` | Independent Array or Text from an owner or view | O(n) time and new storage for just the selected range |
| `len(a)` | Integer count of elements or text bytes | O(1), no allocation |
| `get(a, i)` | Integer from array or array slice | O(1), checked, no allocation |
| `set(a, i, n)` | Write integer through Array or MutSlice, yield nil | O(1), checked, no allocation |
| `push(a, n)` | Append an integer to Array, yield nil | Amortized O(1), O(n) on growth |
| `push(t, "π")` | Append immutable string to Text, yield nil | Amortized O(k) for k bytes, O(n + k) on growth |
| `show(a)` | Print text or a bracketed integer list | O(output bytes), reusable line buffer |
| Scope exit or replacement | Free initialized buffer | O(1) for these element types |

An owner uses a boxed descriptor plus contiguous storage. Empty buffers
still have a descriptor. The VM budgets 64 MiB of cumulative payload
created, appended or explicitly copied per execution by default. Embedders
can set `Limits::buffer_bytes`. Remaining capacity, descriptor overhead,
allocator metadata and transient reallocation costs are outside this count.
The existing string, slot, output and instruction budgets still apply.

## Checking loans

Shared views can coexist. Exclusive access covers the whole owner,
including disjoint ranges. A view is tied to one local owner in its frame.
It cannot be copied, rebound, passed to a function or returned. Use
`clone(viewName)` for data that needs to escape. A mutable slice can
change elements. Only the owner can grow the buffer.

The compiler emits typed place accesses, moves, operations and cleanup.
After assigning slots, it runs the same verifier used by the standalone
loader. A bit per slot records whether a value is available. A move clears
the source bit. Writes, moves and drops clear all views of the owner.
Reading the owner clears exclusive views. Creating a shared view counts
as a read and creating an exclusive view counts as a write. A subsequent
use checks the bit, so mutation after the last use is legal. Joins keep
only bits present on every incoming path. Loop back edges are rechecked
until stable. The verifier charges work for scanning conflicting loans.

The compiler checks concrete functions and instantiated generic bodies.
`check`, `ir`, `build`, `run` and direct execution all check ownership
before printing or publishing an artifact. E4100 reports invalid operands,
E4101 reports prohibited view transfers and E4102 locates failed flow
checks. Source containing collection operations uses TVM even without
a subcommand. The [0.4 restrictions](../v0.4/README.md#supported-programs)
on captures and higher-order functions apply to the whole program.

## TBC 1.1 extension

Keep the [1.0 layout](../v0.4/README.md#wire-format) and use minor version
1 for the extensions here. The encoder still emits 1.0 for scalar modules.
The decoder accepts 1.0 and 1.1 and rejects extension tags in 1.0. Constants
and block parameters remain scalar. New slot tags are Array 5, Text 6,
Slice 7, TextSlice 8 and MutSlice 9. Only owners may cross calls or returns
among these five kinds.

Each instruction has a tag and three u16 operands. For tags 44–52, A is
the result slot, B indexes the argument list and C must be zero. The
source operation table defines arity and types. Mutators require a nil
result slot. All reads require an available value.

| Tag | Instruction | Operands or source operation |
| --- | --- | --- |
| 42 | Take | A receives owner B, C is zero |
| 43 | Drop | Clear owner A if present, B and C are zero |
| 44 | NewArray | array |
| 45 | NewText | text |
| 46 | CopyBuffer | clone |
| 47 | Len | len |
| 48 | Get | get |
| 49 | Set | set |
| 50 | Push | push |
| 51 | Borrow | view |
| 52 | BorrowMut | view_mut |

The old Move instruction copies scalars only. Call consumes owner arguments
in order. Return extracts the result before releasing the frame. Drop
clears moved slots harmlessly on conditional paths. Normal scope exits
release locals in reverse declaration order. Early returns truncate the
frame and traps release the entire execution stack. Views use frame-relative
owner slots and two u32 bounds, with a single defining instruction per
view slot. Resizing the stack preserves these indices.

## Reproducing the checks

`cargo test --locked --test allocations` counts allocator calls during
execution. It compares a 1,024-element array with the same array plus 2,000
moves and 1,000 views. Both allocate one payload and have equal total
allocation counts. Explicit copy adds a second payload. Separate compiled
fixtures count 8 KiB text allocations and releases through loops, branches,
early returns and nested traps. The adapter is confined to the test binary.

`cargo test --locked --test bytecode` exercises invalid programs in all
five compiler modes, deterministic artifacts, runtime bounds traps and
single-bit mutations of scalar and collection files. The portable workflow
runs the Linux-built example on source-free Windows and macOS hosts.
