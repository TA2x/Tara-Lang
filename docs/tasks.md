[Guide](README.md) / Tasks · [Functions](functions.md) · [Ownership](collections.md) · [Errors](results.md)

# Concurrent tasks

Use `spawn` to start a function call and `await` to collect its result.
You can start several calls before waiting for any of them. The function
uses an ordinary `func` declaration.

## Run two tasks

Save this [example](../examples/tasks.tara) as `tasks.tara`.

```tara
import Collections

func Total(name: String, scores: Array<int>): int {
    show("Starting ", name)
    sleep(1)
    return Collections.Sum(scores)
}

make morning = spawn Total("morning", array(10, 20))
make evening = spawn Total("evening", array(15, 25))

show("Total: ", await morning + await evening)
```

```text
Starting morning
Starting evening
Total: 70
```

Run `Tara tasks.tara`. To try the portable version, run `Tara build tasks.tara`
and then `tvm tasks.tbc` with TVM 0.18 or later.

The caller evaluates the arguments and queues the first call. It gets a
handle named `morning` immediately, so it can queue `evening` too. At
`await morning` the caller pauses until the first sum is ready. While the
morning task sleeps, the evening task can run. The two results are ordinary
integers. Writing `await spawn Total(...)` twice in succession would wait
for each call before starting the next one.

## Ownership

A handle has an inferred result type. Use `make` to bind it. Assigning a
handle to another variable transfers the right to await it. A second
await fails the ownership check, including on a path through a loop.

```tara
func Append(values: Array<int>): Array<int> {
    push(values, 3)
    return values
}

make original = array(1, 2)
make job = spawn Append(clone(original))
make updated = await job
show(original)
show(updated)
```

```text
[1, 2]
[1, 2, 3]
```

Remove `clone` and `show(original)` if you only need the updated version.
That transfers the original allocation to the worker. Returning and
awaiting an array also transfer ownership. `clone` copies the elements.

| Value | Rule for a spawned call |
| --- | --- |
| Numbers, Boolean values and characters | Copy by value |
| `String` and `Json` | Share immutable contents |
| Arrays and `Text` | Move the owner. Clone explicitly to retain a separate copy. |
| `Result`, `Option` and payload enums | Each payload must be independent. Owned payloads move. Since 0.19, a payload may be a flat value struct with independent scalar fields, including `HTTP.Response`. |
| Borrowed views | Pass an owned copy or move the original owner. |
| Classes, weak references and structs | Pass the needed fields individually. |
| A task handle | Await it first and pass the result. |
| A captured variable | Pass it as an explicit argument. |

Use a free function, an imported function or a stateless callback as the
call target. A function can make more tasks and wait for them. It can create
and mutate local objects internally. A method call needs a wrapper that
takes independent inputs. A nested function that closes over a variable
cannot cross the task boundary, even if it only reads that variable.
The compiler enforces these rules for source and TVM checks the compiled
program again before running it.

## Handle a checked error

A function declared with `throws` returns a checked result. Spawn the call,
then handle the result where you await it.

```tara
import Strings

make reading = spawn Strings.ParseInt("42")
try await reading as number {
    show(number + 1)
} catch message {
    show(message)
}
```

```text
43
```

Inside another throwing function, `return try await reading` propagates
the error. A runtime trap such as integer overflow stops the whole program.
If you discard a task handle, the task still runs and its return value is
discarded. Await any task whose success or failure matters. TVM finishes
outstanding work before it exits normally.

## Waiting for a web response

```tara
import HTTP

func Demo(): void throws {
    make server = try HTTP.Listen("127.0.0.1:0")
    make url = "http://" + try HTTP.Address(server)
    make job = spawn HTTP.Get(url + "/health")
    make request = try HTTP.Accept(server)
    try HTTP.Respond(request, 200, "healthy")
    make response = try await job
    show(response.Status, " ", response.Body)
    try HTTP.Close(server)
}

try Demo() catch error {
    show(error)
}
```

```text
200 healthy
```

[Network and database operations](network.md#execution-and-limits) suspend
the calling stack while a worker handles I/O. Use `spawn` to overlap
independent calls and `try await` to handle their checked results.
The [local demo](../examples/network/http.tara) needs no internet connection.

## Scheduling and timers

TVM runs tasks on one thread. Tasks can make progress while another task
waits. CPU work still uses one core. Console input, file access and native
calls are synchronous and can pause every task. Timers provide a way to
wait without holding up other work.

- `yield()` lets the next ready task run. If no task is ready, execution continues.
- `sleep(ms)` pauses the caller using a monotonic clock. Pass an `int` from
  0 through 60,000. Zero acts like `yield()`. A timer becomes eligible to
  run after the requested interval. Other work can delay its turn.
- The ready queue is first in, first out. TVM also checks for a switch at
  control-flow boundaries after roughly 256 fuel units. Avoid relying on a
  particular completion order. Await the task you depend on.
- Frame, slot, output, memory and instruction budgets apply across the
  program. Each requested millisecond costs 1,000 fuel units, including
  overlapping waits. The CLI permits timers. The Rust embedding API
  rejects positive sleep durations.
- For large inputs, start work in bounded batches. A task keeps its
  stack while it waits. Starting an unbounded number can exhaust the
  [frame or slot limit](bytecode.md#validation-and-limits).

## Common diagnostics

| Message | What to change |
| --- | --- |
| `E4801`, expected a function call | Write `spawn Work(input)` with both the name and arguments. |
| `E4801`, await expects a task | Await the handle returned by `spawn`. An ordinary call already produced the value. |
| `E4102`, task already awaited or moved | Save the result once, then reuse that result. |
| `E4102`, spawn requires independent data | Remove captures or replace shared references with independent arguments. |

See [TBC 1.11](bytecode.md#tbc-111-extension) for the task instructions
and [VS Code](../editors/vscode/README.md#concurrent-tasks) for editor help.
