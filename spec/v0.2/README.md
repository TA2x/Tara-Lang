# Tara 0.2 development specification

The [0.1 grammar and rules](../v0.1/README.md) apply except as amended
below. These are source language revisions, independent of the CLI version.
The 0.1 output snapshots remain the compatibility target for migrated examples.

## Declaration and update

A declaration introduces a new binding. Replace repeated `make n = n + 1`
with `n = n + 1`. This applies inside blocks too, so an unmigrated loop
fails instead of silently shadowing its counter. Variables and functions
share one namespace. Same-function or script redeclarations of a visible
name are errors. A function starts a new declaration boundary. A `for`
header may independently bind its counter, evaluating its initializer in
the enclosing scope. Its counter expires on loop exit.

```tara
make n = 2
while (n > 0) {
    show(n)
    n = n - 1
}
```

## Lexical resolution

After parsing, resolve all names in source order before any side effects.
This includes unused functions and short-circuited operands. Declare names
before use. A variable becomes visible after its initializer. A function
becomes visible immediately before its body, allowing direct recursion.
Forward references and mutual recursion through later declarations are
errors in this single-file revision. A later local declaration cannot
change which binding an earlier nested function reads.

A block creates a scope for each entry. A loop header adds a scope around
the condition, body and update. A function's parameter bindings and its
outermost body share one scope. Calls follow lexical parents by slot index.
Assignment through a lexical parent updates the original slot. This does
not extend the lifetime of a nested function's defining scope.

## Boolean conditions

An evaluated condition in `if`, `while` or `for` must have type `bool`.
The same applies to `!` and each evaluated operand of `and`, `or`, `&&`
and `||`. Use `n != 0` for integers and `f != 0.0` for floats. A missing
`for` condition still means true. Logical operators still skip unnecessary
right operands. Name resolution always visits both sides.
