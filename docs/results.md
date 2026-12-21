[Guide](README.md) / Enum payloads, options and errors

# Handling missing values and errors

## Handle an error here

A function that returns `int throws` can give you an integer or report an
error. Use `return` for a successful answer and `throw` for a failure.

```tara
func divide(total: int, count: int): int throws {
    if (count == 0) {
        throw "Cannot divide by zero"
    }
    return total / count
}

func report(count: int) {
    try divide(12, count) as answer {
        show("Answer = ", answer)
    } catch message {
        show(message)
    }
}

report(3)
report(0)
```

```text
Answer = 4
Cannot divide by zero
```

`try` evaluates the call once. On success, `answer` is an integer
available inside the first block. On failure, only the `catch` block
runs and `message` holds the error. Each name belongs to its own block.
Write `catch { ... }` if you do not need the message.

## Pass the error to the caller

Inside a function marked `throws`, use `try` before a call to take its
success value. If the call fails, the current function immediately returns
the same error. The remaining statements do not run. The caller must
accept the same error type.

```tara
func checkAge(age: int): int throws {
    if (age < 0) { throw "Age cannot be negative" }
    return age
}

func printAge(age: int): void throws {
    make years = try checkAge(age)
    show("Age = ", years)
}

try printAge(21) catch message { show(message) }
try printAge(-1) catch message { show(message) }
```

```text
Age = 21
Age cannot be negative
```

A `void throws` function succeeds when it reaches the end or executes a
bare `return`. Use `try call() catch message { ... }` when you only need
to act on failure. That form also lets you discard a successful value.

`try` works on a named result or a single call, including a method or
imported function. It binds before arithmetic and respects short-circuit
evaluation. The handler covers that result only. Runtime traps such as
out-of-bounds access still stop execution.

## Choose between missing and invalid data

A missing sensor reading can be routine. A reading of 130 percent tells
you something went wrong.

| What the caller needs | Function signature | How to respond |
| --- | --- | --- |
| A value if one exists | `: Option<int>` | Match `Some(value)` or `None` |
| A value or an explanation | `: int throws` | Catch a `String` message |
| A value or a specific error type | `: int throws Problem` | Catch a `Problem` value |
| Confirmation of success | `: void throws` | Handle failure with `catch` |

## Follow a battery reading

Run `Tara run examples/results.tara`. The first call prints a percentage.
The second has no sample to check. In the third, `try` returns the error
before `display` can print a misleading battery level.

```tara
enum Reading { Missing, Sample(int) }

func sample(reading: Reading): Option<int> {
    match reading {
        Reading.Missing => { return None }
        Reading.Sample(value) => { return Some(value) }
    }
}

func percentage(value: int): int throws {
    if (value < 0 or value > 100) {
        throw "outside 0 to 100"
    }
    return value
}

func display(reading: Reading): void throws {
    match sample(reading) {
        Some(value) => {
            make level = try percentage(value)
            show("Battery ", level, "%")
        }
        None => { show("No reading") }
    }
}

func report(reading: Reading) {
    try display(reading) catch message {
        show("Invalid reading, ", message)
    }
}

report(Reading.Sample(75))
report(Reading.Missing)
report(Reading.Sample(130))
```

```text
Battery 75%
No reading
Invalid reading, outside 0 to 100
```

## Define a case with data

In `Reading.Sample(75)`, `Sample` selects the variant and `75` is its
payload. Each variant can carry one value. Use a struct for several
related fields. Declare the type before constructing a case.

`match` evaluates its subject once. Each arm gets its own block. In
`Reading.Sample(value)` the fresh name `value` has type `int` and is
visible only there. Write `Reading.Sample(_)` to ignore the number, or
use a final `_` to cover all remaining cases. Repeated cases and
incomplete matches are compile errors. Use a match to print or compare
the contents of a payload enum. [Plain enums](records.md#match-every-possibility)
retain direct printing and equality.

## Pass a missing value back to the caller

Use `match` to handle a missing value locally. Use `?` when the caller
should receive `None`. The operand
runs once. On success, the expression gives you the payload. On failure,
the function returns immediately and releases its locals. `?` binds
before arithmetic and respects short-circuit evaluation.

```tara
func double(value: Option<int>): Option<int> {
    return Some(value? * 2)
}

match double(Some(21)) {
    Some(n) => { show(n) }
    None => { show("missing") }
}
match double(None) {
    Some(n) => { show(n) }
    None => { show("missing") }
}
```

```text
42
missing
```

The function must return an `Option`. The `try` spelling is for
`Result` values. Use `match` to decide which error to report when
a value is missing.

## Choose a specific error type

```tara
enum Problem { Empty, Negative }
func validate(n: int): void throws Problem {
    if (n == 0) { throw Problem.Empty }
    if (n < 0) { throw Problem.Negative }
}

try validate(-1) catch problem {
    show(problem)
}
```

```text
Negative
```

## Store or match a Result directly

Tara represents a checked failure as an ordinary value. Calling a
`throws` function without `try` gives you its full `Result`. Store it,
pass it to a function, or inspect it with `match`. The explicit forms
still work, so existing libraries can use either spelling.

| Readable form | Explicit form |
| --- | --- |
| `: int throws` | `: Result<int>` |
| `: int throws Problem` | `: Result<int, Problem>` |
| `: void throws` | `: Result<void>` |
| `return value` inside a throwing function | `return Ok(value)` |
| `throw message` | `return Err(message)` |
| `make n = try read()` | `make n = read()?` |

```tara
func price(): int throws {
    return 12
}

make saved: Result<int> = price()
match saved {
    Ok(value) => { show(value) }
    Err(message) => { show(message) }
}
```

```text
12
```

A function written with `Result<T>` returns explicit `Ok` or `Err`
values. A function written with `throws` wraps ordinary returns for you.
Both spellings use the same tag tests and early returns on TVM. No
exception stack or additional runtime library is needed.

`Some(1)` infers `Option<int>`. `Ok(1)` infers `Result<int, String>`.
For `None` and `Err`, give the compiler a success type through a binding,
parameter or return annotation. A type annotation also selects a numeric
width for a literal inside a constructor.

```tara
make missing: Option<byte> = None
make retry: Result<int32> = Err("try again")
make packet: Option<byte> = Some(255)
match packet { Some(n) => { show(n) } None => {} }
```

```text
255
```

```tara
make missing = None
```

**Expected error** `E4601`. Add a type such as `Option<int>`.

```tara
func wrong(value: Option<int>): Result<int> {
    return Ok(value?)
}
```

**Expected error** `E4602`. Match `None` and choose an error message,
or change the function to return `Option<int>` and use `Some(value?)`.

## Ownership and cost

Payloads can be scalars, strings, plain enums, structs, class references,
weak references, owned arrays or `Text`. You can use type parameters in
`Option<T>` and `Result<T, E>`. In 0.17, payloads cannot contain borrowed
views, functions or another payload enum. Struct and class fields cannot
store payload enums.

If any case can own a buffer, the entire type follows move rules.
Packing transfers ownership. Matching consumes the owner even if you
ignore the payload. An extracted buffer belongs to the arm and can be
returned or moved again. Copyable cases keep their ordinary value or
reference semantics.

TVM keeps numbers and tags in the existing slot. Strings share their
storage and buffers move without copying elements. A struct or reference
payload uses an extra reference-counted allocation. See [TBC 1.7](bytecode.md#tbc-17-extension).

To measure the cost locally, run these commands at the repository root.

```sh
cargo test --locked --release --test allocations result_propagation -- --nocapture
cargo build --locked --release
python3 ci/dispatch.py --results --rounds 5
```

On a 64-bit Linux test host the slot stayed at 24 bytes. For both
`Ok(int)` and `Err(String)` loops, one and 100,000 iterations each used
four heap allocations and 880 peak live bytes inside `execute`. This
excludes compilation, loading and verification. The separate timing
test compares equivalent `match` and `?` functions, checks their output,
and includes startup, loading and verification. Results vary by host.
