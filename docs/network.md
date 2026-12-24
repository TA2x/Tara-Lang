[Guide](README.md) / Standard library

# JSON, networking and SQLite

Start with [books.tara](../examples/network/books.tara). A client sends a
title to a local server. The server binds the title to a SQL parameter,
inserts a row and replies with the rows as JSON. Both tasks finish and
close their handles. You need one terminal and no external services.

```sh
Tara check examples/network/books.tara
Tara run examples/network/books.tara
Tara build examples/network/books.tara -o books.tbc
tvm books.tbc
```

Each run prints the same response.

```text
201 [{"id":1,"title":"A Reader's Guide"}]
```

The modules ship with Tara 0.19. No package installation, adapter or
database server is required. Import only the modules your program uses.
If a local file has the same name, write `import std.HTTP as HTTP`.

## JSON and Dict

`Json` is an immutable value. It can hold an object, array, number,
string, Boolean or null. `JSON` is the module name. `Dict` works on
string-keyed JSON objects. A missing key throws an error. A present key
whose value is null succeeds and `JSON.IsNull` returns `true`.

```tara
import JSON
import Dict

func Profile(): void throws {
    make data = try JSON.Parse("{\"name\":\"Tara\",\"versions\":[18,19]}")
    make name = try Dict.Get(data, "name")
    make versions = try Dict.Get(data, "versions")
    make latest = try JSON.At(versions, 1)
    show(try JSON.AsString(name), " ", try JSON.AsInt(latest))
    make updated = try Dict.Set(data, "active", JSON.FromBool(true))
    show(JSON.Stringify(updated))
}

try Profile() catch error {
    show(error)
}
```

```text
Tara 19
{"active":true,"name":"Tara","versions":[18,19]}
```

Run `Tara run examples/json.tara`. Array indices start at zero. `show`
prints compact JSON for a `Json` argument. `JSON.AsString` gives you the
unquoted string to use in Tara. `JSON.Stringify` returns encoded text,
including quotes and escapes for a JSON string.

[JSON signatures](../stdlib/JSON.tara)

```text
JSON.Parse(source: String): Json throws
JSON.Stringify(value: Json): String
JSON.AsString(value: Json): String throws
JSON.AsInt(value: Json): int throws
JSON.AsFloat(value: Json): float throws
JSON.AsBool(value: Json): bool throws
JSON.IsNull(value: Json): bool
JSON.At(value: Json, index: int): Json throws
JSON.Count(value: Json): int throws
JSON.FromString(value: String): Json
JSON.FromInt(value: int): Json
JSON.FromFloat(value: float): Json throws
JSON.FromBool(value: bool): Json
JSON.NewArray(): Json
JSON.Add(items: Json, value: Json): Json throws
JSON.Null(): Json
```

[Dict signatures](../stdlib/Dict.tara)

```text
Dict.New(): Json
Dict.Get(data: Json, key: String): Json throws
Dict.Set(data: Json, key: String, value: Json): Json throws
Dict.Has(data: Json, key: String): bool
Dict.Remove(data: Json, key: String): Json throws
Dict.Keys(data: Json): Json throws
```

- `JSON.Count` accepts an array or object. `JSON.AsInt` requires a signed
  64-bit integer. `JSON.AsFloat` accepts numbers and may round large integers.
  Type mismatches, malformed input and out-of-range indices are checked errors.
- Assigning or passing a `Json` shares the document. `Get` and `At`
  materialize the selected subtree. `Set`, `Remove` and `Add` return a new
  value. Keep the result. The original remains unchanged. `Remove` on an
  absent key leaves the contents unchanged. `Has` returns false for non-objects.
- Keys serialize in sorted order. For repeated keys in input the last
  value wins. `Keys` returns an array of strings. Parsing accepts at most
  1 MiB and documents can nest 64 levels below the root. For long arrays,
  parse once. Repeatedly appending to a growing immutable array copies
  existing elements on each call.

## TCP and UDP

Use an IP address and port, such as `127.0.0.1:9000` or `[::1]:9000`.
Port zero lets the OS select a free port. `Address` gives the local
address after binding. Run [echo.tara](../examples/network/echo.tara)
to try both protocols without setting up another process.

```tara
import TCP
import UDP

func Echo(listener: int): void throws {
    make peer = try TCP.Accept(listener)
    make line = try TCP.ReadLine(peer)
    try TCP.WriteLine(peer, line)
    try TCP.Close(peer)
}

func Demo(): void throws {
    make listener = try TCP.Listen("127.0.0.1:0")
    make address = try TCP.Address(listener)
    make server = spawn Echo(listener)
    sleep(1)
    make client = try TCP.Connect(address)
    try TCP.WriteLine(client, "Hello over TCP")
    show(try TCP.ReadLine(client))
    try await server
    try TCP.Close(client)
    try TCP.Close(listener)

    make inbox = try UDP.Bind("127.0.0.1:0")
    make sender = try UDP.Bind("127.0.0.1:0")
    make target = try UDP.Address(inbox)
    make message = spawn UDP.Receive(inbox)
    try UDP.Send(sender, target, "Hello over UDP")
    show(try await message)
    try UDP.Close(inbox)
    try UDP.Close(sender)
}

try Demo() catch error {
    show(error)
}
```

```text
Hello over TCP
Hello over UDP
```

[TCP signatures](../stdlib/TCP.tara)

```text
TCP.Listen(address: String): int throws
TCP.Connect(address: String): int throws
TCP.Accept(listener: int): int throws
TCP.Address(socket: int): String throws
TCP.ReadLine(socket: int): String throws
TCP.Write(socket: int, message: String): void throws
TCP.Close(socket: int): void throws
TCP.WriteLine(socket: int, message: String): void throws
```

`Listen` returns a listener. Each `Accept` returns a separate connected
stream. `Write` sends UTF-8 text and `WriteLine` adds a newline.
`ReadLine` removes LF or CRLF, preserves a final unterminated line and
reports end-of-stream on the next read. A line can contain up to 1 MiB
including its terminator. Close the stream on a failed read. Use one
reader per stream and serialize writes to preserve ordering.

[UDP signatures](../stdlib/UDP.tara)

```text
UDP.Bind(address: String): int throws
UDP.Address(socket: int): String throws
UDP.Send(socket: int, address: String, message: String): void throws
UDP.Receive(socket: int): String throws
UDP.Close(socket: int): void throws
UDP.ReceiveFrom(socket: int): Json throws
```

`Send` sends one UTF-8 datagram. `Receive` reads one complete message.
`ReceiveFrom` returns a JSON object with `Address` and `Body` strings
so you can reply to the sender. A datagram must fit the OS and network
limits. UDP delivery and ordering are not guaranteed.

## HTTP

The client supports HTTP and HTTPS. HTTPS verifies the peer certificate
using rustls and the bundled web roots. Calls use a shared client within
one execution. They connect directly and return redirects to the caller.
`Get`, `Post` and `PostJSON` return an `HTTP.Response` with `Status: int`
and `Body: String`. Check the status before parsing a body. An HTTP 404
is a response. A broken connection, invalid URL, timeout or invalid UTF-8
body produces a checked error.

```tara
import HTTP
import JSON

func Fetch(url: String): Json throws {
    make response = try HTTP.Get(url)
    if (response.Status != 200) { throw "Expected HTTP 200" }
    return try JSON.Parse(response.Body)
}

func Demo(): void throws {
    make server = try HTTP.Listen("127.0.0.1:0")
    make address = try HTTP.Address(server)
    make client = spawn Fetch("http://" + address + "/data")
    make request = try HTTP.Accept(server)
    try HTTP.RespondJSON(request, 200, JSON.FromInt(42))
    show(try await client)
    try HTTP.Close(server)
}

try Demo() catch error {
    show(error)
}
```

```text
42
```

`Post` sends UTF-8 plain text. `PostJSON` handles serialization and the
JSON content type. The following [local demo](../examples/network/http.tara)
starts a client before waiting for a request, so there is no need to run
a second terminal. Use `Tara run examples/network/http.tara`.

```tara
import HTTP
import JSON
import Dict

func Demo(): void throws {
    make server = try HTTP.Listen("127.0.0.1:0")
    make address = try HTTP.Address(server)
    make payload = try Dict.Set(Dict.New(), "language", JSON.FromString("Tara"))
    make client = spawn HTTP.PostJSON("http://" + address + "/echo?test=1", payload)
    make request = try HTTP.Accept(server)
    if (HTTP.Route(request, "POST", "/echo")) {
        make data = try JSON.Parse(request.Body)
        try HTTP.RespondJSON(request, 201, data)
    } else {
        try HTTP.Respond(request, 404, "Not found")
    }
    make response = try await client
    show(response.Status, " ", response.Body)
    try HTTP.Close(server)
}

try Demo() catch error {
    show(error)
}
```

```text
201 {"language":"Tara"}
```

[HTTP signatures](../stdlib/HTTP.tara)

```text
HTTP.Get(url: String): Response throws
HTTP.Post(url: String, body: String): Response throws
HTTP.PostJSON(url: String, data: Json): Response throws
HTTP.Listen(address: String): int throws
HTTP.Address(server: int): String throws
HTTP.Close(server: int): void throws
HTTP.Accept(server: int): Request throws
HTTP.Route(request: Request, method: String, path: String): bool
HTTP.Respond(request: Request, status: int, body: String): void throws
HTTP.RespondJSON(request: Request, status: int, data: Json): void throws
```

`Accept` returns an `HTTP.Request` with `Id: int`, `Method: String`,
`Path: String` and `Body: String`. `Route` compares the method and path
exactly. The path excludes the query string and keeps percent escapes.
Use `Respond` for plain text or `RespondJSON` for JSON. Both consume the
pending request. Valid final statuses range from 200 through 599.
204 and 304 omit the body. To abandon a request, close its `Id`.
Close the server separately after the last request.

The server handles one plain HTTP request per connection. It accepts
up to 64 headers and 16 KiB of header data. Send bodies with a single
`Content-Length`. Transfer encoding and `Expect` are unsupported.
There is no server TLS, authentication, streaming or connection reuse
on the server side. Keep the demos on loopback.

## SQLite

`SQLite.Open(":memory:")` creates a fresh temporary database for that
connection. Pass a relative path such as `"books.db"` for persistence.
The file is relative to the process working directory. Existing parent
directories must be real directories. Absolute paths, parent traversal,
symbolic links and URI filenames are refused. SQLite is bundled.

[SQLite signatures](../stdlib/SQLite.tara)

```text
SQLite.Open(path: String): int throws
SQLite.Close(db: int): void throws
SQLite.ExecuteWith(db: int, sql: String, params: Json): int throws
SQLite.QueryWith(db: int, sql: String, params: Json): Json throws
SQLite.Execute(db: int, sql: String): int throws
SQLite.Query(db: int, sql: String): Json throws
```

Call `Execute` for one statement without returned columns. It reports
the affected row count for ordinary inserts, updates and deletes.
`Query` accepts a read-only statement with columns. It returns a JSON
array of objects keyed by column name, including an empty array for
no matches. Give duplicate columns distinct aliases using SQL `AS`.

For user data, use `?` placeholders and pass values separately in a JSON
array. Every placeholder needs one scalar parameter. Text, signed
integers, finite reals, Booleans and null are supported. SQLite stores
Booleans as 1 and 0. Use SQL `hex(column)` for binary data.

```tara
import HTTP
import SQLite
import JSON
import Dict

func Books(): void throws {
    make db = try SQLite.Open(":memory:")
    try SQLite.Execute(db, "CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT NOT NULL)")
    make server = try HTTP.Listen("127.0.0.1:0")
    make address = try HTTP.Address(server)
    make book = try Dict.Set(Dict.New(), "title", JSON.FromString("A Reader's Guide"))
    make client = spawn HTTP.PostJSON("http://" + address + "/books", book)

    make request = try HTTP.Accept(server)
    if (HTTP.Route(request, "POST", "/books")) {
        make data = try JSON.Parse(request.Body)
        make title = try Dict.Get(data, "title")
        make params = try JSON.Add(JSON.NewArray(), title)
        try SQLite.ExecuteWith(db, "INSERT INTO books(title) VALUES (?)", params)
        make books = try SQLite.Query(db, "SELECT id, title FROM books ORDER BY id")
        try HTTP.RespondJSON(request, 201, books)
    } else {
        try HTTP.Respond(request, 404, "Not found")
    }

    make response = try await client
    show(response.Status, " ", response.Body)
    try HTTP.Close(server)
    try SQLite.Close(db)
}

try Books() catch error {
    show(error)
}
```

```text
201 [{"id":1,"title":"A Reader's Guide"}]
```

For a transaction, execute `BEGIN`, the writes and `COMMIT` on the same
connection. In the error handler execute `ROLLBACK` and propagate the
original error. Await a pending operation before reusing or closing its
connection. A concurrent operation may report that the database is busy.
Foreign keys are enabled. Application SQL cannot use `ATTACH`, `DETACH`,
`PRAGMA` or extension loading.

Statements have a 64 KiB SQL limit, 256 parameters and 128 columns.
Each result is capped at 10,000 rows and a 4 MiB estimate for names,
values and per-column overhead. Use `LIMIT` with an ordering key to page
large results. A progress handler interrupts long-running statements
after roughly ten million SQLite instructions or five seconds.

## Execution and limits

- `check` and `build` validate signatures without opening sockets or
  databases. `run` and standalone `tvm` grant host access. The Rust
  embedding API rejects network and database calls. Verify the origin
  of programs before running them with the CLI.
- The calling stack waits for its own operation. A bounded pool of up
  to eight workers lets other [tasks](tasks.md) run during I/O. An
  additional simultaneous operation returns a checked error. CPU work
  still runs on a single TVM thread.
- Handles are integers scoped to one execution. There are at most 128
  live handles. A copied integer refers to the same resource. A mismatched
  or closed handle throws. Close handles promptly and await pending
  calls before closing. Remaining resources drop on normal exit.
- Network operations use five-second timeouts. HTTP bodies and individual
  string arguments to host operations are limited to 1 MiB. Output,
  string allocations, document storage and fuel also count against the
  [TVM budgets](bytecode.md#validation-and-limits). Use bounded batches.
- For checked errors use `try` within a throwing function, or `try … as …
  { … } catch error { … }` to recover locally. A TVM trap terminates
  execution. See [checked errors](results.md).
