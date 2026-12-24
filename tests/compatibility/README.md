# TBC compatibility fixtures

These files were compiled on Linux x86-64 with Tara 0.20.0 at commit
`f515a0d`. Each filename gives the wire version and original example.
The source for `1.8-native.tbc` is `examples/native/demo.tara`. The other
sources are `examples/<name>.tara` at that commit.

Keep these bytes fixed when changing the compiler. Test changes to output
or bytecode against the original runner before updating any expectations.
The current runner verifies all fourteen formats and compares the output
of thirteen programs to the snapshots in `tests/expected`. The native
sample is inspected without loading adapters. Native linking and execution
have separate tests in `ci/native.py`.
