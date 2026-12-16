[Guide](README.md) / Values and expressions · [Next → Control flow](control-flow.md)

# Values and expressions

## Names and statements

Use `make` once to introduce a variable. Use `=` to update it. Tara infers
the variable's type from its first value and keeps that type for the
lifetime of the variable.

```tara
# A name can contain digits after its first character.
make price = 12
make quantity2 = 3
make subtotal = price * quantity2
quantity2 = quantity2 + 1
show("Original ", subtotal)
show("Now ", price * quantity2)
```

```text
Original 36
Now 48
```

`subtotal` holds the result of the calculation at the time it ran. Changing
`quantity2` does not rerun that calculation. Names are case-sensitive.
Start with an ASCII letter or underscore, then use letters, digits or
underscores. The [reserved words](reference.md#reserved-words) cannot be names.

Outside strings, `#` starts a comment that ends at the next line break.
Spaces, tabs and line breaks separate tokens. Indentation helps readers
follow the code. Braces define blocks.

### Where does an expression end?

A semicolon can end a statement. Most statements need none. If a line
can continue the expression above it, Tara reads the two together.

```tara
make answer = 10
    - 3
show(answer)
make x = 1; make y = 2
show(x, " and ", y)
```

```text
7
1 and 2
```

The two separators in a [for loop](control-flow.md#for-loops) are
required. Write `return;` to end a bare return explicitly when more
statements follow.

## Scalar values

| Type | Examples | What to know |
| --- | --- | --- |
| `int` | `0`, `42`, `-7` | Signed 64-bit integer from −9,223,372,036,854,775,808 to 9,223,372,036,854,775,807 |
| `float` | `0.5`, `-3.0` | Binary64 floating point with approximate decimal values |
| `bool` | `true`, `false` | The two possible results of a condition |
| `String` | `"hi"`, `"π"` | Immutable UTF-8 text. Capital S matters |
| `nil` | `nil` | The value returned by a function that finishes without a result |

Write numbers with decimal digits. Float literals need digits on both sides
of the point. Use `0.5` and `2.0`. Literal exponents, digit separators and
hexadecimal prefixes are unsupported. A float literal must fit in a finite
binary64 value. A minus sign applies to the number that follows it.

A variable initialized to `nil` keeps that type. Use a Boolean flag or
separate control paths if you need to represent a missing number.
[Functions](functions.md) and [collections](collections.md) have additional
types and rules.

```tara
make count = 3
count = 3.5
show(count)
```

**Expected error** `E4001`. The first line fixed `count` as an integer.
Use `make count = 3.0` if fractional values are meaningful. Omit a type
annotation to infer the type from the initializer.

## Explicit types and constants

```tara
const cap: uint8 = 100
make score: uint8 = 70
score += 5
make label: String = "Progress"
make marker: char = 'π'
make fraction: float32 = float32(score) / float32(cap)
show(marker, " ", label, " ", fraction)
```

```text
π Progress 0.75
```

`make` permits reassignment. `const` binds a value once, including when
the initializer is computed at runtime. Collection owners and views use
`make`. `+=`, `-=`, `*=`, `/=` and `%=` read the old value of a variable,
apply the operation and assign the result. The right side runs once.

| Type | Width and range |
| --- | --- |
| `int8`, `int16`, `int32`, `int64`, `int128` | Signed, from −2ⁿ⁻¹ to 2ⁿ⁻¹−1 for n bits |
| `uint8`, `uint16`, `uint32`, `uint64`, `uint128` | Unsigned, from 0 to 2ⁿ−1 for n bits |
| `float32`, `float64` | IEEE 754 binary32 and binary64 |
| `char` | One Unicode scalar in single quotes, including `'π'` or `'🎉'` |

`byte` is an alias for `uint8`. Unannotated integers default to `int`
(`int64`) and decimal literals to `float` (`float64`). A character supports
`\n`, `\r`, `\t`, `\\`, `\'` and `\"` escapes. Use double quotes for strings.

### Checked conversions

A literal takes its width from a typed binding, argument, return or nearby
operand of the same numeric family. For example, `score += 5` uses unsigned
8-bit addition. `make x: uint8 = 256` fails before execution with `E4006`.
Overflow during arithmetic stops the program. Unsigned values cannot be
negated. Arithmetic and ordering on distinct widths require an explicit
conversion. Equality distinguishes different numeric types.

```tara
make wide: int64 = 200
make small = uint8(wide)
show(int32(small) + 100)
```

```text
300
```

Change `wide` to 300 and the conversion fails at runtime. Converting a float
to an integer requires a finite whole value in range. Conversions to floats
can round. `float32` rounds after each operation and rejects non-finite
results. Typed constants use their declared byte widths in bytecode.
TVM uses uniform register slots. [Array payloads](collections.md#memory-per-element) use the element width.

## Strings and output

Use double quotes. The `+` operator joins two strings. Pass mixed types as
separate arguments to `show`. It evaluates arguments in order, prints
them without inserting spaces and writes one final newline. `show()`
writes a blank line. It is a statement, so it cannot be assigned to a variable.

```tara
make city = "Riyadh"
make label = "City " + city
show(label, " #", 1)
show()
show(true, " / ", false, " / ", nil)
show("A quote \" and a backslash \\")
show("first\nsecond")
```

```text
City Riyadh #1

true / false / nil
A quote " and a backslash \
first
second
```

| Escape | Character |
| --- | --- |
| `\n` | Line feed |
| `\t` | Tab |
| `\r` | Carriage return |
| `\"` | Double quote |
| `\\` | Backslash |

Other escapes preserve both characters. For example, `"\q"` contains a
backslash and the letter q. Use doubled backslashes for Windows paths
because a sequence such as `\t` has a special meaning. A literal can also
contain actual line breaks. Leading spaces inside the quotes are data.

```tara
make message = "one
two"
show(message)
show("C:\\temp\\notes")
```

```text
one
two
C:\temp\notes
```

Assigning an immutable string leaves both bindings usable. Concatenation
creates a new string. For repeated appends and byte ranges, use
[owned text](collections.md#utf-8-text).

## Arithmetic

```tara
show(2 + 3 * 4, " vs ", (2 + 3) * 4)
show(7 / 2, " vs ", 7 / 2.0)
show(-7 / 3, " remainder ", -7 % 3)
show(3 + 0.5, " and ", 5.5 % 2)
```

```text
14 vs 20
3 vs 3.5
-2 remainder -1
3.5 and 1.5
```

- `+`, `-`, `*`, `/` and `%` perform addition, subtraction,
  multiplication, division and remainder. Unary `-` negates a number.
- With two integers, division truncates toward zero. The remainder has
  the sign of the dividend when it is nonzero. Integer overflow stops
  execution, including negation of the minimum integer.
- For the default `int` and `float` types, mixed arithmetic or ordering converts the
  integer operand to a float. This can round large integers. To request
  fractional division, make at least one operand a float **before** dividing.
- Division and remainder by zero stop execution for every numeric type.
  A float with a whole value can print without a decimal point.

## Comparisons and logic

Use `==` to test equality and `!=` to test inequality. Equality distinguishes
integer and floating-point values, even when ordering treats them as equal.
String equality compares content. The ordering operators `<`, `<=`, `>` and
`>=` accept numbers. Compare collection elements or lengths individually.

```tara
show(1 == 1.0, " ", 1 <= 1.0)
show("Ta" + "ra" == "Tara")
make age = 19
show(age >= 18 and age < 21)
show(!(age == 18) && true)
```

```text
false true
true
true
true
```

`and` and `&&` are equivalent. So are `or` and `||`. Use `!` for logical
negation. Every operand must be Boolean. Write a range as two comparisons
joined by `and`. In `1 < n < 10` the first comparison produces a Boolean,
which cannot be ordered against `10`.

### Short-circuit evaluation

The right side of `and` runs only if the left side is true. The right
side of `or` runs only if the left side is false. Put a safety check first.

```tara
make divisor = 0
show(divisor != 0 and 10 / divisor > 1)
show(divisor == 0 || 10 / divisor <= 1)
```

```text
false
true
```

Both divisions are skipped. Tara still resolves names and checks types on
both sides. For example, `true or 42` fails because `42` has type `int`.

## Assignment as an expression

Scalar assignment produces the stored value. Chained assignments group from
the right. Ordinary binary operators at the same precedence group from the
left. The [precedence table](reference.md#operator-precedence) lists every level.

```tara
make x = 0
make y = 1
x = y = 5
show(x, " ", y)
show(x, " ", x = 8, " ", x)
```

```text
5 5
5 8 8
```

The second `show` reads the old value, updates `x` and then reads its new
value. Only a name can appear on the left of `=`. Use `set` for an array
element. [Assigning an owned collection](collections.md#move-or-copy)
transfers ownership and produces `nil`.

[Next → Control flow and scope](control-flow.md)
