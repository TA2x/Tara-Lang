[Guide](README.md) / Native libraries · [Modules](modules.md) · [TBC 1.8](bytecode.md#tbc-18-extension)

# Call C and Rust from Tara

`Tara inspect app.tara` lists native dependencies without loading adapters.
An explicit [permission list](deployment.md) must include `native` to call
them. Approval is still required. Native code runs with the privileges of
the process and can perform operations outside TVM's checks.

Start with a normal module. The [demo](../examples/native/demo.tara)
imports a square root function written in C and Unicode operations written
in Rust. Your Tara code sees functions with types and checked errors.

```text
import NativeMath
from Words import Uppercase, ByteCount

try NativeMath.Sqrt(81.0) as root {
    show(root)
} catch message {
    show(message)
}
```

`NativeMath` and [`Words`](../examples/native/Words.tara) are local example modules. For ordinary math or Unicode
operations use the [standard library](standard.md) with no native setup.
To use these adapters, copy their `.tara` files
beside the entry file to use them in another project. The compiler needs
only those declarations. Running the program also requires each adapter
built for the machine running TVM.

## Review once and run

For a project with `app.tara`, put each adapter and its matching
`name.manifest` under `native/` beside that file. Keep the Tara module
declarations beside `app.tara`. No registry or build script runs on import.

```text
app.tara
Words.tara
native/
  words.manifest
  words.so
```

1. Run `Tara libs app.tara`. Tara compiles and verifies the project, finds
   the linked packages, checks their platform, ABI and SHA-256 hashes, and
   lists the actual library paths and digests. No native code runs.
2. **Review the code and verify the source of the builds.** Only then run
   `Tara trust app.tara`. This loads the reviewed libraries, verifies the
   requested signatures, and saves an approval if every check passes.
   Library initialization and resolver code runs with your user permissions.
3. Use `Tara run app.tara` or simply `Tara app.tara`. Each run checks
   the saved approval, hashes the exact bytes staged for execution and
   resolves the signatures before executing any Tara statement.

No repeated flags are needed. A build at `app.tbc` beside the source
shares the approval, including with standalone `tvm app.tbc`. Ordinary
Tara edits keep it. A different package set, digest, library location
or entry path requires a new review. Use `Tara untrust app.tara` to
revoke. The same commands accept `.tbc`. Explicit `--trust` manifests
override saved approval for one run and never change it.

The CLI looks for each manifest in `native/` then `target/native/` beside
the entry. Next it tries `target/native/` at the nearest enclosing
`tara.toml` or `Cargo.toml`, falling back to the working directory's
`target/native/` when there is no project marker. The first match wins.
Keep approvals private in `~/.tara/trust-v1` or set `TARA_HOME` to an
absolute user-controlled directory outside the repository. The receipt
holds a fingerprint of package names, canonical locations and digests.
It does not establish authorship or restrict what approved code can do.

`Tara check` validates discovered builds without loading them. A missing
library is allowed so you can check and compile on another platform.
`Tara libs` requires every linked package. Live editor checks via
`--stdin` check source only. Check, IR, Build, Verify and Disassemble
never load adapters. VS Code offers **Review Native Libraries**, **Trust
Reviewed Libraries for File** and **Revoke Library Trust for File**.

## Run the demo

Start in the repository root with stable Rust, Python 3 and a C11 compiler.
On Windows, use Visual Studio Developer PowerShell with C++ tools installed
or put Clang on PATH. Linux and macOS use `cc`. Set `CC` for another compiler.

Review the [build script](../sdk/build.py), [C math](../sdk/examples/math.c)
and [Rust words](../sdk/examples/words.rs). The script compiles local files
and writes both libraries and manifests to `target/native`. For a package
supplied with a reviewed build, you can skip the compilation step.

### Linux and macOS

```sh
cargo build --locked --release
python3 sdk/build.py
./target/release/Tara libs examples/native/demo.tara
```

After review, approve once. For subsequent runs, use only the last command.

```sh
./target/release/Tara trust examples/native/demo.tara
./target/release/Tara run examples/native/demo.tara
```

### Windows PowerShell

```powershell
cargo build --locked --release
py -3 sdk\build.py
.\target\release\Tara.exe libs examples\native\demo.tara
```

After review, approve once. For subsequent runs, use only the last command.

```powershell
.\target\release\Tara.exe trust examples\native\demo.tara
.\target\release\Tara.exe run examples\native\demo.tara
```

Both runs print the following lines.

```text
Square root = 9
Square root requires a nonnegative number
STRASSE uses 7 bytes
```

## Declare a function

The [NativeMath module](../examples/native/NativeMath.tara) keeps the C function private
and exports a Tara function named `Sqrt`.

```text
native "math" func sqrt(value: float): float throws

public func Sqrt(value: float): float throws {
    return try sqrt(value)
}
```

- `public` lets other modules import `Sqrt`. The native declaration uses
  the exact symbol `sqrt` defined by the adapter. Use `public native` for
  a direct export if the native symbol already has the name you want.
- `native "math"` names the trusted package. The name is independent of
  the Tara filename and stays the same if a caller imports an alias.
- Write the complete signature with no body. Use up to 16 typed parameters.
  Every return type is explicit, including `void`. The function and package
  names each match `[A-Za-z_][A-Za-z_0-9]*` and take at most 128 bytes.
- `throws` or `throws String` adds an ordinary checked `Result`. Handle it
  with [try and catch](results.md) or propagate it from a throwing function.
  Missing permissions, a bad signature or a broken adapter stop execution.
- ABI v1 accepts numbers up to 64 bits, `bool`, `char` and `String`.
  Use a Tara wrapper to expose a higher-level API. Generic parameters,
  mutable buffers, records, classes, callbacks and native handles cannot
  cross this boundary. An adapter must close its own resources before
  returning. There is no foreign allocator or finalizer in Tara.

The compiler checks even unused declarations. Linking drops unused wrappers.
A call in a reachable function can require trust even if that branch never
runs. Use `Tara disassemble app.tbc` to inspect the remaining `Native`
instructions and their package and export names in the constant pool.

## What trust covers

Each native package uses a local UTF-8 manifest of at most 8 KiB. A Linux build
of the math example has this shape. Replace the last value with the
64 hexadecimal digits of the actual SHA-256 digest.

```text
name=math
abi=1
os=linux
arch=x86_64
library=math.so
sha256=<digest of the library bytes>
```

Each key occurs once. Empty lines and whole-line `#` comments are allowed.
The library must be a regular file beside its manifest with a simple
identifier followed by `.so`, `.dylib` or `.dll`. The OS and CPU must match
the Rust host constants used by TVM, for example `macos` and `aarch64`.
Keep a separately reviewed manifest for each build. Distribute the same
`.tbc` to each host with the corresponding adapter and manifest.

TVM checks the complete grant set, platform and ABI, and streams each
library into a private temporary directory while hashing it. Only after
all hashes match does it load the staged copies and resolve the signatures.
This needs temporary disk space and a location that permits loading code.
A library can run initialization code as soon as it loads, before resolution.
TVM unloads the libraries and removes staged files on normal exit and traps.

**Trust the manifest's origin.** Anyone able to replace both a library and
its manifest can supply a matching hash. Protect the manifest, the temporary
directory and the system loader environment. The hash covers the named file
only. Review the adapter's dependencies, prefer static linking for bundled
dependencies and avoid relying on files relative to the staged library.
Any approved package can access files, use the network, crash or block the
process and exceed TVM fuel or memory limits. Review the Tara program too.
A grant allows it to request any matching export of that package.

## Write an ABI v1 adapter

Use [tara.h](../sdk/tara.h) for C or [abi.rs](../src/native/abi.rs) for a
Rust `cdylib`. Start from the [examples](../sdk/examples/). A library exports
one C entry point, `tara_resolve_v1`. It accepts a pointer to a borrowed
signature and returns a function pointer or null. Check the version, package,
export name, ordered parameter tags, success tag and throws flag using
`tara_matches` or `Signature::matches`. Return null on any mismatch.
Resolution runs once per linked declaration before Tara execution starts.

TVM calls the resolved function with a pointer to contiguous `Arg` entries
and an exclusive `Output` pointer. Read exactly the number of entries in the
matched signature. Input strings are immutable UTF-8 byte slices with explicit
lengths and may include embedded zero bytes. All pointers expire at the end of
the resolver or call that provided them. Never store, release or resize them.

| Tara type | Tag | Representation |
| --- | --- | --- |
| `void` | 0 | Success only, leave bits zero |
| `int` / `int64` | 1 | Signed two's complement in 64 bits |
| `float` / `float64` | 2 | Finite IEEE 754 binary64 bits |
| `bool` | 3 | 0 or 1 |
| `String` | 4 | UTF-8 data and byte length |
| `int8`, `int16`, `int32` | 10, 11, 12 | Sign extend to 64 bits |
| `byte` / `uint8`, `uint16`, `uint32`, `uint64` | 14, 15, 16, 17 | Zero extend to 64 bits |
| `float32` | 19 | Finite binary32 in the low 32 bits, upper bits zero |
| `char` | 20 | Unicode scalar value |

Write numeric results into `bits` and leave `len` zero. For strings and
errors, write all bytes into TVM's output buffer and set `len`. Use
`tara_write` or `Output::write` to check the 4,096-byte limit. TVM checks
length, UTF-8, scalar ranges and status before constructing a Tara value.
The returned string is copied into Tara storage and charged against the
cumulative string budget. Input lengths are independent of the output cap.

Return 0 for success, 1 for a checked String error from a throwing
function, or 2 for an adapter failure. Other statuses trap. Never unwind
through C. Use `abi::guard` around potentially panicking Rust logic with
an unwind-enabled build. An abort, a memory fault or a C++ exception
escaping an adapter can terminate the process.

## Measure the cost

```sh
cargo test --locked --release --test allocations native_string -- --nocapture
```

On one Linux x86-64 run, calling `byteCount` on the same 8 KiB string once
and 100,000 times both took 34 host allocator calls and 4,941 peak live heap
bytes, with zero remaining after execution. The test includes TVM library
setup and cleanup. It excludes compilation, bytecode loading, the OS loader,
adapter allocations and stack space. This measures one borrowed input and
an integer return. Returning new strings costs additional storage.
