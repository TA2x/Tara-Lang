[Guide](README.md) / Permissions and deployment · [Command reference](tools.md)

# Inspect a program and control its access

You can see which host operations a program requests before you run it.
The same checks work on source and on a standalone bytecode file. This
guide uses the [inventory project](../examples/inventory). Build Tara
using the [installation guide](README.md#start-here) and use the
[paths for your platform](tools.md#choose-an-execution-mode) in place
of `Tara` and `tvm` if they are outside your `PATH`.

## Try the inventory app

From the repository root, run these commands. Use a fresh working directory
for real stock data. The app creates or opens `inventory.db` in the
directory where you run the program.

```sh
Tara inspect examples/inventory/app.tara
Tara test examples/inventory --allow sqlite
Tara build examples/inventory/app.tara --target-tbc 1.12 -o inventory.tbc
tvm inventory.tbc --inspect
tvm inventory.tbc --allow stdin,sqlite
```

In Windows PowerShell you can also run directly from source. Quote a
comma-separated permission list to keep it together as one argument.

```powershell
.\target\release\Tara.exe run .\examples\inventory\app.tara --allow "stdin,sqlite"
```

Type `add`, `Tea` and `8` on separate lines. Type `sell`, `Tea` and `3`.
Enter `list` to see `Tea x 5`. Try selling 6 more. Stock stays at 5.
Enter `quit`, restart from the same directory and enter `list` again.

[Stock.tara](../examples/inventory/Stock.tara) trims item names, keeps
their case, accepts 1–100 characters and binds values as SQL parameters.
Quantities must be integers from 1 through 1,000,000,000. Each sale checks
the balance and subtracts in one SQL statement. An addition that would
exceed the upper bound leaves the row unchanged. Zero-stock rows stay
visible. The list reads at most 100 rows per query, continuing after the
last name. Concurrent edits can change what later pages show. The tests
use an in-memory database. The [CLI trial](../ci/standard.py) also checks
persistence across processes in a temporary directory.

## Read an inspection report

```sh
Tara inspect examples/inventory/app.tara --json
Tara inspect inventory.tbc --json
tvm inventory.tbc --inspect-json
```

Inspection compiles source or decodes bytecode, verifies the instructions
and writes the report to stdout. It never runs the program or loads native
adapters. Compiling source still reads imports and project files. Use
`Tara libs` to review native library files separately.

| JSON field | Meaning in schema 1 |
| --- | --- |
| `schema` | Report format version, currently the integer `1` |
| `tbc` | Declared bytecode version, or the version a source build would emit |
| `minimum_tbc` | Oldest format that can represent the verified program |
| `functions`, `blocks`, `instructions` | Static counts, including the entry function and block terminators |
| `permissions` | Required host capabilities, such as `["stdin","sqlite"]` |
| `services` | TVM operations called by library code, including helpers such as `IO.ReadLine` behind `IO.Input` |
| `native_packages` | Referenced external packages. Inspection makes no claim about availability or trust |

The check scans all emitted functions, including helpers, tasks and both
arms of a conditional. An operation can appear even if your input would
skip it. Declarations omitted by the compiler contribute no instructions.
Use [profiling](performance.md) to see what actually executes.

## Grant only the access you intend

Omitting `--allow` keeps the usual runtime permissions and existing native
trust checks. With `--allow`, TVM checks the whole program before the first
instruction or adapter load. A missing permission stops the run with a
nonzero exit code. For instance, `tvm inventory.tbc --allow stdin` fails
before opening a database or printing a prompt.

| Permission | Grants |
| --- | --- |
| `none` | No listed capabilities. Use alone. Computation, `show` and `IO.Write` still work |
| `stdin` | Console input through `IO.Input` or `IO.ReadLine` |
| `read` | `File.Exists` and `File.Read` |
| `write` | `File.Write` and `File.Append` |
| `network` | TCP, UDP and HTTP operations, including listeners |
| `sqlite` | SQLite databases including on-disk reads and writes and in-memory queries |
| `timer` | `sleep`, including zero-duration calls |
| `native` | External native calls, also subject to [operator trust](native.md) |

Use one `--allow` with distinct lowercase names separated by commas and
no spaces. Database access is independent of `read` and `write`. There
are no per-path or per-domain grants. Even a trusted native library can
use all the privileges of its process. These checks do **not** provide OS
isolation. Use a separate restricted environment for untrusted code.

## Limit runtime work

```sh
Tara run examples/inventory/app.tara --allow stdin,sqlite --fuel 1000000
Tara profile inventory.tbc --allow stdin,sqlite --json
Tara test examples/inventory --allow sqlite --frames 128
tvm inventory.tbc --allow stdin,sqlite --output-bytes 65536
```

Use nonnegative integers. Each test file runs in a fresh process with
its own limits and closed input. A single run shares budgets across tasks.
The test command accepts saved trust decisions and excludes one-off
`--trust` flags. Use `Tara run` for these controls on source files.
The source shorthand and native executables have no such flags.

| Control | Default | Counts |
| --- | ---: | --- |
| `--fuel` | 100000000 | Instruction dispatch and charged work such as call setup |
| `--frames` | 4096 | Live frames including entry |
| `--slots` | 1048576 | Live slots |
| `--output-bytes` | 16777216 | Metered output including console and file writes |
| `--string-bytes` | 67108864 | Cumulative charged string results and errors |
| `--buffer-bytes` | 67108864 | Cumulative charged collection and object storage |

Freeing storage does not refund cumulative charges. These limits cannot
cap total process memory or elapsed time. A runtime limit can stop a program
after earlier operations have taken effect. See [implementation limits](reference.md#implementation-limits).

## Ship a compatible file

Check `Tara --version` and `tvm --version` on the target machines. TVM
0.21 reads TBC 1.0 through 1.13. `--target-tbc` sets a ceiling. The compiler
still emits the lowest required version. A program requiring 1.13 fails
a 1.12 build before replacing the destination. The compiler performs no
automatic translation to older operations.

Copy the resulting `.tbc` file to a compatible TVM. Include any required
data and separately reviewed native adapters for that platform. Inspect
the delivered file and apply the permissions again on the target. Flags
are local to each invocation. Verification checks structure and types.
Verify the source and integrity of a download separately.
