# Tara source language 0.1

This is the interpreter baseline at `3224531`. The version labels a set of
rules and fixtures, independent of the Cargo package version. The CLI accepts
one UTF-8 file ending in `.tara`. Success exits 0. A parse or runtime failure
exits 1, reports to stderr and stops. Parsing precedes all execution.

## Tokens and grammar

Names match `[A-Za-z_][A-Za-z_0-9]*` excluding the alphabetic terminals below.
Case matters. Decimal integers contain one or more digits. A decimal float
requires digits on both sides of a point. The minus sign is a separate token.
Double-quoted strings can span lines. They decode `\n`, `\t`, `\r`, `\\`
and `\"`. Other escapes keep the backslash. Outside strings, ASCII whitespace
separates tokens and `#` comments run to a line feed or EOF.

In this EBNF brackets mean optional and braces mean repetition. Quoted
punctuation denotes literal tokens. The parser consumes the longest matching
expression across line breaks. Use a semicolon to end a bare return before
another statement. A line feed alone does not end an expression.

```text
program    = { statement | ";" } ;
block      = "{" program "}" ;
statement  = declaration | "show" "(" [args] ")" | "return" [expr]
           | "if" "(" expr ")" block ["else" block]
           | "while" "(" expr ")" block
           | "for" "(" [declaration | expr] ";" [expr] ";" [expr] ")" block
           | "func" [type | "void"] name "(" [param {"," param}] ")" block
           | expr ;
declaration = "make" name "=" expr ;
param      = name [":" type] ;
type       = "int" | "float" | "String" | "bool" ;
args       = expr {"," expr} ;
expr       = name "=" expr | logicalOr ;
logicalOr  = logicalAnd {("or" | "||") logicalAnd} ;
logicalAnd = comparison {("and" | "&&") comparison} ;
comparison = sum {("==" | "!=" | "<" | "<=" | ">" | ">=") sum} ;
sum        = product {("+" | "-") product} ;
product    = unary {("*" | "/" | "%") unary} ;
unary      = ("-" | "!") unary | primary ;
primary    = integer | float | string | "true" | "false" | "nil"
           | name ["(" [args] ")"] | "(" expr ")" ;
```

## Evaluation

| Construct | Rule |
| --- | --- |
| Statements | Execute in order. A block introduces a fresh scope on each entry. |
| Assignment | Evaluate right to left for chained assignments. Store into the nearest lexical binding and yield the assigned value. |
| Declaration | Evaluate the initializer first. Update an existing visible binding in the same function or script, otherwise create a local. A for-header declaration always creates a loop local. |
| Functions | Bind on execution, with access to the defining scope. Direct recursion works. An expired defining scope makes calls fail. Names are looked up at execution time. |
| Calls | Check arity and evaluate arguments left to right, checking each typed parameter. Parameters have distinct names. Untyped parameters accept any value. No implicit conversion at typed boundaries. |
| Return | Valid only inside a function. Unwind all enclosing blocks of that call. A bare return or fallthrough yields nil. Void accepts only nil. Check a declared return type on exit. |
| Booleans | False, numeric zero and nil are falsey. Everything else is truthy. Logical operators return bool and skip an unnecessary right operand. |
| Loops | For runs initialization once, then condition, body and update in that order. Omitted condition means true. Return skips update. While checks before each iteration. |
| Arithmetic | Evaluate operands left to right. Equal precedence associates left. Signed 64-bit integer overflow and division or remainder by zero fail. Division truncates toward zero. Remainder follows the dividend. The minimum integer literal is valid with unary minus. |
| Floating point | Binary64. Literals must be finite. Mixed arithmetic and ordering convert int to float, potentially losing precision. Equality distinguishes integer and float values. |
| Text and output | String addition concatenates. Show evaluates arguments in order, concatenates their displayed forms without separators and emits one LF. Booleans use lowercase. Nil displays as nil. |

The interpreter imposes nesting limits. They are implementation limits,
not promises about portable call depth.

## Compatibility decisions for the next revision

| Earlier code | Migration and reason |
| --- | --- |
| `make n=0 make n=n+1` | Write `make n=0 n=n+1`. A declaration must never silently mutate an existing value. Diagnose repeated declarations inside loop bodies to prevent accidental endless loops. |
| `func read(){return x} make x=1` | Move `make x=1` above the function. Resolve every use before execution, even in skipped branches. A function can refer to itself. |
| `if(n){}` with integer n | Write `if(n != 0){}`. Use bool for conditions and logical operands. |
| `show(1 == 1.0)` | Preserve type-sensitive equality. Use like-typed literals for numeric equality. Keep existing arithmetic promotion until explicit conversions are available. |
| `func id(x){return x}` | Keep this spelling for inferred generic identity. Explicit annotations remain contracts. Public module signatures will require types. |
| `func void log(){return nil}` | Prefer bare return. Retain nil for compatibility until optional values exist. |
| Shared buffer assignment | Future owned buffers move by default. Borrow for a view, explicitly clone for a copy and require exclusive access to mutate. Existing scalars remain copyable. |

## Conformance

Run `cargo test --locked`. The examples directory here records the complete
stdout of each shipped program. A terminal space is encoded as `\s` before
LF. The harness also checks exit status and stderr. Preserve these artifacts
across compatible source migrations. Test intentional changes against a new
revision with an explicit migration note.
