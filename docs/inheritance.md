[Guide](README.md) / Inheritance and traits

# Share behavior across classes

Use a **base class** when objects share state, such as a player's points.
Use a **trait** when code needs just one capability, such as reading a
score. A class can have one base class and several traits. List the base
first and declare each type before using it.

## Give two players different bonuses

Run [polymorphism.tara](../examples/polymorphism.tara) with
`cargo run --release --bin Tara -- examples/polymorphism.tara`.

```tara
trait Named {
    func name(): String
    func greet(): void { show("Hello, ", self.name()) }
}

trait Scored {
    func score(): int32
}

abstract class Player {
    private points: int32

    init(points: int32) { self.points = points }

    public func score(): int32 { return points }
    abstract func name(): String
    virtual func bonus(): int32 { return 0 }
}

class Scout: Player, Named, Scored {
    override func name(): String { return "Scout" }
}

class Captain: Player, Named, Scored {
    private rank: int32

    init(points: int32, rank: int32) {
        super(points)
        self.rank = rank
    }

    override func name(): String { return "Captain" }
    override func bonus(): int32 { return rank * 5 }
}

func report(p: Player) {
    show(p.name(), " earned ", p.score() + p.bonus())
}

func welcome(p: Named) { p.greet() }
func baseScore(p: Scored) { show("Base score ", p.score()) }

make scout = Scout(40)
make captain = Captain(40, 2)
welcome(captain)
baseScore(captain)
report(scout)
report(captain)
```

```text
Hello, Captain
Base score 40
Scout earned 40
Captain earned 50
```

Both players start with 40 points. `report` sees a `Player`, so it can
use `score`, `name` and `bonus`. The actual object decides which bonus
runs. A scout inherits zero. A captain with rank 2 adds ten.

- `abstract class Player` shares code and fields. You can take a `Player`
  parameter, but you cannot construct `Player(40)`.
- `abstract func name(): String` requires a concrete implementation.
  A declaration without a body can end with an optional semicolon.
- `virtual func bonus(): int32` supplies a replaceable implementation.
  Use `override func` to replace a virtual or abstract class method.
- `public func score(): int32` is an ordinary method. The child inherits
  it and cannot replace it. The parent alone can access `points` directly.

Abstract, virtual, override and trait methods are public. Give each
parameter a type and write the result, including `: void` for a method
that returns nothing. Overrides must match the signature exactly.

```tara
class Base { virtual func bonus(): int32 { return 0 } }
class Child: Base { override func bonus(): int64 { return 5 } }
```

**Expected error** `E4401`. Change `int64` to `int32` so every caller
can use the same result type.

## Initialize the same object

`Scout` adds no fields, so it inherits the arguments to `Player`'s
initializer. `Captain` adds `rank` and needs its own `init`. Put
`super(points)` first to initialize the inherited fields. Tara inserts
`super()` automatically if the parent takes no arguments. Each layer
initializes its own fields. All layers write to one object. Calling
`super.method()` is outside the current language.

## Ask for just one capability

A trait declares public methods without storing fields. In the example,
`Named` requires `name` and provides a default `greet`. Calling
`self.name()` inside that default still selects the concrete player's
method. `Scored` accepts the public `score` inherited from `Player`.

A class can also implement a trait without a base class. List the trait
explicitly and write matching public methods. If two defaults compete,
supply one public implementation in the class.

```tara
trait Counter { func tick(): void }

class Steps: Counter {
    public count: int
    init() { count = 0 }
    public func tick(): void { count += 1 }
}

make steps = Steps()
make counter: Counter = steps
counter.tick()
show(steps.count)
```

```text
1
```

The trait handle still points to `steps`. It exposes only `tick`.
The same conversion works for base classes, assignments, arguments and
returns. Keep the original handle when you need concrete fields. Tara
does not provide downcasts, trait inheritance or traits on structs in
0.18. The [class ownership rules](classes.md) still apply.

## Measure the cost

The compiler uses a direct call when one compatible function covers every
possible receiver. Otherwise TVM searches a [shared table](bytecode.md#tbc-16-extension)
by concrete class ID. Each instance holds its own fields in one allocation.
An array or text field can still own a separate buffer.

Run these checks from the repository root.

```sh
cargo build --release --locked
cargo test --release --locked --test allocations dynamic_calls -- --nocapture
python3 ci/dispatch.py --rounds 15
```

On a Linux x86-64 build, the [allocation test](../tests/allocations.rs)
measured **904 bytes** for one object with 37 inherited integer fields and
two reference counts. The previous layout would take 1,200 bytes on that
host. Removing the per-field borrow flag saved 8 bytes per field. A field
still uses a full VM value slot. For many small numbers, choose a
[packed array](collections.md#choose-an-element-type).

Running either one or 100,000 trait calls took four heap allocations and
peaked at 2,120 live heap bytes in this fixture. This counts allocations
during execution after verification. The compiler, loaded module, process
memory and allocator overhead are outside the measurement.

The [timing script](../ci/dispatch.py) checks the generated call path and
the final counter. Pass `--baseline PATH` to include a directory containing
the 0.9 release binaries `Tara` and `tvm`. Here is one Linux x86-64 run
with a warm-up and 15 shuffled rounds of one million increments per case.

| Call through | Median elapsed time |
| --- | ---: |
| Concrete class, 0.9 | 191.41 ms |
| Concrete class, 0.10 | 176.49 ms |
| Virtual method, 0.10 | 170.50 ms |
| Trait, 0.10 | 173.65 ms |

These times include process startup, loading, verification and the entire
loop. Compilation is excluded. Each dynamic test uses two possible targets
and repeatedly calls one of them. Small timing differences can come from
host load and code layout. Larger hierarchies and mixed receivers can
behave differently.

[Language reference](reference.md) · [Diagnostics](tools.md)
