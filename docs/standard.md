[Guide](README.md) / Standard library · [Native packages](native.md) · [Commands](tools.md)

# Tara standard library

Import a module and call a function. Tara includes six standard modules.
They need no downloads, manifest, build script or native trust grant.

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

A local `math.tara` wins for `import math`. Use `import std.math as math`
to explicitly select the standard module. Both forms support selective
imports and aliases. A compiled program includes only the functions it
needs. The [standalone runner](tools.md) needs no source files.

## Console

`console.write(message)` writes a String without a newline. Use `show`
to print values followed by a newline. `console.readLine()` flushes
pending output and reads one UTF-8 line. `console.prompt(message)`
writes the prompt and reads the answer. Both input functions return
`String throws`. A blank line yields `""`. End of input, malformed UTF-8
and lines over 1 MiB are checked errors. LF and CRLF are removed.

## Files

Run the [notes example](../examples/standard/notes.tara) with
`Tara run examples/standard/notes.tara`. It appends one line to
`notes.txt` in your working directory and prints all saved notes.
Use a scratch directory if you already have a file with that name.

```text
import console
import file
from strings import trim

func saveNote(): void throws {
    make note = try console.prompt("Note: ")
    try file.append("notes.txt", trim(note) + "\n")
    make notes = try file.read("notes.txt")
    console.write(notes)
}

try saveNote() catch message {
    show(message)
}
```

`try` inside the function passes a failure back to the caller. The last
line handles any failure in one place. See [checked errors](results.md).

| Function | What happens |
| --- | --- |
| `file.read(path)` | Reads a UTF-8 file into a String, up to 8 MiB per read. Throws on failure |
| `file.write(path, value)` | Writes a String to a temporary file beside the destination, then replaces it. Returns `void throws` |
| `file.append(path, value)` | Appends the String as given, creating the file if needed. Returns `void throws`. A failed append may leave partial output |
| `file.exists(path)` | Returns a Boolean. Missing, invalid and inaccessible paths give `false` |

Pass relative paths. Create parent directories first. The CLI rejects
absolute paths, `..`, symbolic links and special files. The working
directory is where you launch the CLI. VS Code tasks run in the active
file's directory. **Only run trusted programs.** These checks help prevent
accidental writes and do not isolate hostile code or concurrent path changes.
The Rust embedding APIs disable host input and file operations by default.
Checking, building and inspecting bytecode do not execute file operations.

The default 16 MiB output budget includes console and file writes.
New strings, including file input and errors, share the cumulative
64 MiB string budget. Runtime budget exhaustion can stop the program.

## Collections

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

| Call | Result and cost |
| --- | --- |
| `range(stop)` or `range(start, stop)` | A new `Array<int>` with consecutive values up to the exclusive end. Default start is 0. Empty if start ≥ stop. One 8-byte element per value |
| `sum(values)` | One pass over a numeric array or view. Keeps the element type, returns zero for an empty input and traps on integer overflow |
| `contains(values, item)` | Linear search with the same element type. Stops on the first match |
| `reverse(values)` | In-place reversal in linear time |
| `sort(values)` | In-place ascending unstable sort with O(n log n) worst-case work. Floats use total order |

To add many bytes into a wider result, choose a wider input or convert
each value in a loop. `sum` does not silently widen `uint8`.
See [packed arrays and ownership](collections.md) for storage, cloning
and the lifetime of a view.

## Strings

```tara
import strings as s

show(s.length("π"), " character, ", s.byteCount("π"), " bytes")
show(s.upper("Straße"))
try s.parseInt(" 42 ") as score {
    show("Total " + s.fromInt(score + 1))
} catch message {
    show(message)
}
```

```text
1 character, 2 bytes
STRASSE
Total 43
```

- `byteCount(value)` reads the stored UTF-8 length in constant time.
  `length(value)` counts Unicode scalar values in one pass. A displayed
  character can contain multiple scalars.
- `trim` removes surrounding Unicode whitespace. `upper` and `lower` use
  Unicode case conversion. Strings are immutable. Unchanged trimmed
  strings and unchanged ASCII case conversions reuse the input storage.
- `contains(value, part)`, `startsWith(value, prefix)` and
  `endsWith(value, suffix)` are case-sensitive Boolean tests.
- `parseInt(value)` trims whitespace and parses a signed decimal `int`.
  Use `try` for malformed or out-of-range inputs. `fromInt(value)`
  produces its decimal spelling.

## Math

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

- `pi` and `e` are floating-point constants.
- `min(a, b)`, `max(a, b)` and `clamp(value, low, high)` keep the common
  numeric type. Supply `low <= high`.
- `abs`, `floor`, `ceil` and `round` take and return `float`. Use `round`
  for nearest with ties away from zero.
- `sqrt` and `pow` accept numeric arguments and compute in `float64`.
  Large integers may lose precision. A non-finite result is a checked
  String error. Platform math libraries can differ in the last digits.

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

Each file runs as a separate TVM process with closed standard input.
File changes can persist between tests. `equal(actual, expected)` compares
two values of the same comparable type and prints both on failure.
`expect(condition, message)` checks a Boolean and `fail(message)` always
fails. The first failure ends that file. Remaining files run in sorted
order. The command returns a nonzero exit status if any file failed
or no tests were found. The summary counts files.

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
integers was 5.58 ms with `sum` and 128.86 ms with a Tara loop using
`get`. Both included process startup, bytecode verification and range
construction. The benchmark checks both results. Times vary by machine.
