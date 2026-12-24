[Guide](README.md) / Language reference · [Commands and errors](tools.md)

# Tara 0.21.0 language reference

Use this page to look up syntax while writing a program. For complete
examples, start with the [score report](README.md#build-a-score-report).

## Reserved words

| Purpose | Words |
| --- | --- |
| Declaration and output | `make`, `const`, `show` |
| Control flow | `if`, `else`, `while`, `for`, `match` |
| Type declarations | `struct`, `class`, `enum`, `trait`, `abstract` |
| Member visibility | `public`, `private` |
| Functions | `public`, `func`, `return`, `virtual`, `override` |
| Logical operators | `and`, `or` |
| Literal values | `true`, `false`, `nil` |
| Numeric types | `int`, `float`, `byte`, `int8`, `int16`, `int32`, `int64`, `int128`, `uint8`, `uint16`, `uint32`, `uint64`, `uint128`, `float32`, `float64` |
| Other annotations | `bool`, `char`, `String`, `Json`, `Text`, `void` |

Names match `[A-Za-z_][A-Za-z_0-9]*` with the words above excluded.
Names are case-sensitive and variables and functions share a namespace.
Collection operations are built-in calls. A visible declaration with
the same name takes precedence. For instance, this user-defined `len`
takes an integer.

```tara
func len(x: int): int { return x + 1 }
show(len(4))
```

```text
5
```

Prefer distinct names if the program also uses the built-in operation.

## Task expressions

`spawn Work(input)` queues a function call and returns an inferred task
handle. `await job` consumes it. Both words are contextual. The built-ins
`yield()` and `sleep(milliseconds)` return `void`. See
[concurrent tasks](tasks.md) for transferable types and checked errors.

## Operator precedence

Rows run from tightest to loosest binding. Parentheses override grouping.

| Operators | Meaning | Grouping |
| --- | --- | --- |
| `name(...)`, `name.member`, `name.method(...)`, `(...)` | Call, constructor, member access or grouped expression | Innermost first |
| `expr?` | Unwrap success or return a failure | Postfix |
| `spawn`, `await`, `try`, `-`, `!` | Start or await a task, propagate a checked error, negate a number or Boolean | Right |
| `*`, `/`, `%` | Multiply, divide, remainder | Left |
| `+`, `-` | Add numbers or join strings, subtract numbers | Left |
| `==`, `!=`, `<`, `<=`, `>`, `>=` | Equality and numeric ordering | Left |
| `and`, `&&` | Short-circuit Boolean conjunction | Left |
| `or`, `\|\|` | Short-circuit Boolean disjunction | Left |
| `=`, `+=`, `-=`, `*=`, `/=`, `%=` | Assign to a name or field | Right |

For example, `a or b and c` means `a or (b and c)`. Binary operands and
call arguments evaluate left to right, subject to short-circuiting.
See [arithmetic](values.md#arithmetic) for promotion, rounding and overflow.

## Standard modules

The [standard library reference](standard.md) lists the thirteen bundled
modules, their signatures, error handling and operating costs. Normal
imports prefer local files. A `std.` prefix selects a bundled module.
Module names and members use PascalCase. They are ordinary identifiers,
so you can use aliases. Built-ins keep their lowercase spellings.

| Import | Public names |
| --- | --- |
| [`import JSON`](network.md#json-and-dict) | `Parse`, `Stringify`, `AsString`, `AsInt`, `AsFloat`, `AsBool`, `IsNull`, `At`, `Count`, `FromString`, `FromInt`, `FromFloat`, `FromBool`, `NewArray`, `Add`, `Null` |
| [`import Dict`](network.md#json-and-dict) | `New`, `Get`, `Set`, `Has`, `Remove`, `Keys` |
| [`import TCP`](network.md#tcp-and-udp) | `Listen`, `Connect`, `Accept`, `Address`, `ReadLine`, `Write`, `Close`, `WriteLine` |
| [`import UDP`](network.md#tcp-and-udp) | `Bind`, `Address`, `Send`, `Receive`, `Close`, `ReceiveFrom` |
| [`import HTTP`](network.md#http) | `Response`, `Get`, `Post`, `PostJSON`, `Listen`, `Address`, `Close`, `Request`, `Accept`, `Route`, `Respond`, `RespondJSON` |
| [`import SQLite`](network.md#sqlite) | `Open`, `Close`, `ExecuteWith`, `QueryWith`, `Execute`, `Query` |
| [`import IO`](standard.md#io) | `Input`, `ReadLine`, `Write` |
| [`import File`](standard.md#file) | `Read`, `Write`, `Append`, `Exists` |
| [`import Math`](standard.md#math) | `Pi`, `E`, `Min`, `Max`, `Clamp`, `Abs`, `Floor`, `Ceil`, `Round`, `Sqrt`, `Pow` |
| [`import Strings`](standard.md#strings) | `Trim`, `Upper`, `Lower`, `Length`, `ByteCount`, `Contains`, `StartsWith`, `EndsWith`, `ParseInt`, `FromInt` |
| [`import Collections`](standard.md#collections) | `Range`, `Sum`, `Contains`, `Reverse`, `Sort` |
| [`import Iter`](standard.md#iter) | `Range`, `From`, `Map`, `Filter`, `Take`, `Fold`, `Count`, `Sum`, `Collect` |
| [`import Testing`](standard.md#test-your-project) | `Equal`, `Expect`, `Fail` |

## Collection operations

Use [`Array<T>`](collections.md#choose-an-element-type) for an owned array.
`Array` has special meaning in type annotations only. Leave off annotations
for views. Tara infers `Slice<T>`, `MutSlice<T>` or `TextSlice`.
Use `String` for an immutable string and `Text` for an owned, growable buffer. `len`, `view` and `push` on text
require the corresponding owned or borrowed collection type.

In this table `a` is a named `Array<T>`, `t` is named owned text,
`v` is a named view, `n` has type `T`, `i`, `lo` and `hi` are `int`, and `s` is a
`String`. Ranges include `lo` and exclude `hi`. Omit both bounds for
the entire buffer.

| Call | Accepted input | Result | Cost |
| --- | --- | --- | --- |
| `array()`, `array(2, 4, 6)` | Zero or more values of type `T` | `Array<T>` | Linear in elements, 1–16 bytes each |
| `text(s)` | Immutable string | Text | Linear in bytes |
| `move(a)`, `move(t)` | Owner | Same owner type, source consumed | Constant, no element copies |
| `clone(a)`, `clone(t)`, `clone(v)` | Owner or view | Independent Array or Text | Linear in selected elements or bytes |
| `len(a)`, `len(t)`, `len(v)` | Owner or view | `int` count of elements or UTF-8 bytes | Constant |
| `get(a, i)` | Array, Slice or MutSlice | `T` | Constant |
| `set(a, i, n)` | Array or MutSlice | `nil` | Constant |
| `push(a, n)` | Array and element of type `T` | `nil` | Amortized constant, linear on growth |
| `push(t, s)` | Text and immutable string | `nil` | Amortized linear in appended bytes, may also copy existing bytes on growth |
| `view(a, lo, hi)`, `view(t, lo, hi)` | Array or Text | Slice or TextSlice | Constant, no heap allocation |
| `view_mut(a, lo, hi)` | Array | MutSlice | Constant, no heap allocation |

All collection reads and writes check indices and ranges at runtime.
Printing takes time proportional to the output and uses a line buffer.
[Ownership rules](collections.md) explain which accesses can coexist.

See [struct fields](records.md#keep-an-owned-buffer-in-a-struct) for operations that also accept array and text fields.

## Grammar

This describes one source file. Quoted punctuation is literal. Square
brackets mean optional, braces mean zero or more repetitions, and `|`
separates alternatives. The end of a grammar rule is marked with a
semicolon. In Tara source, only the quoted semicolons represent tokens.

```text
program     = { import } { statement | native | ["public"] (record | class | trait | enumeration | constant) | ";" } ;
import      = ("import" path [alias] | "from" path "import" name [alias] {"," name [alias]}) [";"] ;
path        = name {"." name} ;
alias       = "as" name ;
constant    = "const" name [":" type] "=" expr ;
record      = "struct" name "{" {name ":" type ["," | ";"]} {function} "}" ;
class       = ["abstract"] "class" name [":" name {"," name}] "{" {field} [initializer] {method} "}" ;
initializer = ["public"] "init" "(" [typed {"," typed}] ")" block ;
trait       = "trait" name "{" {["public"] signature [block | ";"]} "}" ;
signature   = "func" name "(" [typed {"," typed}] ")" ":" result ;
field       = ["public" | "private"] name ":" type ["," | ";"] ;
typed       = name ":" type ;
method      = ["public" | "private"] "func" name [generics] "(" [param {"," param}] ")" [":" result] block
            | ["public"] ("virtual" | "override") signature block
            | ["public"] "abstract" signature [";"] ;
enumeration = "enum" name "{" variant {variant} "}" ;
variant     = name ["(" payload ")"] ["," | ";"] ;
block       = "{" {statement | ";"} "}" ;
result      = type | "void" | (payload | "void") "throws" [payload] ;
statement   = declaration | "show" "(" [arguments] ")" | "return" [expr]
            | "if" "(" expr ")" block ["else" block]
            | "while" "(" expr ")" block
            | "for" name "in" expr block
            | "for" "(" [declaration | expr] ";" [expr] ";" [expr] ")" block
            | "match" expr "{" arm {arm} "}"
            | "throw" expr
            | "try" named ["as" binding block] "catch" [binding] block
            | function | expr ;
native      = ["public"] "native" string "func" name "(" [typed {"," typed}] ")" ":" (element | "String" | "void") ["throws" ["String"]] ;
function    = ["public"] "func" name [generics] "(" [param {"," param}] ")" [":" result] block ;
generics    = "<" typeParam {"," typeParam} ">" ;
typeParam   = name [":" name {"+" name}] ;
typeArgs    = "<" type {"," type} ">" ;
arm         = pattern "=>" block [","] ;
pattern     = "_" | name "." name ["(" binding ")"] | ["-"] integer | character | string | "true" | "false"
            | "None" | ("Some" | "Err") "(" binding ")" | "Ok" "(" [binding] ")" ;
binding     = name | "_" ;
declaration = ("make" | "const") name [":" type] "=" expr ;
param       = name [":" type] ;
type        = payload | "Option" "<" payload ">" | "Result" "<" (payload | "void") ["," payload] ">" ;
payload     = element | name | "Json" | "String" | "Text" | "Array" "<" (element | name) ">" | "Weak" "<" name ">" ;
element     = numeric | "bool" | "char" ;
numeric     = "int" | "float" | "byte" | "float32" | "float64"
            | ("int" | "uint") ("8" | "16" | "32" | "64" | "128") ;
arguments   = expr {"," expr} ;
lambda      = (name | "(" [name {"," name}] ")") "=>" (expr | block)
            | "func" "(" [param {"," param}] ")" [":" result] block ;
expr        = lambda | name ["." name] ("=" | "+=" | "-=" | "*=" | "/=" | "%=") expr | disjunction ;
disjunction = conjunction {("or" | "||") conjunction} ;
conjunction = comparison {("and" | "&&") comparison} ;
comparison  = sum {("==" | "!=" | "<" | "<=" | ">" | ">=") sum} ;
sum         = product {("+" | "-") product} ;
product     = unary {("*" | "/" | "%") unary} ;
unary       = ("-" | "!" | "try" | "await") unary | "spawn" named | primary ["?"] ;
primary     = integer | float | string | character | numeric "(" expr ")" | "true" | "false" | "nil"
            | named | "(" expr ")" ;
named       = name ["." name] [[typeArgs] "(" [arguments] ")"] ;
```

- `native` is contextual before a package string at file scope. A
  [native declaration](native.md) accepts at most 16 parameters. Use
  scalar numbers up to 64 bits, `char`, `bool` or `String` for inputs
  and success values. Only the success type can be `void`.
- `public` exports a function, literal constant, struct, class, trait or enum.
  Class members use their own visibility and default to private.
  In expressions, patterns, bounds, base classes and type annotations, an
  imported name can include a module prefix such as `players.Player`.
  Imported files contain imports and declarations only. See [modules](modules.md).
  `init` and `super` are contextual. A class may name one base class first,
  then traits. See [inheritance](inheritance.md) for signature and constructor rules. See [classes](classes.md) for `self`, `weak`, `alive` and `upgrade`. The 0.5 prefix return annotation is
  accepted for compatibility. Numeric type names are single tokens.
- [Type parameters](generics.md) are local to a function or ordinary method.
  Each must appear in an input. `Number` and `Integer` have special meaning
  as constraints. Inside `Array<T>`, `T` must resolve to an element type.
  A type list at a call must end with `>` followed by `(`.
- `character` is one [Unicode scalar](values.md#explicit-types-and-constants) in single quotes.
- `integer` is one or more decimal digits. `float` is decimal digits,
  a point and more decimal digits. A leading minus is a unary operator.
- `string` is a double-quoted sequence of UTF-8 characters with
  [escapes](values.md#strings-and-output). It can span lines.
- Outside strings, ASCII whitespace separates tokens and `#` begins a
  line comment. Newlines can occur inside expressions.
- `return` is legal only inside a function. A bare return ends at `;`
  or the closing brace. A member access needs a named receiver.
  See [structs, classes, enums and match](records.md) for field and pattern restrictions.
- `throws` after a success type defaults to `String` errors. In this
  form use `return` for success, `throw` for a failure and `try` to
  propagate a compatible failure. `try call() as value { ... } catch e { ... }`
  handles a result locally. The success and error names are block-local.
  These words are contextual. See [checked errors](results.md).
- `Option` and `Result` name built-in types. `Some`, `None`, `Ok` and `Err`
  have special meaning in expressions and patterns. `Result<T>` defaults
  to `String` errors. Payloads exclude other payload enums, functions and
  borrowed views. See [error handling](results.md) for `?` and move rules.
- This grammar covers parsing. Scope, types, ownership and the selected
  execution mode impose additional checks.

## Implementation limits

These are current implementation defaults. They can change with the
compiler and runtime. Depth counts nested operations, so a nesting limit
cannot be treated as a guaranteed number of recursive calls.

| Resource | Limit |
| --- | --- |
| Source span offsets | Unsigned 32-bit UTF-8 byte offsets, one extra byte per file for EOF |
| Local modules | 1,024 files including the entry, 64 active files per import chain, 64 components per dotted path |
| Enum declarations, templates and specializations | 4,096 entries, up to 1,024 variants per enum |
| Parser nesting | 96 nested parsing operations |
| Binary expression chain | 128 operators per chain, subject to the expression depth checks |
| Resolver and type-checker depth | 128 each |
| Interpreter execution depth | 128 nested evaluation steps |
| Struct, class and trait declarations | 4,096 combined, 1,024 fields per layout including inherited fields |
| Supertypes | 32 per class including inherited classes and traits |
| Inherited initializer expansion | 4 MiB budget across the project, charging inherited initializer spans and 16 bytes per field per layer |
| Generic signatures | 16 type parameters per function, 32 constraints per parameter |
| Specialization work | 1,000,000 statement and expression visits across function bodies, including definition checks |
| Function specializations | 4,096 per program including definition checks |
| TBC artifact | 16 MiB, 4,097 functions including entry, 8,192 blocks per function |
| TBC instructions, terminators and argument lists | 1,000,000 combined |
| TVM frames and live slots | 4,096 frames including entry and 1,048,576 slots |
| TVM execution | 100 million fuel units |
| File read and console line | Up to 8 MiB and 1 MiB respectively |
| TVM output including file writes | 16 MiB |
| TVM string concatenation, standard and native String results and errors | 64 MiB of cumulative result bytes |
| TVM collection payloads, struct and object storage | 64 MiB of cumulative creation, append and copy bytes |

Fuel counts work such as dispatching instructions, setting up call slots
and processing argument lists. It is independent of elapsed time. Buffer
budgets count payloads over the run. Freeing a buffer releases its memory
without refunding that budget. Actual process memory also includes spare
capacity, descriptors, stacks and other allocations. See
[runner options](tools.md#choose-an-execution-mode) for configurable limits.

## Scope of this version

A program has one `.tara` entry file and optional local modules or [installed packages](packages.md).
[Native adapters](native.md) require a trusted build for each target.
Multiple base classes, nested structs, nested payload enums and binary
file I/O are outside 0.21. The compiler emits portable `.tbc` files.
[Native builds](performance.md#build-a-native-executable) support a
subset of scalar programs. For the distribution format, see the
[TBC 1.0 specification](bytecode.md#wire-format) and
[TBC extensions](bytecode.md#tbc-11-extension).

[Back to the language guide](README.md) · [Tools and diagnostics](tools.md)
