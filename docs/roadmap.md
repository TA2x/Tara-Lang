# Tara language roadmap

Tara supports procedural, object-oriented, functional, and generic programming
as a design goal. The [language reference](reference.md) describes the syntax
available in 0.6. Later entries here are plans, and their order may change.

## 0.6 · Scalar types and function signatures

The compiler checks explicit types alongside inferred ones. A single generic
body can specialize its literals for different argument widths. Both the
interpreter and the TVM compiler use those decisions. TBC 1.2 adds portable
constants and numeric instructions while keeping older bytecode readable.

Use `func name(parameter: Type): Result` for both free functions and future
methods. `public` marks a file-level declaration. Visibility across files
will take effect with the module system. The [function guide](functions.md#public-functions-and-captured-variables)
shows how to write a working version of `damage` now.

## 0.7 · Packed collections

Carry element types through owners, shared slices, mutable slices, and the
verifier. Store elements at their declared width. An array of a million
`uint8` values should use one million payload bytes, exclusive of capacity
and metadata. Measure allocation counts and peak payload size, and verify
that moves and borrows still avoid copies. Keep existing `array(...)` calls
compatible with `int64` arrays.

## 0.8–0.11 · Structs, classes, and generics

Structs represent values. Classes represent objects with shared identity.
Both will use a common model for field lookup, method signatures, visibility,
and generic specialization. These examples illustrate the proposed syntax.

```text
struct Point {
    x: float32
    y: float32
}

class Player {
    private health: int32

    init(health: int32) {
        self.health = health
    }

    public func damage(amount: int32): void {
        health -= amount
    }

    public func remaining(): int32 {
        return health
    }
}

make a = Player(100)
make b = a
b.damage(25)
show(a.remaining())  # 75
```

A method resolves a name against locals and parameters first, then instance
fields, then outer scopes. Use `self.health` to disambiguate a field from a
parameter. The compiler must reject access to private fields from outside
the class and reads of uninitialized fields.

- **0.8** introduces structs, enums, methods, and pattern matching. A struct
  with copyable fields can be copied by value. Owned fields move by default.
- **0.9** adds class instances, constructors, access control, and cleanup.
  Shared references use automatic reference counting. Weak references let
  programmers break cycles. Test aliasing, early returns, and cleanup on
  every exit path before enabling object bytecode.
- **0.10** adds single inheritance, abstract classes, explicit virtual
  methods and overrides, and traits for multiple independent behaviors.
- **0.11** adds explicit type parameters and constraints. Reuse the compiler's
  specialization machinery and enforce bounded code generation.

## 0.12–0.16 · Functions, libraries, and performance

| Milestone | Focus |
| --- | --- |
| 0.12 | Lambdas, closures, first-class functions on TVM, and lazy iterators |
| 0.13 | Modules, imports, packages, and cross-file visibility |
| 0.14 | Standard library, file and console I/O, `Option` and `Result` |
| 0.15 | Concurrency and asynchronous programming with explicit ownership rules |
| 0.16 | Profiling, optimization, and groundwork for native compilation |

Each milestone should ship with runnable examples, diagnostics, editor
support, and tests that compare execution modes. New bytecode features
must specify their wire representation, validation rules, and runtime cost.
