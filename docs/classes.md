[Guide](README.md) / Classes and weak references

# Share a player between two parts of a program

Use a class when a change through one name should be visible through
every other name for the same object. Compare this [player](../examples/classes.tara)
with the independent copies in the [struct example](records.md).

```tara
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

make player = Player(100)
make teammate = player
teammate.damage(25)
show("Health ", player.remaining())
show("Same player ", teammate == player)
show("Same health, different player ", player != Player(75))
```

```text
Health 75
Same player true
Same health, different player true
```

`make teammate = player` copies a reference. Both names reach the same
health field. A second call to `Player(75)` creates a distinct player.
`==` and `!=` compare object identity within one class or between related types. Passing an object
to a function or returning it shares the same instance.

## Initialize and protect fields

Declare a class at file scope before use. Write the fields first, then
one `init` with typed parameters, then the methods. If the class adds
no fields you can omit `init`. Tara forwards the parent’s parameters, or
takes no arguments for a root class. Calling the class name runs `init`.
The constructor has no result annotation or explicit return statement.
Every field must have a value on every path before construction finishes.

```tara
class Meter {
    public value: int
    init(start: int) {
        if (start < 0) { value = 0 }
    }
}
```

**Expected error** `E4302`. The field is missing when `start` is nonnegative.
Add `else { value = start }`. Reading a field before assigning it also fails.
You can read initialized fields in `init`. Calling methods on the new object
or passing it elsewhere must wait until construction finishes.

A parameter or local wins over a field of the same name. Use `self.health`
to select the field. Fields and ordinary methods are private by default.
`public` makes a member accessible outside the class. A private method can
be called through `self` from a later method of the same class.

```tara
class Account {
    balance: int
    init(amount: int) { balance = amount }
    public func total(): int { return balance }
}
make account = Account(30)
show(account.balance)
```

**Expected error** `E4301`. Use `show(account.total())`.

Use `make` for a method receiver. A constant binding restricts writes and
method calls through that name. Another mutable handle can still change
the object. Bind a call result to a name before using a member.

## Keep buffers inside the object

Fields can store scalar values, enums, `String`, `Text`, `Array<T>` and
`Weak<T>`. Strong object fields, nested structs and borrowed views are
outside 0.19. Use an earlier class or trait as the target of `Weak<T>`.

```tara
class Queue {
    data: Array<byte>
    init() { data = array() }
    public func add(n: byte) { push(data, n) }
    public func snapshot(): Array<byte> { return clone(data) }
}
make queue = Queue()
make other = queue
other.add(7)
show(queue.snapshot())
```

```text
[7]
```

The object owns the array. Use `len`, `get`, `set` and `push` in place.
Returning `data` directly would remove the buffer from every alias, so
Tara rejects it. `clone` makes the cost of an independent copy explicit.

## Observe without keeping an object alive

The [scoreboard](../examples/weak.tara) watches the original player. It
should stop displaying health after that player leaves.

```tara
class Player {
    public health: int32
    init(health: int32) { self.health = health }
}

class Scoreboard {
    private target: Weak<Player>

    init(player: Player) { target = weak(player) }

    public func display(): void {
        if (alive(target)) {
            make player = upgrade(target)
            show("Health ", player.health)
        } else {
            show("Player left")
        }
    }
}

make player = Player(100)
make board = Scoreboard(player)
board.display()
if (true) {
    make teammate = player
    player = Player(50)
    teammate.health -= 25
    board.display()
}
board.display()
```

```text
Health 100
Health 75
Player left
```

`weak(player)` creates an observer. `alive(target)` checks whether a
strong reference still exists. `upgrade(target)` obtains a strong handle.
An expired upgrade raises a TVM runtime error. The conditional block
above keeps the first player alive through `teammate` until scope exit.

TVM uses automatic reference counting. Copying a handle takes constant
time. Reassigning a variable releases its previous reference. Leaving a
block, returning from a function or stopping on a trap releases the
corresponding locals. The last strong reference releases the fields and
their buffers. A weak reference can retain the object's storage for its
reference counts and field slots until the observer goes away.

[Next → Inheritance and traits](inheritance.md) · [Bytecode and memory costs](bytecode.md#tbc-15-extension) · [Diagnostics](tools.md)
