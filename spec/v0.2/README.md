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
