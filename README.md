<p align="center">
  <img src="docs/assets/tara.svg" width="600" alt="Tara logo">
</p>

# Tara

Tara is an experimental, statically typed programming language written in Rust.
It infers local types, checks ownership before execution, and compiles to
portable bytecode for the Tara Virtual Machine (TVM).

[Language guide](docs/README.md) · [Examples](examples/) · [Quick reference](docs/reference.md) · [CLI and troubleshooting](docs/tools.md)

## Try Tara

Install [stable Rust and Cargo](https://rustup.rs/). The compiler and
runtime use only the Rust standard library.

```sh
git clone https://github.com/TA2x/Tara-Lang.git
cd Tara-Lang
cargo run --locked --release -- examples/demo.tara
```

The [demo](examples/demo.tara) adds five points to the first two scores,
then appends a new score.

```tara
make scores = array(70, 80, 90)
make first_two = view_mut(scores, 0, 2)

for (make i = 0; i < len(first_two); i = i + 1) {
    set(first_two, i, get(first_two, i) + 5)
}

push(scores, 100)
show(scores)
```

```text
[75, 85, 90, 100]
```

The view edits the original array without copying it. Tara can see that the
loop is the last use of the view, so growing the array afterward is safe.
Try adding `show(first_two)` after `push`. The compiler will flag the
invalidated view before the program runs.

## Use VS Code

[Install the Tara extension](editors/vscode/README.md) for syntax highlighting,
completion, formatting and live compiler diagnostics. Run
`cargo build --locked --release --bin Tara` and use **Tara: Select Compiler**
to choose `target/release/Tara` (`Tara.exe` on Windows). Open
`examples/demo.tara` and click the play button to run it.

## Compile once and run on TVM

```sh
cargo run --locked --release -- build examples/demo.tara -o target/demo.tbc
cargo run --locked --release --bin tvm -- target/demo.tbc
```

The same `.tbc` file runs on Windows, Linux and macOS with a compatible
`tvm` executable for each host. The standalone runner needs only the
bytecode file. See [running bytecode on another machine](docs/tools.md#run-bytecode-on-another-machine)
for PowerShell and shell commands.

## Explore Tara 0.5

| Example | What it demonstrates |
| --- | --- |
| [Functions](examples/functions.tara) | Recursion, type annotations and generic functions |
| [Collections](examples/collections.tara) | Ownership transfers, explicit copies and UTF-8 slices |
| [Score report](examples/comprehensive.tara) | Functions, loops and arrays in a complete program |

Tara 0.5 supports single-file programs. Arrays hold signed 64-bit integers.
Borrowed views stay within their defining function. Captured variables and
higher-order functions require the interpreter. See
[execution modes](docs/tools.md#choose-an-execution-mode) for the details.

## Development

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release
```

The tests run the guide examples, check diagnostics and compare program
output across execution modes. The [bytecode reference](docs/bytecode.md)
covers the file format, verifier and runtime limits.

## License

[GNU General Public License v3.0](LICENSE.txt)
