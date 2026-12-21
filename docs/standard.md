[Guide](README.md) / Standard library · [Native packages](native.md) · [Commands](tools.md)

# Tara standard library

Save this as `hello.tara` and run `Tara run hello.tara` with
[Tara 0.16.0](README.md#start-here). Enter a name and press Enter.

```text
import io

try io.input("Your name: ") as name {
    show("Hello, ", name, "!")
} catch message {
    show(message)
}
```

```text
Your name: Taha
Hello, Taha!
```

The terminal echoes `Taha`. `io.input` returns the answer as a `String`.
The success block names it `name`. If the terminal closes first, `catch`
receives `End of input` instead. To save validated input, follow the
[scorebook tutorial](scorebook.md).

| Task | Module | Try |
| --- | --- | --- |
| Ask a question or write without a newline | [io](#io) | `io.input("Name: ")` |
| Read or save UTF-8 files | [file](#file) | `file.read("notes.txt")` |
| Make and process arrays | [collections](#collections) | `collections.range(1, 6)` |
| Convert or search text | [strings](#strings) | `strings.trim(" Hello ")` |
| Compare, round or calculate | [math](#math) | `math.clamp(120, 0, 100)` |
| Test a program | [testing](#test-your-project) | `testing.equal(actual, expected)` |

[Updating older code](#updating-older-code) · [Limits](#limits-and-failures) ·
[Performance measurements](#reproduce-the-measurements)

## Imports and signatures

All six modules ship with Tara. They need no download, manifest, trust
approval or separate runtime library. Write imports first. Names are
case-sensitive. Use `import math` to call `math.clamp` or
`from math import clamp` to call `clamp` directly.

```tara
from strings import trim, upper
from collections import range, sum
import math

make scores = range(1, 6)
show(upper(trim(" team ")), " scored ", sum(scores))
show(math.clamp(110, 0, 100))
```

```text
TEAM scored 15
100
```

Choose a short name with `as`. A file named `math.tara` in the entry
directory takes priority over the bundled `math`. This also matters for
`Math.tara` on a case-insensitive filesystem. Use the lowercase `std.`
prefix to request a bundled module explicitly.

```tara
import std.math as m
from std.strings import upper as capitalize
import io as terminal

terminal.write(capitalize("limit") + " = ")
show(m.max(12, 8))
```

```text
LIMIT = 12
```

You can also write `from io import input as ask`. Two functions named
`contains` can coexist as `strings.contains` and `collections.contains`.
Only imported names are in scope. Imports in another file stay there.
Read [modules](modules.md) for dotted paths, visibility and name conflicts.

The tables put the module before each member. Arguments are positional.
`: void` means the function performs an action. `throws` adds a checked
`String` error. With no `try`, a throwing call returns a `Result`.
Use `try call() as value { … } catch message { … }` to handle it. Inside
a throwing function, `make value = try call()` passes errors to the caller.
See [checked errors](results.md) for matching a stored result.

## io

See [inside the standard library](../stdlib/README.md) to trace `io.input`
from the Tara source to the TVM code that writes the prompt and reads a line.

| Signature | Behavior |
| --- | --- |
| `io.input(message: String): String throws` | Write the prompt verbatim, then call `readline`. Include any trailing space yourself. |
| `io.readline(): String throws` | Flush pending output and read one UTF-8 line from standard input. |
| `io.write(value: String): void` | Write one string to standard output with no automatic newline or flush. Use `"\n"` for a line ending. |

Use the built-in `show` for multiple values or a trailing newline.
`io.write` takes one `String`. Use `strings.fromint` to format an integer.

```tara
import io
import strings

io.write("Score: ")
io.write(strings.fromint(42))
show(" points")
```

```text
Score: 42 points
```

`io.readline()` is useful for piped input because it adds no prompt.
A final line without a newline is accepted. LF and CRLF are stripped.
Spaces, tabs and a lone final carriage return are preserved.
A blank line returns `""`. Use `strings.trim` if whitespace is irrelevant.

| Input | Outcome |
| --- | --- |
| Stream already closed | `End of input` |
| Invalid UTF-8 | `Input is not valid UTF-8` |
| More than 1 MiB of line content, or more than the remaining string budget | `Line exceeds the input limit`. The reader consumes the rejected line before the next call. |

These input errors are catchable. A failed output operation can stop
execution. A prompt is ordinary visible text and input is not masked.

## file

Run the [notes example](../examples/standard/notes.tara) with
`Tara run examples/standard/notes.tara`. It appends one line to
`notes.txt` in your working directory and prints all saved notes.
Use a scratch directory if you already have a file with that name.

```text
import io
import file
from strings import trim

func saveNote(): void throws {
    make note = try io.input("Note: ")
    try file.append("notes.txt", trim(note) + "\n")
    make notes = try file.read("notes.txt")
    io.write(notes)
}

try saveNote() catch message {
    show(message)
}
```

`try` inside the function passes a failure back to the caller. The last
line handles any failure in one place. See [checked errors](results.md).

| Signature | Behavior |
| --- | --- |
| `file.read(path: String): String throws` | Read the entire file as UTF-8, keeping whitespace and line endings. An empty file returns `""`. |
| `file.write(path: String, value: String): void throws` | Write a temporary file in the destination directory, then replace or create the destination. Existing contents are replaced, including when `value` is empty. |
| `file.append(path: String, value: String): void throws` | Append exactly the supplied bytes, creating a missing file. A failed append can leave partial output. |
| `file.exists(path: String): bool` | Check whether the path resolves to a regular file. Missing files, rejected paths and metadata errors return `false`. A subsequent read can still fail. |

Run the following in a scratch directory. It **replaces** `tara-example.txt`.

```tara
import file

func save(): void throws {
    try file.write("tara-example.txt", "one")
    try file.append("tara-example.txt", " + two")
    show(file.exists("tara-example.txt"))
    show(try file.read("tara-example.txt"))
}

try save() catch message { show(message) }
```

```text
true
one + two
```

- Use a relative path such as `"data/notes.txt"`. Create `data` first.
  The CLI rejects empty names, absolute paths, `..` components, colons,
  symbolic links, directories as destinations and special files.
- Relative paths start in the directory from which you launch Tara or
  TVM. VS Code tasks start in the active file's directory. `Tara test`
  inherits its caller's working directory.
- A failed open or write reports the path and OS reason. A read can also
  fail with `File is not valid UTF-8` or `File exceeds the read limit`.
  The read cap is the smaller of 8 MiB and the remaining string budget.
  A file can grow beyond the read cap through repeated appends.
- Only run trusted programs. Path checks protect against mistakes.
  Another process can change a path during an operation. Use OS isolation
  for untrusted code. Checking, building and verifying do not run the program.

## collections

Use a named array or view. `sum` and `contains` leave ownership with you.
`sort` and `reverse` change the original elements. A mutable view restricts
the change to one range. A shared view prevents mutation while it is live.

```tara
import collections as c

make scores: Array<int32> = array(8, 6, 1, 4, 9)
make middle = view_mut(scores, 1, 4)
c.sort(middle)
show(scores)
show(c.sum(scores))
show(c.contains(scores, 6))
c.reverse(scores)
show(scores)
```

```text
[8, 1, 4, 6, 9]
28
true
[9, 6, 4, 1, 8]
```

In this table `T` stands for the element type. `values` denotes a named
`Array<T>` or compatible view. The two mutating operations require a
writable array or `view_mut`. A view's end index is exclusive. Once the
last use of `middle` is over, the example can access `scores` again.

| Call and result | Constraints and cost |
| --- | --- |
| `collections.range(stop: int): Array<int>` | Starts at zero. `range(3)` gives `[0, 1, 2]`. |
| `collections.range(start: int, stop: int): Array<int>` | Consecutive integers up to the exclusive stop. Empty if start ≥ stop. Allocates one 8-byte element per value. |
| `collections.sum(values): T` | One pass over numeric elements. Preserves width. Empty input gives zero. Integer overflow stops execution at the offending addition. |
| `collections.contains(values, item: T): bool` | Linear search for a matching element, stopping at the first match. The item must have the element type. |
| `collections.reverse(values): void` | Reverse the selected range in place in linear time. |
| `collections.sort(values): void` | Sort ascending in place. Unstable, worst-case O(n log n). Floats use total order. Booleans place `false` first. |

```tara
from collections import range, sum

make empty = range(-2)
make offsets = range(-2, 3)
show(empty, " total ", sum(empty))
show(offsets)
```

```text
[] total 0
[-2, -1, 0, 1, 2]
```

```tara
import collections
make bytes: Array<byte> = array(255, 1)
show(collections.sum(bytes))
```

**Runtime error** `overflow`. The number 256 cannot fit in one byte.

To add many bytes into a wider result, choose a wider input or convert
each value in a loop. `sum` does not silently widen `uint8`.
See [packed arrays and ownership](collections.md) for storage, cloning
and the lifetime of a view.

## strings

```tara
import strings as s

show(s.length("π"), " character, ", s.bytecount("π"), " bytes")
show(s.upper("Straße"))
try s.parseint(" 42 ") as score {
    show("Total " + s.fromint(score + 1))
} catch message {
    show(message)
}
```

```text
1 character, 2 bytes
STRASSE
Total 43
```

| Signature | Behavior |
| --- | --- |
| `strings.trim(value: String): String` | Remove surrounding Unicode whitespace. Internal spaces stay intact. |
| `strings.upper(value: String): String` | Convert to uppercase with Unicode rules. A single character can expand into several. |
| `strings.lower(value: String): String` | Convert to lowercase with Unicode rules. |
| `strings.bytecount(value: String): int` | Return the stored UTF-8 byte length in constant time. |
| `strings.length(value: String): int` | Count Unicode scalar values in one pass. A displayed character may contain several scalars. |
| `strings.contains(value: String, part: String): bool` | Find an exact substring anywhere in the value. |
| `strings.startswith(value: String, prefix: String): bool` | Check the beginning of the value. |
| `strings.endswith(value: String, suffix: String): bool` | Check the end of the value. |
| `strings.parseint(value: String): int throws` | Trim, then parse decimal digits with an optional leading `+` or `-`. Accepts −9,223,372,036,854,775,808 through 9,223,372,036,854,775,807. |
| `strings.fromint(value: int): String` | Format a signed 64-bit integer in decimal without padding. |

The three search functions are case-sensitive and accept an empty search
string. They do no Unicode normalization. For an ASCII filename, you can
normalize the case first.

```tara
import strings as s

make path = s.lower(s.trim("  Logs/May.TXT "))
show(path)
show(s.startswith(path, "logs/"), " ", s.endswith(path, ".txt"))
show(s.contains(path, "May"))
try s.parseint("1_000") as value { show(value) } catch error { show(error) }
```

```text
logs/may.txt
true true
false
Expected a signed 64-bit integer
```

A blank string, decimal point, thousands separator, underscore, hexadecimal
prefix or out-of-range integer also produces this error. `String` is
immutable. Trimming unchanged strings and converting unchanged ASCII
case reuse the input storage. For repeated edits, see [owned Text](collections.md#utf-8-text).

## math

```tara
from math import sqrt, pow

try sqrt(144) as root { show(root) } catch message { show(message) }
try pow(2, 8) as value { show(value) } catch message { show(message) }
try sqrt(-1) as value { show(value) } catch message { show(message) }
```

```text
12
256
Square root requires a nonnegative number
```

`T` and `U` represent numeric types. Repeated `T` parameters must agree.
`float` means `float64`. Use an explicit conversion such as `float(n)` for
an integer variable passed to a function that takes `float`.

| Signature or constant | Behavior |
| --- | --- |
| `math.pi: float` | π, initialized from `3.141592653589793`. |
| `math.e: float` | Euler's number, initialized from `2.718281828459045`. |
| `math.min<T: Number>(a: T, b: T): T` | Return `a` if `a < b`, else `b`. |
| `math.max<T: Number>(a: T, b: T): T` | Return `a` if `a > b`, else `b`. |
| `math.clamp<T: Number>(value: T, low: T, high: T): T` | Limit to the inclusive interval using `min(max(value, low), high)`. Supply `low <= high`. Reversed bounds return `high` for ordinary finite inputs. |
| `math.abs(value: float): float` | Absolute value. |
| `math.floor(value: float): float` | Round down toward negative infinity. |
| `math.ceil(value: float): float` | Round up toward positive infinity. |
| `math.round(value: float): float` | Round to nearest, with ties away from zero. |
| `math.sqrt<T: Number>(value: T): float throws` | Square root. A negative input gives `Square root requires a nonnegative number`. |
| `math.pow<T: Number, U: Number>(base: T, exponent: U): float throws` | Raise the base to the exponent. A non-finite result gives `Power has no finite real result`. |

```tara
import math as m

show(m.min(3, 8), " ", m.max(3, 8), " ", m.clamp(12, 0, 10))
show(m.abs(-2.5), " ", m.floor(-2.5), " ", m.ceil(-2.5), " ", m.round(-2.5))
show(m.pi > 3.14, " ", m.e < 2.72)
try m.pow(-1, 0.5) as value { show(value) } catch message { show(message) }
```

```text
3 8 10
2.5 -3 -2 -3
true true
Power has no finite real result
```

`sqrt` and `pow` convert arguments to `float64`. Large integers can
lose precision. The last digits of floating-point calculations can vary
by platform. Use a tolerance such as `math.abs(actual - expected) < 0.000001`
in tests where this matters.

## Test your project

Place a file named `scores_test.tara` beside the module it imports.

```tara
from testing import equal, expect
from collections import range, reverse, sum

make scores = range(1, 6)
equal(sum(scores), 15)
reverse(scores)
expect(get(scores, 0) == 5, "The highest score should come first")
show("Scores passed")
```

```text
Scores passed
```

Run `Tara test` from the project directory, or use `Tara test examples/standard`
in this repository. The runner finds `*_test.tara` and `test_*.tara`
directly in the selected directory and its `tests` subdirectory.
`Tara test path/to/file.tara` selects a single file regardless of its name.

| Signature | Behavior |
| --- | --- |
| `testing.equal<T>(actual: T, expected: T): void` | Require two values of the same comparable type to be equal. A mismatch prints both values and fails with `values differ`. |
| `testing.expect(condition: bool, message: String): void` | Pass for `true`. Fail with the supplied message for `false`. |
| `testing.fail(message: String): void` | Always fail. Useful for an unexpected branch in a test. |

```tara
import testing
import strings

try strings.parseint("oops") as number {
    testing.fail("Bad input was accepted")
} catch message {
    testing.equal(message, "Expected a signed 64-bit integer")
}
show("Invalid input was rejected")
```

```text
Invalid input was rejected
```

```tara
import testing
testing.expect(false, "Missing record")
```

**Runtime error** `assertion failed: Missing record`. The first failure
stops the current file. It cannot be caught with `try`. The runner
continues with the next file in sorted order and returns a nonzero exit
status if any file failed or no tests were found. The summary counts files.

Each file has its own process and runs on TVM with closed standard input.
File changes can persist between tests. Use separate data filenames and
keep terminal input outside functions under test. Put tests next to their
local modules if you need to import them. A file in `tests/` uses that
directory as its import root. See [a complete test suite](scorebook.md#test-both-outcomes-in-scores_testtara).

## Limits and failures

| Symptom | What to do |
| --- | --- |
| `E4701` or `E4703` | Check module spelling, local files and the public member's exact case. See the migration table below. |
| A function produces a `Result` instead of the expected value | Handle the success and error with `try … catch`. To pass the error on, declare `throws` and use `try` in an expression. |
| `E4100` or `E4102` during a sort | Pass a named array or writable view. Finish using any overlapping shared view before mutation. |
| `host input and file access are disabled` | The Rust embedding API disables these operations. Use the CLI for a trusted interactive program. |
| `output limit exceeded` | The default 16 MiB budget includes `show`, `io.write`, prompts and file writes. Reduce output, including repeated file writes. |
| `string limit exceeded` | New strings, including file input and errors, share a cumulative 64 MiB budget. Avoid repeated concatenation or reading the same file in a loop. |
| `instruction limit exceeded` | Check loop termination and input sizes. See [TVM limits](bytecode.md#validation-and-limits) for fuel charges. |

A checked library error can be handled in Tara. Runtime resource
exhaustion, overflow and failed assertions can stop execution. See
[implementation limits](reference.md#implementation-limits) for details.

## Updating older code

In 0.15.2 all standard module names, functions and constants are lowercase.
Change `IO.Input` or `console.prompt` to `io.input`. For every other
0.15.1 standard name, lowercase the **whole** identifier. Keep the word
boundaries as they are, without adding underscores.

| Module in 0.15.1 | Import now | Public members |
| --- | --- | --- |
| `IO` | `import io` | `input`, `readline`, `write` |
| `File` | `import file` | `read`, `write`, `append`, `exists` |
| `Math` | `import math` | `pi`, `e`, `min`, `max`, `clamp`, `abs`, `floor`, `ceil`, `round`, `sqrt`, `pow` |
| `Strings` | `import strings` | `trim`, `upper`, `lower`, `bytecount`, `length`, `contains`, `startswith`, `endswith`, `parseint`, `fromint` |
| `Collections` | `import collections` | `range`, `sum`, `contains`, `reverse`, `sort` |
| `Testing` | `import testing` | `equal`, `expect`, `fail` |

- Update imports and calls together. `import std.Math as m` becomes
  `import std.math as m` and `m.Sqrt(4)` becomes `m.sqrt(4)`.
- Multiword names change too. For example, `IO.ReadLine` becomes
  `io.readline` and `Strings.ParseInt` becomes `strings.parseint`.
  Use `from io import input as prompt` to keep older calls to `prompt(...)`.
- Types such as `String` and `Array<int>`, built-ins such as `show` and
  `len`, and user-defined names are unchanged. A local `math.tara` still
  wins over `import math`. Use `import std.math as math` to select the
  bundled version.
- The [native demo](native.md) exposes `nativemath.sqrt`, `words.uppercase`
  and `words.bytecount`. Keep external package names and ABI symbols
  exactly as the adapter defines them.
- Rebuild the compiler, select it in [VS Code](../editors/vscode/README.md)
  with extension 0.12.0 and run `Tara check app.tara`. Run `Tara test`
  if the project has tests. Rebuild edited sources with `Tara build app.tara`.
  The [TBC 1.9](bytecode.md#tbc-19-extension) service IDs are unchanged.
  Previously compiled programs still run on the new TVM.

## Reproduce the measurements

```sh
cargo build --release --locked
cargo test --release --locked --test allocations collection_algorithms -- --nocapture
python3 ci/standard_bench.py
```

On one Linux x86-64 run, one and 1,000 passes of reverse, sort, search
and sum on 1,024 integers both used three host allocations, one array
payload and 8,416 peak live heap bytes inside TVM execution. The test
excludes compilation and bytecode loading. All measured storage was released.

A separate seven-run median for constructing and summing a million
integers was 5.21 ms with `sum` and 125.77 ms with a Tara loop using
`get`. Both included process startup, bytecode verification and range
construction. The benchmark checks both results. Times vary by machine.
