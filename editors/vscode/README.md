# Tara for Visual Studio Code

Write and run [Tara 0.21.0](https://github.com/TA2x/Tara-Lang) programs in
VS Code desktop 1.90 or newer. The extension provides syntax highlighting,
snippets, completion, hover help and formatting. Connect the Tara compiler
for live error messages, ownership checks, execution and bytecode builds.

## Install

1. Get `tara-language-0.17.0.vsix` from a successful
   [Tara for VS Code build](https://github.com/TA2x/Tara-Lang/actions/workflows/vscode.yml).
   Download the `tara-language-vsix` artifact and extract the ZIP. You can
   also [build the extension locally](#build-and-test).
2. Open the VS Code Command Palette with **Ctrl+Shift+P** or **Cmd+Shift+P**
   on macOS. Choose **Extensions: Install from VSIX...** and select the file.
3. Open a folder you trust and a file ending in `.tara`. Check that the
   language indicator in the status bar says **Tara**.

### Tara text colors

Open a Tara file with your usual VS Code theme. The extension colors the
code automatically and follows light, dark and high-contrast modes. Your
editor background, panels, bracket colors, font styles and other languages
keep their existing appearance.

If you previously selected **Tara Dark** or **Tara Light**, use
**Preferences: Color Theme** to switch back to your preferred theme.
Both full themes remain available. To use your theme's native Tara
highlighting, turn off **Tara: Syntax Colors** in Settings or set
`"tara.syntaxColors": false`.

| Code | Color |
| --- | --- |
| `make`, `const`, `public`, `func`, `return`, `if`, `struct`, `class`, `private`, `init`, `enum`, `match` | Purple |
| Variables and parameters | Blue |
| Types such as `int32`, `float32` and `Text` | Teal |
| Functions you define and call | Gold |
| Built-ins such as `show` and `len` | Orange |
| Strings and characters | Green |
| Numbers, booleans and `nil` | Pink |
| Comments | Gray |

### Connect the compiler

If Tara 0.21.0 is on the editor's `PATH`, you're ready. Otherwise, install
[Rust](https://rustup.rs/) and run these commands from a terminal.

```sh
git clone --branch integration/tara-0.21 https://github.com/TA2x/Tara-Lang.git
cd Tara-Lang
cargo build --locked --release --bin Tara
```

In VS Code, run **Tara: Select Compiler** and choose the executable in
the cloned repository.

| Platform | File |
| --- | --- |
| Windows | `target\release\Tara.exe` |
| macOS or Linux | `target/release/Tara` |

The selection is saved in your user settings. If this workspace or folder
already specifies a compiler, the command updates that override instead.
The compiler runs only in trusted workspaces. Editing features work in
Restricted Mode.

## Try it

Save this as `scores.tara` and click the play button in the editor title bar.

```tara
make scores = array(70, 80)
make report = scores
show(report)
```

The terminal prints `[70, 80]`. Change the last line to `show(scores)`.
Tara reports `E4102` in the Problems panel because assigning `scores` to
`report` moved the array. To keep both arrays, change the second line to
`make report = clone(scores)`. The error clears as you type.

- Press **Ctrl+Space** for visible variables, parameters, functions, keywords
  and built-ins. Suggestions follow declarations before the cursor in the
  current document. Type `Status.` for enum variants, or `player.` for
  fields and methods after `make player = Player(100)`. The editor recognizes
  explicit type annotations, simple constructors, copies and `self`. For
  inferred function results, add an annotation to enable member suggestions.
- Hover over `clone` or `view_mut` for a signature and description.
- Choose a snippet such as `class`, `struct`, `enum`, `match`, `func`, `public`, `typed`, `const`, `generic`, `ifelse`, `forarray` or `slice`
  from the suggestions. Press **Tab** to move between fields.
- Use **Format Document** to normalize spaces and indentation. The formatter
  respects the editor's tab settings and leaves multiline string contents intact.
- Use **Toggle Line Comment** to add or remove `#`. File icons depend on
  the active icon theme.

Type `import ` to suggest the thirteen [standard modules](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/standard.md).
After `import HTTP`, type `HTTP.` for `Get`, `PostJSON` and the server helpers.
The [network and database guide](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/network.md) includes working examples with `Json`, `Dict`, `TCP`, `UDP` and `SQLite`.
Type `forin` for an iterator loop or `lambda` for an arrow function.
After `import Iter`, type `Iter.` to complete `Range`, `Map`, `Filter` and `Take`.
After `import IO`, type `IO.` to choose `Input`, `ReadLine` or `Write`.
The [scorebook project](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/scorebook.md)
walks through entering numbers, saving a file and testing the result.
Using `import Strings as s` makes `s.` suggest `Upper`, `Trim` and
other text operations. Type `std.Math` to select the bundled math module
even beside a local `Math.tara`. Use **Tara: Run Test File** for the
active test. The task runs from the directory containing that file.

### Concurrent tasks

Type `task` to insert a `spawn` and `await` pair. Hover over `spawn`,
`await`, `yield` or `sleep` to see usage and ownership details. The
compiler marks a second await or use of a transferred array in the editor.
See [Tara tasks](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/tasks.md).

### Installed packages

See the [package guide](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/packages.md) for examples.
Run `Tara install owner/repository` in the terminal. The compiler uses your
user installation unless a `tara.toml` selects an isolated project.
Type `import ` to see direct dependencies alongside standard modules.
With `import points as p`, typing `p.` offers public exports. Selective
imports also work. The extension queries `Tara packages` in trusted
workspaces and rechecks open files when `tara.toml` or `tara.lock` changes.
Completion and live checks stay offline. To repair a missing snapshot,
run `Tara install --locked` and check the file again.

### Native libraries

Use the `native` snippet to declare a function backed by a C or Rust
adapter. Public native functions appear in module completions. Hover over
`native` for the trust rules. Check and Build work without the library.
Use **Tara: Review Native Libraries** to inspect the builds. Only after
review, choose **Tara: Trust Reviewed Libraries for File**. Run rechecks
the approved builds. Use **Tara: Revoke Library Trust for File** to remove
approval. Native code has your OS permissions. See the
[native guide](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/native.md).

The `public` snippet inserts a free function with a trailing return type.
For example, this program works with both **Run** and **Build**.

```tara
public func display(value: int32): void {
    show(value)
}

make health: int32 = 100
health -= 25
display(health)
```

### Local modules

Type `import` or `from` for import snippets. Use `Ctrl+Space` after a
module name and a dot, or after `from player import `, to see public
declarations in the saved module. Completion scans one import per line
and reads modules up to 2 MiB in trusted workspaces. See the
[module guide](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/modules.md).

### Options and errors

Type `trycatch` to name both the success value and the error. Type
`tryvoid` when you only need to handle failure. Inside a function
declared with `throws`, write `make value = try read()` to pass the
error to the caller. Hover over `throws`, `throw`, `try` or `catch`
for examples. Both block names stay local to their own block.

Complete `Option` or `Result` after a type colon. Type `matchoption` or
`matchresult` for both arms of a match. Payload names appear in completion
inside their arm. Hover over `Some`, `Ok` or `Err` for examples of their
signatures. The formatter keeps `?` next to its operand.
See the [error handling guide](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/results.md).

### Generic functions

Use `generic` for inferred parameters or `bounded` for explicit constraints.
Type `func total<T: Scored>(item: T)` to make the public members of
`Scored` available after `item.` in the body. Complete a type argument
with a concrete type such as `int32` or let the compiler infer it.

```tara
func twice<T: Number>(x: T): T { return x + x }
show(twice(21))
show(twice<float32>(1.25))
```

```text
42
2.5
```

See the [generics guide](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/generics.md).

### Classes and weak references

Type `class` to insert a class with a private field, constructor and public
method. Inside a class, `self.` suggests its fields and methods. Outside,
member suggestions for a known class show public members. The compiler
checks private access and missing field initialization as you edit.
Complete `Weak` after a type colon. Hover over `weak`, `alive` or `upgrade`
for lifetime guidance. See the [language guide](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/classes.md)
for runnable examples.

### Inheritance and traits

Use the `trait`, `abstract` and `override` snippets to declare typed
contracts. In `class Captain: Player, Named`, completion includes public
members from `Player` and `Named`. Live diagnostics catch missing methods,
invalid overrides and incompatible trait signatures. Try the
[polymorphism example](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/examples/polymorphism.tara).

### Packed arrays

Type `packed` for an array declaration or complete `Array` after a type
colon. Press **Tab** to select the element type. Formatting keeps the
brackets together, and live diagnostics report mismatched types and
out-of-range values.

```tara
make pixels: Array<byte> = array(0, 128)
push(pixels, 255)
show(pixels)
```

## Commands

See [profiling and native builds](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/performance.md) for supported programs and benchmark instructions.

Open the Command Palette and type `Tara:`. Run, Build, Profile and IR commands
save the current file first and display results in a task terminal.

| Command | Effect |
| --- | --- |
| Select Compiler | Choose a local Tara executable |
| Check File | Check the current buffer, including unsaved edits, without running it |
| Run File (play button) | Run directly using Tara's default execution mode |
| Build Bytecode (tools button) | Write or replace `scores.tbc` next to `scores.tara` |
| Run File on TVM | Compile and run the current source in memory |
| Inspect Program | Show bytecode requirements and [permissions](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/deployment.md) without running the file |
| Run with Restricted Access | Run on TVM with `--allow none`. Console output works. Input, files, network, SQLite, timers and native calls are denied before execution |
| Profile File | Run the program and report TVM work, stack peaks and allocation charges |
| Build Native Executable | Compile a supported scalar program using `rustc` on PATH. The output goes next to the source and must have an unused name. |
| Show Intermediate Representation | Print the checked IR |
| Run Test File | Save and run the active test file. Standard input is closed. |
| Review Native Libraries | Check and list the required native builds without loading them. |
| Trust Reviewed Libraries for File | Load reviewed builds, verify signatures and save approval for this entry. |
| Revoke Library Trust for File | Remove the saved approval for this entry. |

See the
[execution modes](https://github.com/TA2x/Tara-Lang/blob/integration/tara-0.21/docs/tools.md#choose-an-execution-mode)
if a program runs directly but fails to build.

## Settings

By default, the extension looks for `Tara` on `PATH` and checks on open,
on save and 350 ms after the last edit. For a checkout of Tara-Lang, you
can use these workspace settings to check only on open and save.

```json
{
  "tara.compilerPath": "${workspaceFolder}/target/release/Tara",
  "tara.checkOn": "save"
}
```

Windows adds `.exe` automatically. You can also set an absolute path.
Use `"change"` for live checks or `"off"` for manual checks only.

The extension sends unsaved changes through `Tara check file.tara --stdin`
and ignores stale results. Untitled buffers use a temporary file. Save changes
to dependencies to refresh open projects. Errors in other files include a
link to the original location in the Problems panel. The compiler reports one error at a time.
Look for its code and location in **View → Problems**. If the compiler
cannot be found, use **Tara: Select Compiler** to set the path directly.

## Build and test

From the repository root, with stable Rust and Node.js 24 installed, run

```sh
cargo build --locked --release --bin Tara
cd editors/vscode
npm ci --ignore-scripts
npm test
npm run package
npm run test:host
```

The VSIX is written to `editors/vscode`. The host test starts a clean
editor profile and checks real diagnostics, formatting and tasks. It
downloads VS Code by default. Set `VSCODE_EXECUTABLE` to a local editor
binary to use an existing installation, or `TARA_BIN` to an absolute compiler
path to test another build. On headless Linux, run
`xvfb-run -a npm run test:host`. The CI workflow extracts the VSIX and sets
`TARA_EXTENSION_DIR` to the extracted `extension` directory for this test.
