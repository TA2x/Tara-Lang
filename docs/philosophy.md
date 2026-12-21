# What Tara should feel like

**Make common operations simple, make advanced operations possible, and make expensive operations predictable.**

Tara aims for Python's ease of use, Rust's speed and memory efficiency, and
Java's portability through the Tara Virtual Machine (TVM). These are design
goals. We measure performance on real programs before making claims.
The [language reference](reference.md) and [package guide](packages.md)
cover what works today. The [roadmap](roadmap.md) tracks future features
such as JSON support.

## Decisions for language and library authors

- Start with one UTF-8 file. A first program needs no project generator,
  manifest, virtual environment or package server.
- Infer ordinary types. Let programmers choose `int32` or `Array<byte>`
  when a data layout matters. Keep the same syntax for small scripts and
  large applications.
- Support procedural, object-oriented, functional and generic code.
  Choose a struct for an independent value and a class for shared identity.
  Keep `public func damage(amount: int32): void` consistent with free functions.
- Make allocation, copying, sharing, borrowing and cleanup explainable.
  Prefer borrowing buffers to silently copying them. Keep an explicit
  `clone` for an independent buffer. Avoid a mandatory tracing collector.
- Treat memory and speed as part of every milestone. Measure peak live
  bytes and allocations alongside release timings on equivalent programs.
  Prefer a compiler or runtime optimization that keeps the ordinary call
  simple. For example, [a trait call](inheritance.md#measure-the-cost)
  can use a direct call without asking the programmer to change the code.
- Give errors a source location and a concrete fix. Make ordinary error
  handling readable while preserving explicit typed results.
- Keep the portable path available. Document when a package needs native
  code and which systems it supports.

Before adding syntax, try writing the smallest useful example and the version
that needs precise control. Can a beginner read the first? Can an experienced
developer predict the lifetime and cost of the second?

## Imports should look familiar

[Local project files](modules.md) and [standard modules](standard.md) use
these four forms. [Installed packages](packages.md) use the same forms. No mandatory `std.` prefix. A dotted path follows a module
hierarchy. For example, `utils.graphics` can refer to `utils/graphics.tara`.

```text
import math
from math import sqrt, pi
import utils.graphics as graphics
from player import Player as Character

try sqrt(144) as root { show(root) } catch message { show(message) }
make player = Character(100)
graphics.draw(player)
```

Start with small, ordinary calls such as `file.read("notes.txt")` and
`json.read("settings.json")`. Provide streaming and buffer-oriented APIs for
large inputs. [Checked errors](results.md) keep the successful path
simple. A caller can handle an error with `catch` or use `try` in an
expression to pass it on. This example uses the built-in file library.

```text
import file

try file.read("notes.txt") as notes {
    show(notes)
} catch message {
    show(message)
}
```

Imports should never install dependencies or execute an installer.

## Package management without a dedicated server

The [Tara CLI](packages.md) installs libraries from local directories and
public GitHub repositories. The first external install creates `tara.toml` and
`tara.lock` automatically. Commit both files for reproducible builds.
Resolve dependencies per project and share a local cache of immutable
downloads. A cache entry alone never makes a package visible to a project.

```text
Tara install ./my_library
Tara install owner/library
Tara install owner/library@1.2.0
Tara install
Tara list
Tara update library
Tara uninstall library
```

Record the source, resolved commit and integrity digest for each dependency,
including transitive dependencies. Reuse locked versions until an explicit
update. Report mismatches and conflicts. Avoid running arbitrary install
scripts. A warm cache should support offline builds.

Later, a public Git repository can hold a small, reviewed index mapping
package names to source repositories. Accept changes through pull requests,
verify ownership and protect existing names. Cache the index locally for
`tara search`, `tara info` and short commands such as `tara install requests`.
Sources and release artifacts stay with their maintainers. Plan for rate
limits and unavailable hosts. A dedicated registry is optional and should
preserve the CLI and existing lockfiles.

## Libraries and the runtime

Tara 0.14 ships [ABI v1](native.md). It supports borrowed input strings,
bounded output strings, scalars and checked errors. The caller uses normal
imports. Authors can start with the C header or standalone Rust adapter.
Persistent handles, generated bindings and automatic native builds remain
future work.

Tara owns the standard library's public API, behavior, documentation and
tests. Tara 0.15 ships console and file I/O, math, strings, collections
and testing. Add time, randomness, networking, HTTP, JSON and concurrency as the
language matures. Reuse mature, audited implementations for sensitive
operations such as cryptography. Check licensing and maintenance before
adopting dependencies.

Ordinary users should be able to write `import sqlite` and call
`sqlite.connect("users.db")`. Library authors handle native details through
a versioned C ABI. Rust libraries can expose adapters through that ABI.
A future SDK can generate bindings. Rust's internal ABI is not a distribution
contract.

- Prefer portable Tara bytecode and stable TVM services for common operations.
- Native packages declare OS, architecture, ABI version and artifact hashes.
  Require explicit trust before loading native code. It runs with the
  process's privileges outside TVM's safety guarantees.
- Specify ownership, allocator, release function, error representation and
  borrow duration for every native resource. Use opaque handles, deterministic
  cleanup and scoped zero-copy access where safe. Prevent foreign unwinding
  across the ABI. Keep raw pointers out of everyday Tara code.

## Before 1.0 and beyond

Ship libraries and package tooling before 1.0. Exercise them with a database
API, a cross-platform CLI, a desktop app, a game, a concurrent server, a
pure Tara package and a native binding. Measure time and peak memory, test
failure and cleanup paths, and verify compatibility across supported systems.

Keep the Rust compiler as a working bootstrap. Once Tara can support a
substantial compiler component, migrate incrementally with output and
performance comparisons. Self-hosting is a long-term goal. Runtime and
low-level components may stay in Rust where it serves users best.
