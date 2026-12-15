# Tara 0.3 development rules

These amendments to [0.2](../v0.2/README.md) apply to both normal execution
and `Tara check file.tara`. Parsing, resolution and type checking finish
before any program output. Arithmetic traps and expired captures still
require execution.

- A local keeps the exact type of its initializer. Assignment yields that
  same type. No implicit numeric conversion occurs at call or assignment
  boundaries. Arithmetic promotion and type-sensitive equality are unchanged.
- A function value carries the identity of its definition. Aliases retain
  the same signature. A different function cannot replace it by assignment.
- An unannotated parameter is specialized per argument type tuple. Check
  generic definitions for unconditional errors, then recheck each concrete
  use. For example, `func twice(x){return x+x}` works on integers and strings.
  A call with a Boolean is invalid. Specialization has a per-program limit
  of 4096 instances, including definition checks.
- Returns must agree. A path reaching the end returns nil. Both branches of
  an if must terminate to rule out fallthrough. A loop may execute zero times
  unless its condition is literal true or omitted. There is no break statement.
  Recursive functions need an explicit result or a preceding base return
  that establishes the result. Prefer an explicit result for recursion.
- Both sides of logical operators must type-check as bool, including skipped
  operands. Evaluation still short-circuits. For example, replace
  `true or 1/0` with `true or 1/0 == 0` to test a skipped division.

E4001 reports incompatible types or return paths. E4002 reports invalid
call targets or arity. E4004 indicates an ambiguous recursive result.
E4005 reports a specialization or nesting limit.

## Checked control flow

`Tara check file.tara` also builds typed basic blocks and runs the internal
IR validator. Each concrete function instance has a signature, lexical
storage and single-assignment temporary registers. Nested functions keep
references to lexical slots. Branches carry values into block parameters
to implement lazy logical operators. Back edges run the loop condition
again, after any for-loop update. A return ends its block immediately.

The verifier checks target existence, reachability, register definitions
and dominance, edge argument types, operators, calls, stores and returns.
E5001 reports an internal compiler inconsistency. This verifier checks the
compiler's own IR. It is not a loader for external bytecode. Normal
execution shares the static checker, then runs the AST interpreter without
allocating IR blocks.

## Reading a dump

Run `cargo run --locked -- ir examples/functions_test.tara` to print the
verified module without executing it. The text format may evolve. IDs
are deterministic for an input but can have gaps from generic templates.

| Notation | Meaning |
| --- | --- |
| `fn#3` | A function definition and its captured environment |
| `@7` | A concrete instance with a particular parameter and return signature |
| `s2.0` | First lexical slot in scope 2 |
| `r4: int` | A temporary defined once in this function |
| `branch r0, bb1, bb2(r0)` | On true enter block 1. On false pass r0 to block 2. |
| `call @7 via r3(r4)` | Invoke instance 7 with the environment from r3 and argument r4 |

For `func int square(n:int){return n*n}`, inspect the checked signed multiply.
The same body can be inspected even if the file never calls square.

```text
func @1 square(s1.0: int) -> int  # fn#0
bb0:
    r0: int = load s1.0
    r1: int = load s1.0
    r2: int = mul.checked.i64 r0, r1
    return r2
end
```
