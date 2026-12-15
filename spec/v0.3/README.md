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
