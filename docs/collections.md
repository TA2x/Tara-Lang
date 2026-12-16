[Guide](README.md) / Arrays, text and ownership · [Next → Tools](tools.md)

# Arrays, text and ownership

A collection has one **owner**, the binding responsible for its storage.
A **view** lets you work on some or all of that storage without copying
it. Tara checks these relationships before executing your program.

| What you need | Write | What happens to `a` |
| --- | --- | --- |
| Read the third element | `get(a, 2)` | Remains available |
| Edit the third element | `set(a, 2, 7)` | Contents change |
| Read the first three items | `make part = view(a, 0, 3)` | Shared until the last use of `part` |
| Edit through a slice | `make part = view_mut(a, 0, 3)` | Reserved for `part` until its last use |
| Hand off the buffer | `make b = move(a)` or `make b = a` | Becomes unavailable until reassigned |
| Keep an independent copy | `make b = clone(a)` | Remains available |

The first examples use integer arrays. [Text](#utf-8-text) supports moves,
copies, shared views and appends. Its ranges count bytes.

## Grow and edit an array

```tara
make readings = array(12, 15)
push(readings, 19)
set(readings, 1, get(readings, 1) + 2)
show("Count ", len(readings))
show("Last ", get(readings, len(readings) - 1))
show(readings)
```

```text
Count 3
Last 19
[12, 17, 19]
```

- `array()` makes an empty growable array. Without a type annotation
  it defaults to `Array<int64>`. A nonempty array takes its element type
  from the first value unless the surrounding code specifies one.
- Indices start at zero. For a nonempty array the last index is `len(a) - 1`.
  Check the length first when the array may be empty.
- `get` reads one element. `set` replaces an existing element. `push`
  appends one element, growing the storage if necessary. Both mutations
  produce `nil`.
- Use a named binding as the first argument of operations on existing
  collections. For example, write `make a = array(1, 2)` before `len(a)`.
  Index brackets and method calls are unsupported.

## Choose an element type

Use `Array<T>` on a binding, parameter or return value. Replace `T` with a
numeric type, `bool` or `char`. All elements have the same type. An annotation
also tells Tara what to store when the array starts empty.

```tara
public func append_alpha(rgb: Array<byte>): Array<byte> {
    push(rgb, 255)
    return rgb
}

make rgba = append_alpha(array(32, 64, 128))
make colors = view_mut(rgba, 0, 3)
set(colors, 1, 80)
show(rgba)
make samples: Array<float32> = array()
push(samples, 0.25)
show(samples)
```

```text
[32, 80, 128, 255]
[0.25]
```

The parameter supplies the width of the three literals. `byte` and `uint8`
are the same type. `get` returns the element type. `set` and `push` check
the supplied value against it. Indices, lengths and bounds always use
`int`, even in a byte array. Views keep the element type and count
elements. Cloning a view copies only its range into an independent owner.

```tara
make flags = array(true, false)
make letters = array('π', '🎉')
make offsets = array(int16(-1), 5)
show(flags, " ", letters, " ", offsets)
```

```text
[true, false] [π, 🎉] [-1, 5]
```

```tara
make pixels: Array<uint8> = array()
push(pixels, 256)
```

**Expected error** `E4006`. A byte holds 0 through 255. For variables of a
different width, use a [checked conversion](values.md#checked-conversions)
such as `push(pixels, uint8(count))`. Arrays of strings, owners and nested
arrays are unsupported. Use `Text` for growable UTF-8 content.

### Memory per element

| Element type | Bytes |
| --- | --- |
| `bool`, `byte`, `int8`, `uint8` | 1 |
| `int16`, `uint16` | 2 |
| `int32`, `uint32`, `float32`, `char` | 4 |
| `int64`, `uint64`, `float64` | 8 |
| `int128`, `uint128` | 16 |

Multiply the element count by the width for the payload size. A million
`uint8` values use 1,000,000 payload bytes versus 8,000,000 for `int64`.
The descriptor, spare capacity and allocator overhead are extra. Moving
the owner and borrowing a view allocate no additional element storage.

### Build an array in a loop

```tara
make squares = array()
for (make i = 1; i <= 4; i = i + 1) {
    push(squares, i * i)
}
show(squares)
```

```text
[1, 4, 9, 16]
```

Indices are checked at runtime. A negative index does not count backward.

```tara
make a = array(10, 20)
show(get(a, 2))
```

**Runtime error** `index out of bounds`. Valid indices here are 0 and 1.
Use `push(a, 30)` to create a third element.

## Move or copy

A move transfers a buffer in constant time. No elements are copied.
Initialization, assignment, passing an owner to a function and returning
it all move by default. Write `move` when you want to emphasize that the
previous name becomes unavailable.

```tara
make a = array(3, 5)
make b = a
push(b, 8)
a = array(1)
show("New a ", a)
show("Original buffer ", b)
```

```text
New a [1]
Original buffer [3, 5, 8]
```

The assignment to `a` restores it with a new array of the same type.
Assigning to an owner that still holds a buffer releases the old buffer.
Owner assignment evaluates to `nil`, so avoid chains such as `a = b = c`.

```tara
make a = array(3, 5)
make b = move(a)
show(a)
```

**Expected error** `E4102`. The buffer belongs to `b` now. Print `b`, or
create an independent copy before editing if both versions must survive.

```tara
make a = array(3, 5)
make b = clone(a)
set(b, 0, 99)
show(a, " and ", b)
```

```text
[3, 5] and [99, 5]
```

`clone` copies every element in its input. Cloning a view copies only
that range. If you just want to read a buffer, `show`, `len` and `get`
leave its owner in place.

## Shared views

`view(a, start, end)` includes `start` and excludes `end`. The range
must satisfy `0 <= start`, `start <= end` and `end <= len(a)`. Equal
endpoints give an empty view. `view(a)` covers the whole buffer.

```tara
make a = array(10, 20, 30, 40)
make middle = view(a, 1, 3)
make all = view(a)
show(middle, " of ", all)
show("First in middle ", get(middle, 0))
push(a, 50)
show(a)
```

```text
[20, 30] of [10, 20, 30, 40]
First in middle 20
[10, 20, 30, 40, 50]
```

Indices inside a view are relative to its start. Multiple shared views
can overlap. The borrow ends at the view's **last use**. The append above
is safe because both views have finished reading.

```tara
make a = array(10, 20)
make first = view(a, 0, 1)
push(a, 30)
show(first)
```

**Expected error** `E4102`. The append can relocate storage. Move
`show(first)` before the append if you need the original element. If you
want to read after the append, create the view after it. To preserve a
snapshot across later edits, clone the slice before editing.

`show` keeps its arguments available until it prints the line. A call
such as `show(a, push(a, 30))` conflicts with the read of `a`. Use two
separate statements so the order is clear.

## Exclusive views

`view_mut` gives one slice exclusive access to the array. Read or edit
existing elements through the slice. An exclusive view cannot resize
the array. Resume using the owner after the last use of that view.

```tara
make prices = array(10, 20, 30, 40)
make sale = view_mut(prices, 1, 3)
for (make i = 0; i < len(sale); i = i + 1) {
    set(sale, i, get(sale, i) / 2)
}
show(prices)
```

```text
[10, 10, 15, 40]
```

Tara currently checks exclusivity across the whole owner. Even disjoint
ranges of the same array cannot have overlapping exclusive borrows.

```tara
make a = array(1, 2)
make edit = view_mut(a)
show(a)
set(edit, 0, 9)
```

**Expected error** `E4102`. Reading `a` conflicts with the later edit.
Write `show(edit)` to inspect the current slice, or move `show(a)` after
the final edit. To change a shared view, replace its creation with
`view_mut` and ensure other readers have finished.

## UTF-8 text

String literals have type `String` and are immutable. Use `text` to
create growable storage of type `Text`. Appending takes a `String`.
A text view shares a range of UTF-8 bytes. It can be printed, measured
or cloned.

```tara
make message = text("Hi π")
make letter = view(message, 3, 5)
show(letter, " uses ", len(letter), " bytes")
make saved = clone(letter)
push(message, "!")
show(message, " / ", saved)
```

```text
π uses 2 bytes
Hi π! / π
```

`H`, `i` and the space take one byte each. The letter `π` takes bytes 3
and 4. Its end position is 5. Both endpoints must fall between complete
UTF-8 characters.

```tara
make greeting = text("π!")
show(view(greeting, 0, 1))
```

**Runtime error** `invalid UTF-8 boundary`. Use `view(greeting, 0, 2)`
to select the whole letter. The byte length is independent of the number
of visible characters. Text has no integer indexing, element assignment
or mutable slices. Use `text("")` to start an empty buffer.

## Functions and collection lifetimes

Use an unannotated parameter for an owner and let Tara infer the return
type. A function that receives an owner consumes it, even if the function
only reads its contents. Return the owner if the caller needs it again.

```tara
func append_zero(values) {
    push(values, 0)
    return values
}
make data = array(4, 5)
data = append_zero(data)
show(data)
```

```text
[4, 5, 0]
```

The right side moves `data` into the function. The return transfers the
same buffer back and the assignment restores `data`. There is no deep copy.

A view stays tied to one owner in its current function. You cannot copy
or reassign it, pass it to another function, create another view from it
or return it. The collection built-ins can operate on a view directly.

```tara
func first_pair() {
    make local = array(7, 8, 9)
    return view(local, 0, 2)
}
show(first_pair())
```

**Expected error** `E4101`. The local buffer would expire on return.
Transfer the whole owner, or copy just the range you need.

```tara
func first_pair() {
    make local = array(7, 8, 9)
    make pair = view(local, 0, 2)
    return clone(pair)
}
show(first_pair())
```

```text
[7, 8]
```

## Branches and cleanup

A name must hold an available value on **every** path reaching its next
read. The checker also considers the next iteration of a loop.

```tara
make data = array(4, 5)
make send = false
if (send) {
    make outgoing = data
    show(outgoing)
}
show(data)
```

**Expected error** `E4102`. One branch consumes `data`. The checker
considers that branch even with this initializer for `send`. If all you
need is output, print `data` directly inside the branch. If the transfer
is intentional, assign a replacement to `data` on the path that moved it.

Owners release their storage when replaced or when their scope ends.
Moving an owner leaves the old slot empty, so the buffer is released once.
Returning from a function releases the remaining locals. A TVM trap
releases the execution stack. No manual free operation is needed.

See the [built-in reference](reference.md#collection-operations) for
costs and the [bytecode reference](bytecode.md#checking-loans) for the
verifier rules and allocation tests.

[Next → Tools and diagnostics](tools.md)
