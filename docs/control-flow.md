[Guide](README.md) / Control flow and scope · [Next → Functions](functions.md)

# Control flow and scope

To check a value against several patterns, see [match every possibility](records.md#match-every-possibility).

## Choosing a branch

Put the condition in parentheses and each body in braces. `else` is
optional. To test another condition in the alternative path, put a second
`if` inside the `else` block.

```tara
make seats = 2
make requested = 3
if (requested <= seats) {
    seats = seats - requested
    show("Booked")
} else {
    if (seats > 0) {
        show("Only ", seats, " left")
    } else {
        show("Sold out")
    }
}
```

```text
Only 2 left
```

Conditions must evaluate to `true` or `false`. For a number, spell out
the intended test, such as `seats > 0` or `seats != 0`. For a float,
compare with `0.0` because [equality distinguishes types](values.md#comparisons-and-logic).
For a string, `name != ""` checks for nonempty content.

```tara
make seats = 2
if (seats) { show("Available") }
```

**Expected error** `E4001`. Use `if (seats > 0)`. The same rule applies
to `while` and `for`.

## While loops

A `while` loop checks its condition before each iteration. It can run
zero times. Update a value used in the condition so the loop can finish.

```tara
make remaining = 3
while (remaining > 0) {
    show(remaining)
    remaining = remaining - 1
}
show("Go!")
```

```text
3
2
1
Go!
```

The assignment updates the outer variable. Using `make remaining` inside
the loop would try to declare the same name twice.

## For loops

Use `for` when initialization, the stopping condition and the update are
easier to read together. Both semicolons are required, even for omitted parts.

```tara
make total = 0
for (make i = 1; i <= 4; i = i + 1) {
    make square = i * i
    total = total + square
}
show(total)
```

```text
30
```

1. Initialization runs once. It can declare a variable or evaluate an expression.
2. The condition runs before each iteration. A false result ends the loop.
3. The body runs in a fresh scope. Here `square` is created on every iteration.
4. The update runs after the body. Tara then checks the condition again.

An omitted condition means `true`. An omitted initializer or update does
nothing. The next loop starts with an existing counter and updates it in
the body.

```tara
make n = 1
for (; n < 8;) {
    n = n * 2
}
show(n)
```

```text
8
```

### Leaving early

For a lazy sequence use `for value in source { show(value) }`. See
[Iter](standard.md#iter) for ranges, arrays and custom sources.

Tara 0.20 has no `break` or `continue` statements. Include the stopping rule
in the loop condition or put the search in a function. A `return` exits the
entire function, skipping the rest of the body and the loop update.

```tara
func first_multiple_of_five(start: int): int {
    for (make n = start; ; n = n + 1) {
        if (n % 5 == 0) {
            return n
        }
    }
}
show(first_multiple_of_five(17))
```

```text
20
```

## Scope and declaration order

A name is visible after its initializer finishes, up to the end of the
enclosing block. Nested blocks can read or update outer variables. The
condition, body and update in a `for` loop can see its header variable.
Names declared inside the body are local to that iteration.

```tara
make i = 10
for (make i = i - 2; i < 10; i = i + 1) {
    show("Inside ", i)
}
show("Outside ", i)
```

```text
Inside 8
Inside 9
Outside 10
```

A `for` header can create its own binding with the same name as an outer
variable. Its initializer sees the outer `i`. Functions also start a new
declaration boundary. Ordinary nested blocks in the same script or
function cannot redeclare a visible name.

```tara
make count = 1
if (true) {
    make count = 2
}
```

**Expected error** `E2002`. Write `count = 2` to update the existing
variable, or use a different name for a separate value.

```tara
show("Starting")
if (false) {
    show(total)
}
make total = 3
```

**Expected error** `E2001`. Move the declaration above the `if`.
Name resolution visits even a skipped branch before execution begins.
The program prints nothing, including the first line.

[Next → Functions and types](functions.md)
