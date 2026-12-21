[Guide](README.md) / First project · [Library reference](standard.md) · [Commands](tools.md)

# Build a scorebook

Save a score from the terminal, reject invalid entries, test the rules and
ship one portable program. You'll use `io.input`, `strings.parseint` and
`file.append` together. The only setup is a [release build of Tara](README.md#start-here).
All three libraries come with the compiler.

## Run the finished program

Start in the Tara repository after `cargo build --locked --release`.
The commands below copy the [three source files](../examples/standard/scorebook/)
to a new directory under `target`. Use a fresh directory for this exercise.
The program appends to `scores.txt` there. Keep any scores you care about
outside `target` because `cargo clean` removes build outputs. If you just
want the source, copy the three files to an empty folder of your choice.

**Windows PowerShell**

```powershell
$env:Path = "$(Resolve-Path .\target\release);$env:Path"
Copy-Item -Recurse .\examples\standard\scorebook .\target\score-demo
Set-Location .\target\score-demo
Tara check app.tara
Tara run app.tara
```

**Linux or macOS**

```sh
export PATH="$PWD/target/release:$PATH"
cp -R examples/standard/scorebook target/score-demo
cd target/score-demo
Tara check app.tara
Tara run app.tara
```

The `PATH` change lasts for this terminal session. `check` succeeds silently.
At `Score: ` type `85` and press Enter. Run `Tara run app.tara` again and
enter `101`. In a terminal that echoes your input, the two sessions look like this.

```text
Score: 85
Saved 85
```

```text
Score: 101
Use a score from 0 to 100
```

Read `scores.txt` with `Get-Content .\scores.txt` in PowerShell or
`cat scores.txt` in a shell. Only `85` was saved. Every new run reads
one line. For a scripted run, use `"42" | Tara run app.tara` in PowerShell
or `printf '42\n' | Tara run app.tara` in a shell. Piped input does not
echo, so the output is `Score: Saved 42` on one line.

## Write the rules in scores.tara

To build it yourself, save the following three files as UTF-8 in the same
directory. Put [scores.tara](../examples/standard/scorebook/scores.tara)
first. Use lowercase letters in the filename and in the import.

```text
import strings

public func parse(line: String): int throws {
    make score = try strings.parseint(line)
    if (score < 0 or score > 100) {
        throw "Use a score from 0 to 100"
    }
    return score
}
```

- `public` exposes `parse` to other files. Its one parameter is a `String`.
  The caller sees the signature `scores.parse(line: String): int throws`.
- `strings.parseint` trims surrounding whitespace and checks the signed
  64-bit range. `try` passes any error to the caller immediately. For
  example, `"9.5"` never reaches the range check.
- `or` accepts either reason to reject a score. `throw` sends an error
  message to the caller. The endpoints 0 and 100 are valid.
- `return score` sends back the integer. Keeping validation independent
  of the terminal and file makes it easy to test.

## Connect input to storage in app.tara

[app.tara](../examples/standard/scorebook/app.tara) is the entry file.

```text
import io
import file
import strings
import scores

func saveScore(): void throws {
    make line = try io.input("Score: ")
    make score = try scores.parse(line)
    try file.append("scores.txt", strings.fromint(score) + "\n")
    show("Saved ", score)
}

try saveScore() catch message {
    show(message)
}
```

1. Tara resolves imports relative to the entry directory. It finds
   `scores.tara` locally and the other modules in the [standard library](standard.md).
   Put all imports before the first declaration or statement.
2. `io.input` writes the prompt, flushes pending output and reads a line.
   Pressing Enter on an empty line supplies `""`. Closing input supplies
   the checked error `End of input`.
3. `scores.parse` validates the answer before the file is opened. A
   failed `try` returns from `saveScore` immediately.
4. `strings.fromint` formats the validated number. Typing `0085` saves
   `85`. `file.append` writes exactly the supplied text, so add `"\n"`
   for a separate line. To keep just the latest score, use `file.write`.
5. The final `try … catch` runs the function and prints any failure.
   A handled error ends this example normally. The process can exit
   successfully even if no score was saved. An OS error during append
   can leave a partial line. See [checked errors](results.md).

**Where did the file go?** Imports use the entry directory, while `file`
uses the process working directory. Running `Tara run target/score-demo/app.tara`
from the repository root would write `scores.txt` in the root. The
[VS Code extension](../editors/vscode/README.md) runs tasks beside the active file.
Open `app.tara` and choose **Tara: Run File on TVM** to enter scores there.

## Test both outcomes in scores_test.tara

[scores_test.tara](../examples/standard/scorebook/scores_test.tara)
imports the rules directly. It never prompts or touches the data file.

```text
import scores
from testing import equal, fail

func checkScore(line: String, expected: int): void {
    try scores.parse(line) as score {
        equal(score, expected)
    } catch message {
        fail(message)
    }
}

checkScore("0", 0)
checkScore(" 85 ", 85)
checkScore("100", 100)

try scores.parse("101") as score {
    fail("Accepted a score above 100")
} catch message {
    equal(message, "Use a score from 0 to 100")
}
```

Run `Tara test` in the project directory. To select just this file, use
`Tara test scores_test.tara`. The second command prints the following.

```text
PASS scores_test.tara
1 passed, 0 failed
```

`equal` checks the value on each successful parse. An unexpected error
calls `fail`. The last case reverses the expectation and checks the exact
error text. Try changing `85` to `86` in the expected argument, run the
test, and restore `85`. The mismatch prints `Expected 86, got 85`.
The summary counts files, so four calls still produce one passing file.
[testing](standard.md#test-your-project) explains discovery and failures.

## Build and share

With the same working directory and `PATH`, run these commands one at a
time. Stop if a command fails. A failed build can leave an older file in place.

```sh
Tara build app.tara
Tara verify app.tbc
tvm app.tbc
```

The first two commands do not prompt, create a score file or load a
native library. The last command runs the compiled program. Inspect it
with `Tara disassemble app.tbc`. Copy `app.tbc` to a machine with a
compatible TVM, then run it from a writable directory. The source files
and test suite stay on the development machine. Copy `scores.txt` separately
if you want the saved data too. A project that uses [C or Rust adapters](native.md)
also requires reviewed builds for the destination system.

## Diagnose a problem

| Symptom | Check |
| --- | --- |
| The shell cannot find `Tara` | Restore the session's `PATH` from the repository root. Use `Get-Command Tara` or `command -v Tara` to check which executable wins. |
| `E4701` for `scores` | Save `scores.tara` beside both entry files. Check capitalization and hidden `.txt` extensions. |
| `E4703` for `parse` | Make sure the function is `public` and the spelling matches. A local `strings.tara` can also shadow the bundled module. Use `import std.strings as strings` to select it. |
| `Expected a signed 64-bit integer` | Enter decimal digits with an optional sign. Blank input, decimals and text reach this error. |
| `Cannot write scores.txt` | Check the working directory and its permissions. Choose a regular file, avoid symbolic links and create any parent directories first. |
| `no tests` | Run `Tara test` in the directory containing `scores_test.tara`. Discovery stops after the immediate `tests` subdirectory. |
| The compiled version behaves differently after an edit | Rebuild `app.tbc`. Running the old artifact never reloads source files. |

Next, try [array operations](standard.md#collections) for a batch of scores,
[modules and aliases](modules.md) for larger projects or the
[command reference](tools.md) for other execution modes.
