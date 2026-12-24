[Guide](README.md) / Functions and types · [Next → Collections](collections.md)

# Functions and types

## Define and call a function

```tara
func area(width: int, height: int): int {
    return width * height
}

func label(name: String): String {
    return "Room " + name
}

show(label("A"), " covers ", area(4, 5), " square metres")
```

```text
Room A covers 20 square metres
```

Read `func area(width: int, height: int): int` from left to right.
`func` begins the declaration. The optional type **after the parameter list**
describes the return value. Each parameter has a name and an optional
type **after a colon**. Use distinct parameter names. A parameter and
the outermost body of the function share one scope.

Declare the function before calling it. Calls take positional arguments,
evaluated from left to right. Supply exactly one argument per parameter.
Write `name()` even for a call with no arguments. Omit trailing commas.
A call can be part of a larger expression or a statement on its own.

### Exact types at the boundary

Parameters and results accept [numeric types](values.md#explicit-types-and-constants),
`char`, `bool`, `String`, [classes](classes.md), [structs and enums](records.md), owned `Text` and [`Array<T>`](collections.md#choose-an-element-type). The return type can also be `void`.
Typed arguments, assignments and returns require matching types. A literal
can take its width from the parameter. A variable keeps its declared width.

### Public functions and captured variables

```tara
make health: int32 = 100

public func damage(amount: int32): void {
    health -= amount
}

damage(25)
show(health)
```

```text
75
```

`public` lets another file [import a function](modules.md). Only the
entry file can have a top-level `make`. Here `health` is a
captured variable. You can also [pass health as a parameter
and return the updated value](../examples/health.tara) or [make `damage` a method](records.md).

The older `func int area(...)` syntax still parses for 0.5 sources. Use
one return annotation per function.

### Type mismatches

```tara
func half(value: float): float {
    return value / 2
}
show(half(9))
```

**Expected error** `E4001`. Pass `9.0` to satisfy the parameter type,
or change the parameter to `int` and divide by `2.0` in the function.

## Type inference and generic functions

Omit an annotation when the operations in the body describe what you need.
Tara checks the definition, then checks a version of the function for each
distinct combination of argument types. This is called specialization.

```tara
func twice(value) {
    return value + value
}

func at_least(value, minimum: int): bool {
    return value >= minimum
}

show(twice(6))
show(twice("ha"))
show(at_least(3.5, 3))
```

```text
12
haha
true
```

The integer version adds numbers and the string version joins strings.
`twice(false)` fails because `+` is undefined for Booleans. A single
function can mix annotated and inferred parameters. To see the concrete
versions, save this file and run [the ir command](tools.md#read-the-intermediate-representation).

When two parameters must have the same type, write `func choose<T>(a: T, b: T)`.
Use `T: Number` to accept only numbers. See [explicit generics](generics.md)
for a complete example and the rules for choosing a specialization.

## Returning a result

Use `: int throws` when a function returns a number or reports an error.
Write `return value` on success and `throw "message"` on failure. A
`void throws` function succeeds on a bare return or at the end of its
body. See [checked errors](results.md) for examples and typed errors.

All return paths in a given specialization must agree. In an ordinary function, reaching the end
produces `nil`. A bare `return` also produces `nil`. An explicit
`void` result allows only `nil`. It is useful for functions that print
something or update state.

```tara
func announce(ready: bool): void {
    if (!ready) {
        return
    }
    show("Ready")
}

show(announce(false))
announce(true)
```

```text
nil
Ready
```

`return` ends the current call, even inside a loop. A closing brace ends
a bare return in the example above. If the next token could begin a value,
write `return;` explicitly. A line break alone may continue the expression.

```tara
func absolute(n: int): int {
    if (n < 0) {
        return -n
    }
}
show(absolute(-3))
```

**Expected error** `E4001`. The nonnegative path would return `nil`.
Add `return n` after the conditional. Tara checks the other path even
though this call passes a negative number. A loop can run zero times unless
its condition is literally `true` or omitted.

## Recursion

A function can refer to its own name in its body. Give recursive functions
a return annotation so Tara knows the type of the recursive call. An earlier
base case with a known result can also establish the type.

```tara
func factorial(n: int): int {
    if (n <= 1) {
        return 1
    }
    return n * factorial(n - 1)
}
show(factorial(5))
```

```text
120
```

Here the base case stops recursion. This example assumes a nonnegative
input. `21!` exceeds the integer range. For long sequences, a loop also
avoids consuming a call frame per step. A call to a function defined later
in the file fails name resolution, so mutually recursive forward calls
are unavailable in 0.21.

## Function names and aliases

Variables and functions share a namespace. Assigning a function name
without parentheses creates an alias. A call through a known alias works
on TVM. The alias retains the definition's identity. A different function
cannot replace it by assignment, even if the signatures look alike.

```tara
func square(n: int): int { return n * n }
make calculate = square
show(calculate(7))
```

```text
49
```

## First-class functions and closures

### Lambdas

A lambda is a function written where a value is expected. For one parameter,
write `x => x * 2`. For zero or multiple parameters, use parentheses. A
single expression supplies the return value. A block uses `return`.

```tara
make double = x => x * 2
make add = (a, b) => a + b
make noArgs = () => "ready"
make square = func(x: int): int { return x * x }
show(noArgs(), " ", add(double(3), square(4)))
```

```text
ready 22
```

Use the anonymous `func` form for explicit parameter and result types.
The compiler checks inferred functions for each argument type combination.
Store a returned function in a variable before invoking it. A named function
or a lambda can supply a callback to [Iter.Map](standard.md#iter).

```tara
func Counter(start: int) {
    return () => {
        start += 1
        return start
    }
}

make first = Counter(10)
make alias = first
make second = Counter(10)
show(first(), " ", alias(), " ", second())
```

```text
11 12 11
```

Each `Counter` call creates a fresh binding. An alias shares it. TVM
retains captured scalar bindings while a closure needs them and shares
object handles. An object can change its fields. Keep the captured object
or callback binding itself fixed. Pass arrays and owned text explicitly.
A borrowed view cannot escape, and capturing structs or payload enums
is unsupported. Methods should use fields or parameters for outside data.

Function identities are inferred from the declaration or lambda.
Two different definitions cannot be assigned to the same variable,
returned from different branches of the same specialization, or compared.
Use a parameter without an annotation for a callback.

### Passing a function

```tara
func double(n) { return n * 2 }
func apply_twice(operation, value) {
    return operation(operation(value))
}
show(apply_twice(double, 3))
```

```text
12
```

The first argument is the function itself. `apply_twice` first calculates
`double(3)`, then passes the result to `double` again. A function can also
be returned as a value. Store that result in a name before calling it.
Tara displays a function value as `<func>`.

### Reading and updating an outer variable

```tara
func count_from(start: int) {
    func next() {
        start = start + 1
        return start
    }
    show(next(), " ", next())
}
count_from(8)
```

```text
9 10
```

`next` uses the `start` binding in its defining scope. Both calls update
the same binding. A function looks up names where it was declared, even
if a caller has a local with the same name. This is lexical scope.

### Returning a closure

```tara
func make_reader(value) {
    func read() { return value }
    return read
}
make reader = make_reader(7)
show(reader())
```

```text
7
```

The returned closure retains the captured binding, so calling `reader`
works even after `make_reader` returns.

[Next → Arrays, text and ownership](collections.md)
