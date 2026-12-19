[Guide](README.md) / Enum payloads, options and errors

# Handling missing values and errors

A missing sensor reading can be routine. A reading of 130 percent tells
you something went wrong. Tara lets the return type communicate that
difference to callers.

| What the caller needs | Return type | Cases |
| --- | --- | --- |
| A value if one exists | `Option<T>` | `Some(value)` or `None` |
| A value or an explanation | `Result<T>` | `Ok(value)` or `Err(message)` with a `String` message |
| A value or a specific kind of failure | `Result<T, E>` | `Ok(value)` or `Err(error)` of type `E` |
| Confirmation that an operation succeeded | `Result<void>` | `Ok()` or `Err(message)` |

## Follow a battery reading

Run `Tara run examples/results.tara`. The first call prints a percentage.
The second has no sample to check. In the third, `?` returns the error
before `display` can print a misleading battery level.

```tara
enum Reading { Missing, Sample(int) }

func sample(reading: Reading): Option<int> {
    match reading {
        Reading.Missing => { return None }
        Reading.Sample(value) => { return Some(value) }
    }
}

func percentage(value: int): Result<int> {
    if (value < 0 or value > 100) { return Err("outside 0 to 100") }
    return Ok(value)
}

func display(reading: Reading): Result<void> {
    match sample(reading) {
        Some(value) => {
            make level = percentage(value)?
            show("Battery ", level, "%")
        }
        None => { show("No reading") }
    }
    return Ok()
}

func report(reading: Reading) {
    match display(reading) {
        Ok() => {}
        Err(message) => { show("Invalid reading, ", message) }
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

## Pass a failure back to the caller

Use `match` when you need to handle a missing value or change an error.
Use `?` when the caller should receive the same failure. The operand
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

The function must declare a compatible return type. `Option` passes
back `None`. `Result` passes back `Err` with the same error type. The
success type can change, as it does from `int` to `void` in `display`.
For a `Result<void>` call, write `save()?` as a statement. Runtime traps
such as out-of-bounds access still stop execution.

## Choose a specific error type

```tara
enum Problem { Empty, Negative }
func validate(n: int): Result<void, Problem> {
    if (n == 0) { return Err(Problem.Empty) }
    if (n < 0) { return Err(Problem.Negative) }
    return Ok()
}
match validate(-1) {
    Ok() => { show("valid") }
    Err(problem) => { show(problem) }
}
```

```text
Negative
```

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
`Option<T>` and `Result<T, E>`. In 0.13, payloads cannot contain borrowed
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
