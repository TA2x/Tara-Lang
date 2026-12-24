[Guide](README.md) / Generic functions and methods

# Keep related types together

Use a type parameter when a function needs to preserve a type or require
several values to agree. The caller can usually leave it out.

```tara
func choose<T>(first: T, second: T, useFirst: bool): T {
    if (useFirst) { return first }
    return second
}

make n: byte = 12
show(choose(8, n, true))
show(choose("blue", "green", false))
show(choose<int32>(1200, 3600, false))
```

```text
8
green
3600
```

`T` stands for one type in each call. In the first call, `n` gives `8`
the type `byte`. In the second, `T` is `String`. In the third, the caller
sets `T` to `int32`. The compiler checks the literal range before execution.
A typed variable keeps its type. Use a conversion such as `int32(n)` to
change it explicitly.

## Know what a constraint buys you

Try `cargo run --release --bin Tara -- examples/generics.tara` from
the repository root. This [score report](../examples/generics.tara)
combines a numeric comparison, a trait and an owned array.

```tara
func larger<T: Number>(a: T, b: T): T {
    if (a > b) { return a }
    return b
}

func append<T>(items: Array<T>, item: T): Array<T> {
    push(items, item)
    return items
}

trait Scored {
    func score(): int32
}

class Player: Scored {
    public name: String
    private points: int32

    init(name: String, points: int32) {
        self.name = name
        self.points = points
    }

    public func score(): int32 { return points }
}

func winner<T: Scored>(a: T, b: T): T {
    if (a.score() >= b.score()) { return a }
    return b
}

make best = larger(12, 18)
make score = larger<int32>(72, 84)
make winnerToday = winner(Player("Noor", score), Player("Sam", 79))
show("High score ", winnerToday.name, " ", winnerToday.score())

make history: Array<byte> = array(9, 14)
history = append(history, byte(best))
show(history)
```

```text
High score Noor 84
[9, 14, 18]
```

- `larger` works with any one numeric type. The two calls generate one
  `int` implementation and one `int32` implementation.
- `winner` requires the `Scored` trait. Both arguments are `Player`
  objects. The result keeps the concrete `Player` type, so `winnerToday.name`
  works even though `Scored` only declares `score`.
- `append` infers `T` from the array element type. Passing `history` moves
  the buffer and assigning the result gives it back. `push` may grow its
  storage. Use `clone(history)` if you need an independent copy.

| Declaration | Accepted argument types |
| --- | --- |
| `<T>` | Any type that satisfies the operations in the body and the usual ownership rules |
| `<T: Number>` | Signed integers, unsigned integers and floating-point numbers |
| `<T: Integer>` | Signed and unsigned integers, including `byte` |
| `<T: Player>` | The class `Player` or any subclass |
| `<T: Scored + Named>` | A type that implements both traits |
| `<T: Player + Named>` | The class or a subclass that also implements `Named` |

A class lists its traits explicitly or inherits them from a parent.
A method with the right name alone does not establish a trait.
Use a single numeric constraint, or combine at most one class with traits.
`Number` and `Integer` are contextual. A previously declared class or
trait of the same name takes precedence.

## Write a generic method

Ordinary methods on classes and structs use the same syntax. Give each
independent type a different name. You can use these names in local
annotations, return types and calls inside the method.

```tara
class Log {
    public func record<Key, Value>(key: Key, value: Value): Value {
        make saved: Value = value
        show(key, " = ", saved)
        return saved
    }
}

make log = Log()
make count = log.record<String, uint16>("requests", 240)
show(count + 1)
```

```text
requests = 240
241
```

## Fix a rejected call

```tara
func double<T: Number>(value: T): T { return value + value }
show(double("ha"))
```

**Expected error** `E4502`. `String` supports `+`, but `Number` rules
out strings. Remove `: Number` to allow any type that supports this body.

```tara
func same<T>(a: T, b: T): bool { return a == b }
make a: int16 = 9
make b: int32 = 9
show(same(a, b))
```

**Expected error** `E4501`. Use `same(int32(a), b)` to pick a common width.

## Inference and limits

- Each declared type parameter must appear in an input as `T` or `Array<T>`.
  Tara can infer all type arguments or you can supply the full list in order.
  The result annotation of a receiving variable alone does not choose the
  specialization. The [inferred form](functions.md#type-inference-and-generic-functions)
  without angle brackets still works.
- Nonliteral inputs supply types before bare numeric literals. Evaluation
  remains left to right. A floating-point literal needs a decimal point.
  Explicitly naming a common base or trait lets you pass different subclasses
  and share a single specialization, for example `winner<Scored>(a, b)`.
  The result then exposes the members of `Scored`.
- The compiler checks declarations and checks operations again for each
  concrete signature. Some errors surface only when a call supplies types.
  Bounds restrict callers. They do not enumerate every operation in the body.
- The usual [array and view rules](collections.md) apply. An `Array<T>`
  requires a numeric, Boolean or character element. Views stay in the
  function that borrowed them.
- In 0.21, functions and ordinary methods can declare type parameters.
  Classes, structs, traits, constructors and virtual signatures remain
  concrete. Nested functions declare their own type parameters.
  See [compiler limits](reference.md#implementation-limits).

## Measure the cost

The compiler caches each function by its concrete input signature. A
recursive call can reuse the signature being checked. Only reachable
generic specializations are emitted. A larger number of distinct signatures
can increase compilation work and bytecode size. Use `Tara ir` to inspect
the generated functions and `Tara disassemble` for the final bytecode.

```sh
cargo build --release --locked
cargo test --release --locked --test allocations generic_calls -- --nocapture
python3 ci/dispatch.py --generics --rounds 15
```

On Linux x86-64, the [allocation test](../tests/allocations.rs) compiled
`step<T: Number>(x: T): T` and `step(x: int): int` with the same increment
body. The two programs produced identical 195-byte artifacts. Both took
three heap allocations and peaked at 304 live heap bytes during execution.
One and 100,000 generic calls gave the same counts. The measurement starts
after verification and excludes compiler memory, the loaded module and
allocator overhead.

The [timing script](../ci/dispatch.py) adds output to verify the final
counter. Both versions produced identical 206-byte artifacts. One million
calls took 98.52 ms for the concrete case and 104.16 ms for the generic
case in one run of 15 shuffled rounds after warm-up. These medians include
process startup, loading, verification and execution. The runtime executes
identical instructions, so the difference illustrates timing variation.

A separate test calls a doubling function at twelve sites. The table
includes code, type descriptors and constants for the selected widths.

| Distinct numeric signatures | Compiled file size |
| ---: | ---: |
| 1 | 313 bytes |
| 4 | 434 bytes |
| 8 | 609 bytes |
| 12 | 797 bytes |

[Reference](reference.md) · [Diagnostics](tools.md)
