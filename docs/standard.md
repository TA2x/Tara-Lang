[Guide](README.md) / Standard library · [Native packages](native.md) · [Commands](tools.md)

# Tara standard library

Save this as `hello.tara` and run `Tara run hello.tara` with
[Tara 0.21.0](README.md#start-here). Enter a name and press Enter.

```text
import IO

try IO.Input("Your name: ") as name {
    show("Hello, ", name, "!")
} catch message {
    show(message)
}
```

```text
Your name: Taha
Hello, Taha!
```

The terminal echoes `Taha`. `IO.Input` returns the answer as a `String`.
The success block names it `name`. If the terminal closes first, `catch`
receives `End of input` instead. To save validated input, follow the
[scorebook tutorial](scorebook.md).

| Task | Module | Try |
| --- | --- | --- |
| Ask a question or write without a newline | [IO](#io) | `IO.Input("Name: ")` |
| Read or save UTF-8 files | [File](#file) | `File.Read("notes.txt")` |
| Process items on demand | [Iter](#iter) | `Iter.Take(source, 3)` |
| Make and process arrays | [Collections](#collections) | `Collections.Range(1, 6)` |
| Convert or search text | [Strings](#strings) | `Strings.Trim(" Hello ")` |
| Compare, round or calculate | [Math](#math) | `Math.Clamp(120, 0, 100)` |
| Read JSON and edit objects | [JSON and Dict](network.md#json-and-dict) | `JSON.Parse(source)` |
| Open a socket | [TCP and UDP](network.md#tcp-and-udp) | `UDP.Bind("127.0.0.1:0")` |
| Send or receive a web request | [HTTP](network.md#http) | `HTTP.Get(url)` |
| Store rows locally | [SQLite](network.md#sqlite) | `SQLite.Open(":memory:")` |
| Test a program | [Testing](#test-your-project) | `Testing.Equal(actual, expected)` |

[Updating older code](#updating-older-code) · [Limits](#limits-and-failures) ·
[Performance measurements](#reproduce-the-measurements)

## Imports and signatures

All thirteen modules ship with Tara. They need no download, manifest, trust
approval or separate runtime library. Write imports first. Names are
case-sensitive. Use `import Math` to call `Math.Clamp` or
`from Math import Clamp` to call `Clamp` directly.

```tara
from Strings import Trim, Upper
from Collections import Range, Sum
import Math

make scores = Range(1, 6)
show(Upper(Trim(" team ")), " scored ", Sum(scores))
show(Math.Clamp(110, 0, 100))
```

```text
TEAM scored 15
100
```

Choose a short name with `as`. A file named `Math.tara` in the entry
directory takes priority over the bundled `Math`. This also matters for
`math.tara` on a case-insensitive filesystem. Use the lowercase `std.`
prefix to request a bundled module explicitly.

```tara
import std.Math as M
from std.Strings import Upper as Capitalize
import IO as Terminal

Terminal.Write(Capitalize("limit") + " = ")
show(M.Max(12, 8))
```

```text
LIMIT = 12
```

You can also write `from IO import Input as Ask`. Two functions named
`Contains` can coexist as `Strings.Contains` and `Collections.Contains`.
Only imported names are in scope. Imports in another file stay there.
Read [modules](modules.md) for dotted paths, visibility and name conflicts.

The tables put the module before each member. Arguments are positional.
`: void` means the function performs an action. `throws` adds a checked
`String` error. With no `try`, a throwing call returns a `Result`.
Use `try call() as value { … } catch message { … }` to handle it. Inside
a throwing function, `make value = try call()` passes errors to the caller.
See [checked errors](results.md) for matching a stored result.

## IO

Open [IO.tara](../stdlib/IO.tara) to see `Input` call `Write` and `ReadLine`.
The [implementation guide](../stdlib/README.md) follows each declaration
through the compiler to its TVM service.


| Signature | Behavior |
| --- | --- |
| `IO.Input(message: String): String throws` | Write the prompt verbatim, then call `ReadLine`. Include any trailing space yourself. |
| `IO.ReadLine(): String throws` | Flush pending output and read one UTF-8 line from standard input. |
| `IO.Write(value: String): void` | Write one string to standard output with no automatic newline or flush. Use `"\n"` for a line ending. |

Use the built-in `show` for multiple values or a trailing newline.
`IO.Write` takes one `String`. Use `Strings.FromInt` to format an integer.

```tara
import IO
import Strings

IO.Write("Score: ")
IO.Write(Strings.FromInt(42))
show(" points")
```

```text
Score: 42 points
```

`IO.ReadLine()` is useful for piped input because it adds no prompt.
A final line without a newline is accepted. LF and CRLF are stripped.
Spaces, tabs and a lone final carriage return are preserved.
A blank line returns `""`. Use `Strings.Trim` if whitespace is irrelevant.

| Input | Outcome |
| --- | --- |
| Stream already closed | `End of input` |
| Invalid UTF-8 | `Input is not valid UTF-8` |
| More than 1 MiB of line content, or more than the remaining string budget | `Line exceeds the input limit`. The reader consumes the rejected line before the next call. |

These input errors are catchable. A failed output operation can stop
execution. A prompt is ordinary visible text and input is not masked.

## File

Run the [notes example](../examples/standard/notes.tara) with
`Tara run examples/standard/notes.tara`. It appends one line to
`notes.txt` in your working directory and prints all saved notes.
Use a scratch directory if you already have a file with that name.

```text
import IO
import File
from Strings import Trim

func saveNote(): void throws {
    make note = try IO.Input("Note: ")
    try File.Append("notes.txt", Trim(note) + "\n")
    make notes = try File.Read("notes.txt")
    IO.Write(notes)
}

try saveNote() catch message {
    show(message)
}
```

`try` inside the function passes a failure back to the caller. The last
line handles any failure in one place. See [checked errors](results.md).

| Signature | Behavior |
| --- | --- |
| `File.Read(path: String): String throws` | Read the entire file as UTF-8, keeping whitespace and line endings. An empty file returns `""`. |
| `File.Write(path: String, value: String): void throws` | Write a temporary file in the destination directory, then replace or create the destination. Existing contents are replaced, including when `value` is empty. |
| `File.Append(path: String, value: String): void throws` | Append exactly the supplied bytes, creating a missing file. A failed append can leave partial output. |
| `File.Exists(path: String): bool` | Check whether the path resolves to a regular file. Missing files, rejected paths and metadata errors return `false`. A subsequent read can still fail. |

Run the following in a scratch directory. It **replaces** `tara-example.txt`.

```tara
import File

func save(): void throws {
    try File.Write("tara-example.txt", "one")
    try File.Append("tara-example.txt", " + two")
    show(File.Exists("tara-example.txt"))
    show(try File.Read("tara-example.txt"))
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

## Collections

Use a named array or view. `Sum` and `Contains` leave ownership with you.
`Sort` and `Reverse` change the original elements. A mutable view restricts
the change to one range. A shared view prevents mutation while it is live.

```tara
import Collections as c

make scores: Array<int32> = array(8, 6, 1, 4, 9)
make middle = view_mut(scores, 1, 4)
c.Sort(middle)
show(scores)
show(c.Sum(scores))
show(c.Contains(scores, 6))
c.Reverse(scores)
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
| `Collections.Range(stop: int): Array<int>` | Starts at zero. `Range(3)` gives `[0, 1, 2]`. |
| `Collections.Range(start: int, stop: int): Array<int>` | Consecutive integers up to the exclusive stop. Empty if start ≥ stop. Materialized arrays take 8 bytes per element. |
| `Collections.Sum(Collections.Range(start, stop)): int` | [Fused range sum](performance.md#sum-a-range-without-an-array) in constant time and space. A single bound starts at zero. |
| `Collections.Sum(values): T` | One pass over numeric elements. Preserves width. Empty input gives zero. Integer overflow stops execution at the offending addition. |
| `Collections.Contains(values, item: T): bool` | Linear search for a matching element, stopping at the first match. The item must have the element type. |
| `Collections.Reverse(values): void` | Reverse the selected range in place in linear time. |
| `Collections.Sort(values): void` | Sort ascending in place. Unstable, worst-case O(n log n). Floats use total order. Booleans place `false` first. |

```tara
from Collections import Range, Sum

make empty = Range(-2)
make offsets = Range(-2, 3)
show(empty, " total ", Sum(empty))
show(offsets)
```

```text
[] total 0
[-2, -1, 0, 1, 2]
```

```tara
import Collections
make bytes: Array<byte> = array(255, 1)
show(Collections.Sum(bytes))
```

**Runtime error** `overflow`. The number 256 cannot fit in one byte.

To add many bytes into a wider result, choose a wider input or convert
each value in a loop. `Sum` does not silently widen `uint8`.
See [packed arrays and ownership](collections.md) for storage, cloning
and the lifetime of a view.

## Iter

An iterator is a function with no arguments. Calling it returns `Some(item)`
or `None` at the end. A `for item in source` loop evaluates the source
once and calls it until it returns `None`. The variable lives inside the
loop body. See the [Tara implementation](../stdlib/Iter.tara).

```tara
import Iter

make evens = Iter.Filter(Iter.Range(1, 1000000000), n => n % 2 == 0)
make squares = Iter.Map(evens, n => n * n)
for value in Iter.Take(squares, 3) {
    show(value)
}
show(Iter.Fold(Iter.Range(1, 6), 1, (a, b) => a * b))
```

```text
4
16
36
120
```

The loop asks for three squares. `Filter` only examines integers 1 through 6.
The separate `Fold` starts at 1 and multiplies by each value from 1 to 5.

| Call | Behavior |
| --- | --- |
| `Iter.Range(start: int, stop: int)` | Produce increasing integers from `start` up to but excluding `stop`. Empty if `start >= stop`. |
| `Iter.From(values: Array<int>)` | Move an integer array into a cursor. Use `clone(values)` to keep a separate array. |
| `Iter.Map(source, transform)` | Apply the callback once per requested item. The output type may change. |
| `Iter.Filter(source, accept)` | Pull until the predicate returns `true` or the source ends. |
| `Iter.Take(source, count: int)` | Pull at most `count` items. Zero or negative counts consume nothing. |
| `Iter.Fold(source, initial, combine)` | Call `combine(accumulator, item)` in order. An empty source returns `initial`. |
| `Iter.Count(source): int` | Consume and count the remaining items. |
| `Iter.Sum(source): int` | Add the remaining integers. An empty source gives zero. Integer overflow traps. |
| `Iter.Collect(source): Array<int>` | Consume the remaining integers and store them in a new array. |

The first five calls return iterators. The last four consume their input.
Aliases share progress. Use `Collections.Range` when you need a reusable
array immediately. Use `Iter.Range` to generate values on demand.

```tara
import Iter

make source = Iter.From(array(10, 20, 30, 40))
make alias = source
show(Iter.Collect(Iter.Take(source, 2)))
show(Iter.Sum(alias))
show(Iter.Count(source))
```

```text
[10, 20]
70
0
```

You can write your own source. Return `None` on every call after exhaustion.

```tara
func Countdown(n: int) {
    func Next(): Option<int> {
        if (n <= 0) { return None }
        n -= 1
        return Some(n + 1)
    }
    return Next
}

for item in Countdown(3) {
    show(item)
}
```

```text
3
2
1
```

The [allocation test](../tests/allocations.rs) filters a billion-value
range, multiplies by a captured factor and sums a limited prefix. On
Linux x86-64, taking 1 or 10,000 results used 12 allocations and peaked at
2,816 live heap bytes in both runs. This measures TVM execution only.
Collecting items or allocating inside the callback changes the cost.
Reproduce it with `cargo test --locked --release --test allocations lazy_pipeline -- --nocapture`.

## Strings

```tara
import Strings as s

show(s.Length("π"), " character, ", s.ByteCount("π"), " bytes")
show(s.Upper("Straße"))
try s.ParseInt(" 42 ") as score {
    show("Total " + s.FromInt(score + 1))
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
| `Strings.Trim(value: String): String` | Remove surrounding Unicode whitespace. Internal spaces stay intact. |
| `Strings.Upper(value: String): String` | Convert to uppercase with Unicode rules. A single character can expand into several. |
| `Strings.Lower(value: String): String` | Convert to lowercase with Unicode rules. |
| `Strings.ByteCount(value: String): int` | Return the stored UTF-8 byte length in constant time. |
| `Strings.Length(value: String): int` | Count Unicode scalar values in one pass. A displayed character may contain several scalars. |
| `Strings.Contains(value: String, part: String): bool` | Find an exact substring anywhere in the value. |
| `Strings.StartsWith(value: String, prefix: String): bool` | Check the beginning of the value. |
| `Strings.EndsWith(value: String, suffix: String): bool` | Check the end of the value. |
| `Strings.ParseInt(value: String): int throws` | Trim, then parse decimal digits with an optional leading `+` or `-`. Accepts −9,223,372,036,854,775,808 through 9,223,372,036,854,775,807. |
| `Strings.FromInt(value: int): String` | Format a signed 64-bit integer in decimal without padding. |

The three search functions are case-sensitive and accept an empty search
string. They do no Unicode normalization. For an ASCII filename, you can
normalize the case first.

```tara
import Strings as S

make path = S.Lower(S.Trim("  Logs/May.TXT "))
show(path)
show(S.StartsWith(path, "logs/"), " ", S.EndsWith(path, ".txt"))
show(S.Contains(path, "May"))
try S.ParseInt("1_000") as value { show(value) } catch error { show(error) }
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

## Math

```tara
from Math import Sqrt, Pow

try Sqrt(144) as root { show(root) } catch message { show(message) }
try Pow(2, 8) as value { show(value) } catch message { show(message) }
try Sqrt(-1) as value { show(value) } catch message { show(message) }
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
| `Math.Pi: float` | π, initialized from `3.141592653589793`. |
| `Math.E: float` | Euler's number, initialized from `2.718281828459045`. |
| `Math.Min<T: Number>(a: T, b: T): T` | Return `a` if `a < b`, else `b`. |
| `Math.Max<T: Number>(a: T, b: T): T` | Return `a` if `a > b`, else `b`. |
| `Math.Clamp<T: Number>(value: T, low: T, high: T): T` | Limit to the inclusive interval using `Min(Max(value, low), high)`. Supply `low <= high`. Reversed bounds return `high` for ordinary finite inputs. |
| `Math.Abs(value: float): float` | Absolute value. |
| `Math.Floor(value: float): float` | Round down toward negative infinity. |
| `Math.Ceil(value: float): float` | Round up toward positive infinity. |
| `Math.Round(value: float): float` | Round to nearest, with ties away from zero. |
| `Math.Sqrt<T: Number>(value: T): float throws` | Square root. A negative input gives `Square root requires a nonnegative number`. |
| `Math.Pow<T: Number, U: Number>(base: T, exponent: U): float throws` | Raise the base to the exponent. A non-finite result gives `Power has no finite real result`. |

```tara
import Math as M

show(M.Min(3, 8), " ", M.Max(3, 8), " ", M.Clamp(12, 0, 10))
show(M.Abs(-2.5), " ", M.Floor(-2.5), " ", M.Ceil(-2.5), " ", M.Round(-2.5))
show(M.Pi > 3.14, " ", M.E < 2.72)
try M.Pow(-1, 0.5) as value { show(value) } catch message { show(message) }
```

```text
3 8 10
2.5 -3 -2 -3
true true
Power has no finite real result
```

`Sqrt` and `Pow` convert arguments to `float64`. Large integers can
lose precision. The last digits of floating-point calculations can vary
by platform. Use a tolerance such as `Math.Abs(actual - expected) < 0.000001`
in tests where this matters.

## Test your project

Place a file named `scores_test.tara` beside the module it imports.

```tara
from Testing import Equal, Expect
from Collections import Range, Reverse, Sum

make scores = Range(1, 6)
Equal(Sum(scores), 15)
Reverse(scores)
Expect(get(scores, 0) == 5, "The highest score should come first")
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
| `Testing.Equal<T>(actual: T, expected: T): void` | Require two values of the same comparable type to be equal. A mismatch prints both values and fails with `values differ`. |
| `Testing.Expect(condition: bool, message: String): void` | Pass for `true`. Fail with the supplied message for `false`. |
| `Testing.Fail(message: String): void` | Always fail. Useful for an unexpected branch in a test. |

```tara
import Testing
import Strings

try Strings.ParseInt("oops") as number {
    Testing.Fail("Bad input was accepted")
} catch message {
    Testing.Equal(message, "Expected a signed 64-bit integer")
}
show("Invalid input was rejected")
```

```text
Invalid input was rejected
```

```tara
import Testing
Testing.Expect(false, "Missing record")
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
| `output limit exceeded` | The default 16 MiB budget includes `show`, `IO.Write`, prompts and file writes. Reduce output, including repeated file writes. |
| `string limit exceeded` | New strings, including file input and errors, share a cumulative 64 MiB budget. Avoid repeated concatenation or reading the same file in a loop. |
| `instruction limit exceeded` | Check loop termination and input sizes. See [TVM limits](bytecode.md#validation-and-limits) for fuel charges. |

A checked library error can be handled in Tara. Runtime resource
exhaustion, overflow and failed assertions can stop execution. See
[implementation limits](reference.md#implementation-limits) for details.

## Updating older code

Tara 0.17 restores PascalCase for standard library names. If you used 0.15.2 or 0.16, replace `io.input` with `IO.Input`, `io.readline` with `IO.ReadLine` and `strings.parseint` with `Strings.ParseInt`. The table also covers 0.15.0 names. Update import
paths, selective imports, qualified calls and references to imported
constants. In each row, the old and new members are listed in the same order.

| Old module | New module | Old members | New members |
| --- | --- | --- | --- |
| `console` | `IO` | `prompt`, `readLine`, `write` | `Input`, `ReadLine`, `Write` |
| `file` | `File` | `read`, `write`, `append`, `exists` | `Read`, `Write`, `Append`, `Exists` |
| `math` | `Math` | `pi`, `e`, `min`, `max`, `clamp`, `abs`, `floor`, `ceil`, `round`, `sqrt`, `pow` | `Pi`, `E`, `Min`, `Max`, `Clamp`, `Abs`, `Floor`, `Ceil`, `Round`, `Sqrt`, `Pow` |
| `strings` | `Strings` | `trim`, `upper`, `lower`, `byteCount`, `length`, `contains`, `startsWith`, `endsWith`, `parseInt`, `fromInt` | `Trim`, `Upper`, `Lower`, `ByteCount`, `Length`, `Contains`, `StartsWith`, `EndsWith`, `ParseInt`, `FromInt` |
| `collections` | `Collections` | `range`, `sum`, `contains`, `reverse`, `sort` | `Range`, `Sum`, `Contains`, `Reverse`, `Sort` |
| `testing` | `Testing` | `equal`, `expect`, `fail` | `Equal`, `Expect`, `Fail` |

- Change `import console` and `console.prompt("Name: ")` to `import IO` and
  `IO.Input("Name: ")`. A shorter migration for a selective import is
  `from IO import Input as prompt`. Existing calls to `prompt(...)` then work.
- Keep `std.` lowercase. For example, `import std.math as m` becomes
  `import std.Math as m` and `m.sqrt(4)` becomes `m.Sqrt(4)`.
- Built-ins such as `show`, `len`, `array`, `get`, `view` and `view_mut`
  keep their names. Your local modules, variables and aliases are yours to
  name. Avoid a blind search and replace across a project.
- The [native demo](native.md) exposes `NativeMath.Sqrt`,
  `Words.Uppercase` and `Words.ByteCount`. Keep the original package,
  manifest and ABI symbol names in native declarations.
- Build the updated compiler, select it in [VS Code](../editors/vscode/README.md)
  with extension 0.17.0, then run `Tara check app.tara` and `Tara test`
  if the project has tests. Rebuild changed sources with `Tara build app.tara`.
  [TBC 1.9](bytecode.md#tbc-19-extension) uses the same service IDs.
  Existing compiled programs can run on the new TVM without a source edit.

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
integers was 5.21 ms with `Sum` and 125.77 ms with a Tara loop using
`get`. Both included process startup, bytecode verification and range
construction. The benchmark checks both results. Times vary by machine.
