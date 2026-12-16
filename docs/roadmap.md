# Tara language roadmap

Tara supports procedural, object-oriented, functional, and generic programming
as a design goal. The [language reference](reference.md) describes the syntax
available in 0.8. Later entries here are plans, and their order may change.

## 0.6 · Scalar types and function signatures

The compiler checks explicit types alongside inferred ones. A single generic
body can specialize its literals for different argument widths. Both the
interpreter and the TVM compiler use those decisions. TBC 1.2 adds portable
constants and numeric instructions while keeping older bytecode readable.

Use `func name(parameter: Type): Result` for both free functions and struct
methods. `public` marks a file-level declaration. Visibility across files
will take effect with the module system. The [function guide](functions.md#public-functions-and-captured-variables)
shows how to write a working version of `damage` now.

## 0.7 · Packed collections

[Packed arrays](collections.md#choose-an-element-type) carry a single element
type through function signatures, owned buffers, shared and mutable slices,
and the TBC 1.3 verifier. The compiler still infers `int64` for `array(1, 2)`.
The allocation tests measure payload sizes, moves, borrows and explicit
copies. The bytecode tests run a million `uint8` elements with a one-million-byte
payload budget.

## 0.8 · Structs, methods, enums and match

[Value structs](records.md) use copy-on-write storage for copyable fields
and move semantics for owned buffers. Methods receive exclusive access
to `self`. The compiler checks enum identities and exhaustive matches.
[TBC 1.4](bytecode.md#tbc-14-extension) adds checked layouts and method calls.

## 0.9–0.11 · Classes and generics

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
