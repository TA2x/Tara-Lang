[Guide](README.md) / Portable bytecode · [Commands](tools.md)

# Tara bytecode reference

Tara compiles an entry file and its imports into a portable binary with the extension
`.tbc`. The standalone virtual machine (`tvm`) checks the file before
execution. The file contains no host pointers, native memory offsets or source
paths. The bytecode version is independent of the language version.

[Inspection](deployment.md) reads the declared version and calculates the
minimum independently. Neither permissions nor runtime budgets are embedded
in the file. `Tara build app.tara --target-tbc 1.12` rejects features that
require a newer reader. [Compatibility tests](../tests/compatibility) use
fixed files from the 0.20 compiler.

Tara 0.21 writes the lowest required version. The original scalar operations
use TBC 1.0, text and `int64` arrays use [TBC 1.1](#tbc-11-extension), and fixed-width
numbers, casts and characters use [TBC 1.2](#tbc-12-extension). Other array types
require [TBC 1.3](#tbc-13-extension). Structs require [TBC 1.4](#tbc-14-extension). Classes and weak references use [TBC 1.5](#tbc-15-extension). Inheritance, abstract types and dispatch use [TBC 1.6](#tbc-16-extension).
Payload enums use [TBC 1.7](#tbc-17-extension).
Native calls require [TBC 1.8](#tbc-18-extension). Standard services and
array algorithms require [TBC 1.9](#tbc-19-extension). Environments with
strong object fields use [TBC 1.10](#tbc-110-extension). Tasks and timers
use [TBC 1.11](#tbc-111-extension). Json, network and database services
require [TBC 1.12](#tbc-112-extension). Fused range sums use
[TBC 1.13](#tbc-113-extension).
See [execution modes](tools.md#choose-an-execution-mode)
for supported programs and [the disassembly example](tools.md#read-the-intermediate-representation)
to follow a program from source to instructions.

[Explicit generics](generics.md) use the same wire format. A reachable
specialization has concrete parameter, result and slot kinds. Calls use
the selected function index. Type parameters and bounds require no runtime
type arguments. The body can still use ordinary dispatch through a trait.

## Linking local modules

[Local imports](modules.md) and [installed packages](packages.md) use the same instructions and header fields. Package metadata stays in the compiler.
The compiler assigns each file a stable ID in dependency order. Qualified
debug names such as `m0::step` contain no filesystem paths. Aliases resolve
to the same declaration. The VM receives direct call indices or existing
dispatch tables. Module constants use the regular constant pool.

After verification, the linker for multi-file or native projects walks calls from entry function
zero, including spawned calls, struct method calls and every target of a reachable
dispatch table. It removes unreachable functions, unused tables and
their unused constants, preserves declaration order, rewrites indices
and verifies the compacted module again. Shape, hierarchy and variant
layouts keep their IDs, including unused layouts. The IR command shows
the program before this step. Use `disassemble` to inspect the final file.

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
| 6 | Minor u16 from 0 through 11 |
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
| 30, 31 | Eq, Ne | bool destination | scalar | scalar |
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

## TBC 1.1 extension

TBC 1.1 uses the [same layout](#wire-format) with minor version 1.
The decoder rejects collection tags in 1.0. Constants
and block parameters remain scalar. New slot tags are Array 5, Text 6,
Slice 7, TextSlice 8 and MutSlice 9. Only owners may cross calls or returns
among these five kinds.

Each instruction has a tag and three u16 operands. For tags 44–52, A is
the result slot, B indexes the argument list and C must be zero. The
[collection operations table](reference.md#collection-operations) defines arity and types.
Mutators require a nil result slot. All reads require an available value.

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

The Move instruction copies scalars only. Call consumes owner arguments
in order. Return extracts the result before releasing the frame. Drop
clears moved slots harmlessly on conditional paths. Normal scope exits
release locals in reverse declaration order. Early returns truncate the
frame and traps release the entire execution stack. Views use frame-relative
owner slots and two u32 bounds, with a single defining instruction per
view slot. Resizing the stack preserves these indices.

## TBC 1.2 extension

The following tags are valid for constants, slots and return types.
Each constant uses its exact payload width in little-endian order.

| Tags in order | Payload |
| --- | --- |
| 10–13 | Signed 8, 16, 32 and 128-bit integers, two's complement |
| 14–18 | Unsigned 8, 16, 32, 64 and 128-bit integers |
| 19 | Finite IEEE 754 binary32 |
| 20 | Unicode scalar as u32. Surrogates and values above U+10FFFF are invalid |

Signed 64-bit integers and binary64 keep tags 1 and 2. The verifier checks
every source and destination type. Files declaring older versions cannot
contain new tags or opcodes. The following instructions write A.

| Tags in order | Operation |
| --- | --- |
| 53 Cast | Convert numeric B to A's numeric type. C is zero |
| 54 NegN | Negate a signed integer or binary32, using matching extended types for A and B. C is zero |
| 55–59 AddN, SubN, MulN, DivN, RemN | A, B and C share one numeric type from tags 10–19 |
| 60–63 LtN, LeN, GtN, GeN | B and C share one numeric type from tags 10–19. A is Boolean |

Eq and Ne still operate on scalar values. See [checked conversions](values.md#checked-conversions)
for arithmetic and conversion behavior.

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

## TBC 1.3 extension

Minor version 3 adds one-byte slot and result tags. Each row lists
the owner, shared slice and mutable slice tags in order. The original
`int64` row remains valid from 1.1 onward.

| Element | Owner | Shared | Mutable |
| --- | --- | --- | --- |
| `int64` | 5 | 7 | 9 |
| `int8` | 21 | 22 | 23 |
| `int16` | 24 | 25 | 26 |
| `int32` | 27 | 28 | 29 |
| `int128` | 30 | 31 | 32 |
| `uint8` | 33 | 34 | 35 |
| `uint16` | 36 | 37 | 38 |
| `uint32` | 39 | 40 | 41 |
| `uint64` | 42 | 43 | 44 |
| `uint128` | 45 | 46 | 47 |
| `float32` | 48 | 49 | 50 |
| `float64` | 51 | 52 | 53 |
| `bool` | 54 | 55 | 56 |
| `char` | 57 | 58 | 59 |

The instruction layout is unchanged. NewArray takes its element type
from the result slot, including for an empty argument list. All initial
values and writes must match it. Get produces the same type. Borrow and
BorrowMut preserve the element type, and CopyBuffer turns any such
view into its corresponding owner. Bounds count elements and are checked
before conversion to byte offsets. The verifier rejects mismatched slot
types, view escapes and headers below the required minor version.

The bytecode contains no raw array constants. The VM stores each
[element at its width](collections.md#memory-per-element) with the type
on the buffer. A Boolean takes one byte and a character takes four bytes.

## TBC 1.4 extension

Between the constants and function count, encode a u16 layout count.
Each layout is a u16 field count followed by field kinds in declaration
order. Exclude nil, borrowed views and nested records. Function results
and slots can use kind 60 (copyable record) or 61 (resource) followed
by a u16 zero-based layout index. Kind 61 is required exactly when at least
one field owns a buffer. The verifier checks every reference to a layout.

| Tag | Operation | Operands |
| --- | --- | --- |
| 64 | Construct | A receives the struct, B indexes the argument list, C is zero |
| 65 | Field | A receives field C of B |
| 66 | Update | Field B of A receives C |
| 67 | Invoke | A receives the result of function B, list C starts with the receiver |

Field numbers start at zero. Construct and Update take ownership of
buffer inputs. Extracting an owned field consumes the whole resource.
CopyBuffer, Len, Get, Set and Push can operate directly on a buffer
field of their first argument. For these instructions C is zero for a
plain buffer or view, or one plus the field number for a struct. The
verifier checks field bounds, ownership and the selected buffer type.
Borrow and BorrowMut still require C to be zero.

Invoke transfers the receiver to slot zero and restores it on return.
Every return path must preserve that slot. Copyable records share storage
until mutation. Construction and copying on write charge the buffer budget
for the number of fields times the host size of a VM value. The charge
excludes allocator overhead. Owned records move without copying buffers.

Plain enum identity and match coverage are checked by the compiler. Variant
names use pooled immutable strings. A match uses existing equality and
branch instructions, evaluating the subject once and taking the final arm
unconditionally. Neither feature by itself requires a new wire tag.

## TBC 1.5 extension

Add kind 62 for an object and 63 for a weak reference. Both carry a
u16 layout index. A layout can now contain weak references to valid
layouts. Strong object fields, nested records, nil and views remain
invalid. The compiler checks member visibility before emission.

A class constructor is a function. Its field slots start uninitialized.
The verifier intersects initialized slots at control-flow joins. Only
after all fields are available can Construct publish the object. The VM
charges the buffer budget for two reference counters and one mutable
cell per field. Copying a handle increments the strong count. Eq and Ne
compare identity between handles of the same class. A method uses Call
with the handle as its first argument. Invoke remains specific to structs.

Field and Update read and write through the handle. Extracting a buffer
by value through a shared handle is invalid. In-place buffer operations
and CopyBuffer use the field operand from TBC 1.4. Drop releases a
reference. Frames also release their slots on return or error.

For each instruction below, A receives the result, B indexes a list with
one source slot and C must be zero.

| Tag | Instruction | Input and result |
| --- | --- | --- |
| 68 | Downgrade | Object to weak reference of the same layout |
| 69 | Alive | Weak reference to Boolean |
| 70 | Upgrade | Weak reference to a strong handle of the same layout, trapping on expiry |

All three operations take constant time. When the last strong handle
goes away the VM drops all fields, including buffers. The allocation for
the reference counts and field cells stays reserved while weak references
exist. No serialized object can appear in the constant pool.

## TBC 1.6 extension

Insert the following after the layout section and before the function
count. All indexes and counts below are u16. Kinds use the existing
variable-length encoding.

1. For each layout, in layout order, write a u8 abstract flag (0 or 1),
   a supertype count, and that many layout indexes. Include indirect
   supertypes. A trait is an abstract layout with no fields.
2. Write the dispatch table count. For each table write the parameter
   count, the parameter kinds starting with an object receiver, the
   result kind, the target count, then pairs of concrete layout index
   and function index in increasing layout order.

Supertypes must be strictly increasing, refer to earlier layouts and
include their own supertypes. Each parent field sequence must be an exact
prefix of the child's. The verifier permits at most 64 supertypes per
layout. The source compiler has a lower limit of 32. Construct cannot
create an abstract object. An object may flow into a slot of a supertype
while keeping its concrete layout index. Identity comparisons also accept
related object types.

Instruction **71 Dispatch** uses A for the result, B for a dispatch table
index and C for the argument list starting with the receiver. Verify the
call against the table signature. Each concrete receiver assignable to
the declared receiver must have exactly one target, with no extras.
A target must be a non-entry function accepting that concrete receiver,
with the same arity, remaining parameter kinds and result. The verifier
charges its work budget for hierarchy and table validation.

TVM looks up the concrete layout by binary search in the shared table,
then uses the normal call frame. Lookup takes O(log n) time for n targets
and no heap allocation. A single compatible implementation can use Call
directly. See the [measurement guide](inheritance.md#measure-the-cost).

## TBC 1.7 extension

[Payload enums, Option and Result](results.md) add a table after the
dispatch tables and before the function count. A `u16` layout count is
followed by that many layouts. Each has a `u16` variant count (1 to
1,024), then one kind per variant in declaration order. `Nil` marks
an empty case. Tags and layout IDs start at zero. `Some` and `Ok` have
tag 0, `None` and `Err` tag 1.

Kind 64 (`Sum`) and kind 65 (`OwnedSum`) each carry a `u16` layout ID.
The verifier requires `OwnedSum` exactly when at least one variant
owns its payload. It rejects invalid IDs, views, nested sums, mismatched
ownership and tagged constants. Plain enums keep their string representation.

| Code | Instruction | A | B | C |
| --- | --- | --- | --- | --- |
| 72 | `Pack` | Tagged destination | Payload slot or 65535 for an empty case | Tag |
| 73 | `IsCase` | Boolean destination | Tagged source | Tag |
| 74 | `Unpack` | Payload destination | Tagged source | Tag |

`Pack` checks the source kind and transfers any owned payload. `IsCase`
reads only the tag. `Unpack` requires a nonempty case and a compatible
destination. The VM traps on a different active tag, including in a
structurally valid file. Unpacking an owned sum consumes its source.
The `throws` signature uses the same result layout. `return` and
`throw` pack successes and failures. A local `try … catch` uses the
same control flow as `match`. The compiler lowers `try` in an expression
and `?` to a tag test and an early return. It forwards
the original failure when the return layout matches.

The tag and scalar payload fit in one VM slot. Fixed-width values
recover their kind from verified metadata. Strings share an immutable
handle. Owned buffers transfer their existing allocation. Structs,
objects and weak handles use a reference-counted wrapper charged to
the buffer budget.

## TBC 1.8 extension

A linked [native declaration](native.md) uses one new instruction and
the existing function, constant and sum tables. The artifact contains
no native paths, permissions, hashes or library bytes.

| Code | Instruction | A | B | C |
| --- | --- | --- | --- | --- |
| 75 | `Native` | Result slot | Package string constant index | Function string constant index |

The verifier requires an ordinary function other than entry, with no
method invocations targeting it. Its only block has no parameter, one
`Native` instruction and `Return A`. The function has no argument lists.
For arity N from 0 through 16, slots 0 through N−1 hold ABI v1 inputs.
Slot A equals N and is the only additional slot. Its kind matches the
declared return, either an ABI scalar, `Nil` or a `Sum` with exactly
`[success, Str]`. Success may also be `Nil`. Both constants must be
ASCII identifiers of 1 to 128 bytes. All accesses use verified indices.

Ordinary `Call` instructions supply arguments. Before execution, TVM
resolves each wrapper once against explicitly trusted packages. Calls
use an indexed function pointer, a fixed array of at most 16 arguments
and one reusable 4 KiB text area per native-enabled execution. Numeric
returns and borrowed inputs need no per-call heap allocation. A checked
error becomes tag 1, success tag 0. TVM charges native output strings
to the string budget. Fuel charges dispatch and frame work. Time and
memory within native code are outside TVM budgets.

## TBC 1.9 extension

[Standard modules](standard.md) use ordinary calls and a closed set of
TVM services. The header and tables are unchanged. Numeric tags are
fixed independently of native packages and never name a library path.

| Tag | Instruction | A | B | C |
| --- | --- | --- | --- | --- |
| 76 | `Service` | Result slot | Service ID | Zero |
| 77 | `Range` | Owned int array | List of one or two int slots | Zero |
| 78 | `ArraySum` | Numeric element kind | List with one array or view | Field selector |
| 79 | `Contains` | Boolean destination | List with source and matching element | Field selector |
| 80 | `Reverse` | Nil destination | List with writable array or view | Field selector |
| 81 | `Sort` | Nil destination | List with writable array or view | Field selector |

A service wrapper follows the single-block shape of a native wrapper.
The verifier checks the exact parameter order, result and error layout
against the [shared service table](../src/standard.rs). Unknown IDs trap
at verification. Service IDs are independent of the 0.15.1 source rename.
For example, `IO.Input` is a Tara function that calls services 20 and 21.

| IDs | Module | Operations in ID order |
| --- | --- | --- |
| 1–6 | `Math` | `_sqrt`, `_pow`, `Floor`, `Ceil`, `Round`, `Abs` |
| 10–19 | `Strings` | `Trim`, `Upper`, `Lower`, `ByteCount`, `Length`, `Contains`, `StartsWith`, `EndsWith`, `ParseInt`, `FromInt` |
| 20–21 | `IO` | `Write`, `ReadLine` |
| 30–33 | `File` | `Read`, `Write`, `Append`, `Exists` |
| 40 | `Testing` | `Expect` |

The public `Math.Sqrt` and `Math.Pow` wrappers convert numeric arguments
before calling their private services. Checked failures use the TBC 1.7
`[success, Str]` layout. The CLI enables host input and files. Embedding
functions keep them disabled. String processing and file I/O charge
fuel for the bytes they process as well as the relevant output budgets.

The array instructions follow the existing argument list, field selector
and exclusive access rules. `Range` allocates one contiguous payload and
charges 8 bytes per element. Search, sum and reversal charge one fuel
unit per input element. Sort charges n × (1 + floor(log₂(max(n, 2)))).
All four work without allocating another array. Packed elements retain
their widths. Integer addition checks overflow at each step.

## TBC 1.10 extension

An object field can refer to an earlier object shape. Every subtype of
that field must also precede the containing shape. The verifier rejects
cycles and limits the longest chain to 64 strong edges. The section layout
and opcode numbers are unchanged. Older versions cannot declare strong
object fields. User-defined class fields still follow the [language rules](classes.md).

A capturing function receives a hidden final argument for its environment.
A single shared binding can travel as one object handle. Several bindings
share an environment built with `Construct`. Reading and writing captured
scalars uses `Field` and `Update`. TVM copies handles on assignment and
releases them on drop or frame exit. The compiler specializes the function
identity at each call site. A stateless callback needs no heap environment.

## TBC 1.11 extension

[Concurrent tasks](tasks.md) add four instructions. Each uses the same
seven-byte layout. All reserved operands must be zero.

| Opcode | A | B | C |
| --- | --- | --- | --- |
| 82 Spawn | Task destination | Function index | Argument list |
| 83 Await | Result destination | Task slot to consume | 0 |
| 84 Yield | Nil destination | 0 | 0 |
| 85 Sleep | Nil destination | Int milliseconds slot | 0 |

Task kind 66 carries a u16 describing the result. Values 0 through 59
denote the corresponding simple kind, excluding views. Values `0x8000`
through `0xbfff` select a copyable sum and `0xc000` through `0xffff` an
owned sum. The low 14 bits index the sum table. Other encodings are
invalid. A task cannot appear in a constant, shape field or sum payload.

`Spawn` uses direct call argument checks and consumes owners. The verifier
also rejects views, task handles, shape references and sums containing
shape references at that boundary. The handle is move-only. `Await`
invalidates its source and requires the declared result kind at A.
Control-flow joins use the same initialization checks as other owners.

TVM queues runnable stacks in FIFO order. An unfinished await parks one
stack until its producer returns. The scheduler polls for a switch at
block and call boundaries after 256 fuel units. `Yield` and `Sleep` can
also switch in the middle of a block. Timers use monotonic deadlines.
A positive sleep requires CLI host access, costs 1,000 fuel units per
requested millisecond and accepts at most 60,000 milliseconds. Zero
yields. Sleeping and suspended stacks still count toward both the frame
and slot limits. All tasks share one fuel and output budget.

TVM reuses one small stack and completion cell when available.
`cargo test --release --locked --test allocations tasks_ -- --nocapture`
compares one round trip of a 1,024-element integer array with 10,000
sequential round trips. On Linux x86-64 both runs took seven allocations
and 9,396 peak live heap bytes during execution, including one array payload.
Concurrent live tasks each require their own stack.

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
bytes from string concatenation, standard and native string results and native errors. Fuel charges one per instruction or terminator
plus one per callee slot, output argument or collection argument. Use, for example,
`tvm file.tbc --frames 128 --fuel 1000000` to change the frame and fuel
budgets. Embedders can set every budget through `tara::Limits`.
Fuel does not measure wall time. Verification does not prove provenance or
integrity. A modified literal can still be valid code. These controls do
not constitute a security sandbox.

An owner uses a boxed descriptor plus contiguous storage. Empty buffers
still have a descriptor. The VM budgets 64 MiB of cumulative payload
created, appended or explicitly copied per execution by default. Embedders
can set `Limits::buffer_bytes`. Remaining capacity, descriptor overhead,
allocator metadata and transient reallocation costs are outside this count.

## Reproducing the checks

`cargo test --locked --test allocations` counts allocator calls during
execution. It compares a 1,024-element array with the same array plus 2,000
moves and 1,000 views. Both allocate one payload and have equal total
allocation counts. Explicit copy adds a second payload. Separate compiled
fixtures count 8 KiB text allocations and releases through loops, branches,
early returns and nested traps. An additional test measures peak live payload
bytes for 50,003 elements at widths 1, 2, 4, 8 and 16. It checks that
the original and one explicit clone account for two buffers, both freed
on exit. The allocator adapter is confined to the test binary.

`cargo test --locked --test bytecode` exercises invalid programs in all
five compiler modes, deterministic artifacts, runtime bounds traps and
single-bit mutations of scalar and collection files. The portable workflow
runs the Linux-built artifacts on source-free Windows and macOS hosts.

## TBC 1.12 extension

Kind tag 67 is an immutable `Json` document with no trailing operand.
It is valid in slots, fields, sum payloads and task results. It cannot
appear in the constant pool. Task descriptor 67 carries a document.
A task may also transfer a sum containing a flat value record whose
fields can each cross the task boundary. This permits `HTTP.Response`
inside a checked result. References to objects and borrowed views remain
invalid at that boundary.

The existing `Service` opcode uses the following additional IDs. See
[the shared table](../src/standard.rs) for exact signatures. Every
throwing wrapper returns a sum of its result and a string error.

| IDs | Module | Operations |
| --- | --- | --- |
| 50–64, 71 | JSON | Parsing, encoding, conversion, array access, construction and null |
| 65–70 | Dict | New, Get, Set, Has, Remove, Keys |
| 80–86 | TCP | Listen, Connect, Accept, Address, ReadLine, Write, Close |
| 90–95 | UDP | Bind, Address, Send, Receive, Close, ReceiveFrom |
| 100–106 | HTTP | Client requests, server handles, request input and response output |
| 110–113 | SQLite | Open, Close, ExecuteWith, QueryWith |

TVM charges document storage against the buffer budget. A document node
costs an estimated 64 bytes plus string bytes and 64 bytes per object key
plus the key length. Host calls charge 1,000 fuel units plus string
argument lengths. TVM suspends the stack and submits owned inputs to
a worker. The TVM thread validates the completion against resource
budgets and packs the result. Stack and slot limits continue to apply.
See [execution limits](network.md#execution-and-limits).

## TBC 1.13 extension

Opcode 86, `SumRange`, writes an `Int` to slot A. B indexes an argument
list containing one or two initialized `Int` slots. C must be zero. One
argument means `[0, stop)`. Two arguments mean `[start, stop)`. A start
greater than or equal to the stop produces zero. No collection, loan or
new type enters the bytecode.

For nonempty ranges, let `T(n) = n × (n − 1) / 2` using signed 128-bit
intermediates. The mathematical result is `T(stop) − T(start)`. When the
range crosses zero, check that `−T(start)` also fits a signed 64-bit
integer. The most negative prefix occurs there. This preserves the first
overflow trap of a left-to-right sum even if later values would cancel it.

Execution charges one instruction and the argument count, with zero
element storage. The named-range optimization can leave conditional
`Drop` instructions in place to preserve ownership checks and diagnostic
positions. Retained arrays use the original `Range` and `ArraySum`.
The [profiler](performance.md) reads verified instructions without
changing the stored program or its version.
