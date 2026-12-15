![Tara Language Logo](/TaraLogo.svg)

# Tara Programming Language

Tara is a general-purpose language under development in Rust. The goal is to
make everyday code concise while giving programmers control over allocation,
ownership and performance.

**Today** Tara supports a reference interpreter and a portable register
VM. Compile the [supported scalar subset](spec/v0.4/README.md) once and
run the same bytecode with a standalone TVM on another host. The
[architecture](ARCHITECTURE.md) and [roadmap](ROADMAP.md) cover the
future native backend and ownership model.

## Run Tara

Install current stable Rust and Cargo. The interpreter has no external crate
dependencies. From the repository root, run

```sh
cargo run --locked -- examples/demo.tara
```

Use `cargo run --locked -- check examples/demo.tara` to parse, resolve names
and check types and control flow without running the file. Success is silent
with exit code 0.
Execution failures such as division by zero are outside this check.

Use `cargo run --locked -- ir examples/functions_test.tara` to inspect the
[typed intermediate representation](spec/v0.3/README.md#reading-a-dump).
Look for two versions of `identity`, one for integers and one for strings.

## Compile and run portable bytecode

```sh
cargo build --locked --release
target/release/Tara build examples/demo.tara -o target/demo.tbc
target/release/Tara verify target/demo.tbc
target/release/Tara disassemble target/demo.tbc
target/release/tvm target/demo.tbc
```

Use `.exe` on Windows. For in-memory TVM execution use
`cargo run --locked -- run examples/demo.tara`. The original invocation
without a subcommand uses the interpreter, including support for captured
variables and higher-order functions. See the [TBC 1.0 specification](spec/v0.4/README.md)
for the format, runtime budgets and portability limits.

## Example

```tara
func int square(n: int) {
    return n * n
}

make total = 0
for (make i = 1; i <= 3; i = i + 1) {
    total = total + square(i)
}
show("Total = ", total)
```

This prints `Total = 14`. See [function checks](examples/functions_test.tara)
and the [showcase](examples/showcase.tara) for complete programs.

## Current behavior

See the [0.1 baseline](spec/v0.1/README.md), [0.2 changes](spec/v0.2/README.md)
and [0.3 static semantics](spec/v0.3/README.md).

- `#` starts a line comment. Braces delimit blocks. Statement semicolons are
  optional. The two separators in a `for` header are required.
- Use `if` / `else`, `while` and `for`. Logical operators `and` / `&&` and
  `or` / `||` short-circuit. Conditions and both logical
  operands must be Boolean. Use `n != 0` for integers and `f != 0.0` for floats.
- `make` declares a new name. For updates write `n = n + 1`. A repeated
  declaration in the same function or script, including a nested loop
  body, is an error. Function locals and `for` header declarations can
  shadow outer bindings. Assignment updates the nearest lexical binding.
- Integers use checked signed 64-bit arithmetic. Integer division truncates
  toward zero. Mixed arithmetic promotes to 64-bit float. Equality distinguishes
  integer and float values. Strings concatenate with `+`. `show` joins its
  arguments without spaces and writes a newline.
- Functions can recurse. Optional annotations use `int`, `float`, `bool` and
  `String`. Before execution, Tara checks argument types, assignments,
  return paths and operators. Local types are fixed by their initializers. A missing return yields `nil`.
  Only `nil` satisfies `void`, which is valid only as a return annotation.
- Functions see their defining scope. Calling a nested function after that
  scope exits reports an error. The interpreter limits syntax and execution
  depth to protect the host stack. These limits count nested operations,
  so the maximum number of recursive calls depends on the function body.

## Development

```sh
cargo test --locked
cargo test --release --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
```

Install missing development tools with `rustup component add rustfmt clippy`.
The CLI tests run all bundled examples and check the function test output.

## Diagnostics

Errors include a path, one-based line and Unicode scalar column, a stable
code and a marked source excerpt. E1001 indicates a syntax error and E3001
an execution error. Source text stays available until execution finishes.

Tara resolves names before running any statements, even in unused functions.
Declare a name before referring to it. A function may call itself. E2001
marks an unknown name, E2002 a duplicate declaration and E2003 an overly
deep expression tree.

## License

[GNU General Public License version 3](LICENSE.txt)
