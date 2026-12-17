[Guide](README.md) / Structs, methods, enums and match

# Model a player

Use a `struct` to group data and the functions that operate on it. Use
an `enum` when a value must be one of a fixed set of choices. The
[player example](../examples/player.tara) uses both.

```tara
enum Status { Active, Out }

struct Player {
    health: int32

    public func damage(amount: int32): void {
        health -= amount
    }

    func state(): Status {
        if (health <= 0) { return Status.Out }
        return Status.Active
    }
}

make original = Player(100)
make player = original
player.damage(25)
match (player.state()) {
    Status.Active => { show("Health ", player.health) }
    Status.Out => { show("Out") }
}
show("Original ", original.health)
```

```text
Health 75
Original 100
```

## Construct and update a value

Declare types at file scope before use. List all fields with their types
before the first method. Write `Player(100)` to supply one value per field
in declaration order. The compiler checks the count, types and literal
ranges. Two struct declarations always name distinct types, even if all their
fields match.

```tara
struct Point { x: int32, y: int32 }
make a: Point = Point(2, 4)
make b = a
b.x += 3
show(a.x, ",", a.y)
show(b.x, ",", b.y)
```

```text
2,4
5,4
```

Fields can hold numbers, booleans, characters, `String`, plain enums, `Array<T>`
or `Text`. Nested structs and borrowed views are outside this version.
Read, print or compare individual fields. Use a named variable as the
receiver. Store the result of a constructor or call before accessing a
member. Chained access and whole-struct printing and comparison are
unsupported.

A struct with only copyable fields has value semantics. The VM shares its
storage until a write needs a private copy. That first write costs time and
space proportional to the field count. Subsequent writes to an unshared
value update the field in place.

## Call a method

In `player.damage(25)`, `player` becomes the implicit first parameter,
`self`. A local or parameter takes precedence over a field. A field takes
precedence over a variable in an outer scope. Write `self.health` to
select the field explicitly.

```tara
struct Meter {
    value: int
    func reset(value: int): void { self.value = value }
    func clear(): void { self.reset(0) }
}
make m = Meter(5)
m.reset(12)
show(m.value)
m.clear()
show(m.value)
```

```text
12
0
```

Methods can call themselves or earlier methods. Every method receives
exclusive access to a mutable receiver, even if it only reads a field.
Use `make` for a receiver. A `const` value permits field reads only.
The method must leave `self` initialized on every return. `public` marks
a declaration for future visibility rules. All fields and methods are
accessible within the current file. Use a [class](classes.md) for shared
identity and private members.

## Keep an owned buffer in a struct

An array or `Text` field makes the entire struct move on assignment,
function argument passing or return. Calling a method gives the receiver
back to the caller. Use `len`, `get`, `set`, `push` or `clone` directly on a
compatible field to keep the struct usable.

```tara
struct Packet {
    data: Array<byte>
    func append(n: byte): void { push(data, n) }
}
make p = Packet(array(7))
p.append(255)
make saved = clone(p.data)
set(p.data, 0, 8)
show(saved)
show(get(p.data, 0), " of ", len(p.data))
make bytes = p.data
show(bytes)
```

```text
[7, 255]
8 of 2
[8, 255]
```

Extracting `p.data` as a value consumes `p` and drops its remaining fields.
For a borrowed view, first extract or clone the buffer into its own variable.
See [collection ownership](collections.md) for the lifetime of a view.

```tara
struct Message { body: Text }
make a = Message(text("hello"))
make b = a
show(a.body)
```

**Expected error** `E4102`. Ownership has moved to `b`.

## Match every possibility

For a plain enum, write the type and variant together,
such as `Status.Active`. `show` prints the variant name alone. Only values
of the same enum can be compared for equality.

Variants can also carry a value, as in `enum Event { Stop, Score(int) }`.
Match `Event.Score(points)` to use the number inside the arm. See
[enum payloads and errors](results.md) for ownership rules and examples.

`match` is a statement. It evaluates its subject once and runs the first
matching block. Each block has a local scope and ends without falling
through to the next arm. Parentheses around the subject and commas
between arms are optional.

```tara
func label(code: int32): String {
    match code {
        -1 => { return "failed" }
        0 => { return "ready" }
        _ => { return "busy" }
    }
}
show(label(-1), " ", label(4))
```

```text
failed busy
```

Cover every enum variant, or both `true` and `false`, or end with `_` to
handle remaining cases. Integer, `char` and `String` subjects require a
final `_`. Patterns are literal values or qualified variants. Floats,
bindings, guards and computed expressions are unsupported. Repeated
patterns and unreachable arms produce a diagnostic.

```tara
enum Status { Active, Out }
make s = Status.Active
match s { Status.Active => { show("playing") } }
```

**Expected error** `E4204`. Add `Status.Out => { show("out") }`. Listing
all variants explicitly helps you find the places that need updating when
you add a new variant.

Structs, enums and `match` select [TVM execution](tools.md#which-programs-can-i-compile)
for the file. Pass any outer data a method needs through fields or arguments.
