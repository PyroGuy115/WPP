# Wagner++ Language Specification

## Status

This is the official specification for the current Wagner++ syntax. The earlier proposal using `command`, `withdraw`, `signal <<`, and `listen >>` has been superseded. Those spellings are not aliases in this revision.

Wagner++ is statically typed and uses C++-style declarations, braces, parentheses, semicolons, functions, structures, operators, and member access. The compiler is implemented in Rust. `wpp check` parses and semantically validates a program; `wpp build` lowers validated programs to optimized LLVM IR and native Linux x86-64 ELF output. The first native standard-library surface is `<wagner/console>`. The compiler does not use C/C++ as an intermediate language or an interpreter as its primary execution model.

## Source files and lexical rules

Source uses UTF-8 and `.wpp` filenames. Identifiers start with an ASCII letter or `_` and continue with ASCII letters, digits, or `_`. Names are case-sensitive. `//` starts a line comment; `/* ... */` starts and ends a non-nesting block comment. Whitespace and comments may occur between tokens.

Integer literals are decimal, `0x` hexadecimal, or `0b` binary; underscores may separate digits. Floating-point literals use decimal notation and may end in `f` or `F` for `float`; otherwise they have type `double`. Character and string literals accept `\\`, `\"`, `\'`, `\n`, `\r`, `\t`, and `\0`. A character literal contains exactly one Unicode scalar. Literal newlines, unsupported escapes, malformed numbers, and unterminated literals are errors.

The lexer records filename, line, column, and byte offsets. Frontend and semantic diagnostics identify the source position and include a source excerpt when the source is available.

## Translation units and imports

An import must appear before declarations. Module imports use angle brackets; quoted imports are paths relative to the importing `.wpp` file.

```wpp
muster <wagner/console>;
muster "utilities.wpp";
```

The current semantic analyzer knows `<wagner/console>` and `<wagner/math>` as built-in module paths. `broadcast(...)` is provided by `<wagner/console>`. Quoted imports are parsed and loaded by `wpp check`; imported declarations participate in name and type analysis. Import aliases and selective imports are not supported.

## Declarations and types

```ebnf
translation-unit      = { import }, { declaration }, EOF ;
import                = "muster", ( string-literal | "<", module-path, ">" ), ";" ;
module-path           = identifier, { "/", identifier } ;
declaration           = function | variable | formation | interface
                      | enumeration | namespace ;
function              = return-type, identifier, "(", [ parameters ], ")",
                        ( block | ";" ) ;
parameters            = parameter, { ",", parameter } ;
parameter             = type, identifier, { "[", "]" } ;
variable              = [ "constant" ], type, identifier, { array-dimension },
                        [ "=", expression ], ";" ;
array-dimension       = "[", expression, "]" ;
type                  = builtin-type | qualified-name, { "*" } ;
return-type           = "void" | type ;
```

The built-in value types are `bool`, `char`, `byte`, `int`, `float`, `double`, `string`, `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32`, `u64`, and `usize`. `void` is only valid as a function return type or as the pointee of `void*`. A declared formation or enum name is also a type. Pointer types use suffix stars (`int*`, `char**`). Array dimensions follow a variable's name (`int values[8];`); an unsized array dimension is accepted for parameters. `nullptr` is the null pointer literal.

Declarations use C++-style order: `int age = 25;`, `int add(int a, int b)`, and `formation Player { ... };`. A function ending in `;` is a prototype; a function with a body is a definition. A prototype and its definition must have the same return and parameter types. Parameter names are required. Functions may be overloaded by parameter types, but not by return type alone. Recursive calls and calls to functions declared later in the same analyzed module set are supported.

`constant` variables and fields require an initializer and cannot be assigned or incremented. A local numeric, boolean, character, or pointer variable without an initializer is considered uninitialized; reading it before assignment is an error. Globals, strings, arrays, and default formation values are default-initialized. `auto`, references, templates, constructors with arguments, and multiple declarators in one statement are not supported.

## Functions, statements, and scopes

```wpp
void greet() {
    broadcast("Hello!");
}

int add(int a, int b) {
    return a + b;
}

int main() {
    greet();
    return add(10, 20);
}
```

The supported statement forms are blocks, local declarations, expression statements, empty statements, `front`/`otherwise`, `hold`, `march`, `return`, `rally`, `advance`, and `unsafe` blocks. Simple statements end with semicolons. Conditions for `front`, `hold`, and `march` must have type `bool`; no implicit truthiness conversion is performed.

```ebnf
statement       = block | variable | expression, ";" | ";"
                | "front", "(", expression, ")", statement,
                  [ "otherwise", statement ]
                | "hold", "(", expression, ")", statement
                | "march", "(", [ for-init ], ";", [ expression ], ";",
                  [ expression ], ")", statement
                | "return", [ expression ], ";" | "rally", ";" | "advance", ";"
                | "unsafe", block ;
block           = "{", { statement }, "}" ;
for-init        = variable-without-semicolon | expression ;
```

Every block creates a lexical scope. A `march` initializer is visible in the loop condition, update, and body, but not after the loop. Inner scopes may shadow outer locals. Parameters are in scope throughout the function body. Formation fields may be referenced by name inside their own methods, subject to their declared access. `rally` and `advance` are valid only within a loop. A non-void function must return a compatible value on all control-flow paths recognized by the analyzer; a void function may use `return;` but may not return a value.

## Formations, access, interfaces, enums, and namespaces

```wpp
formation Player {
conceal:
    int health;

expose:
    int level;
    void damage(int amount) {
        health -= amount;
    }
};
```

Formations are nominal value types with fields and inline methods. Members are concealed by default. `expose:` and `conceal:` labels set access for following members. Outside the formation, only exposed fields and methods can be accessed. Formations have a default value initialization; argument-taking constructors, inheritance, and virtual dispatch are not implemented. `this` can be used in a method to access the current formation value. Direct or array-contained recursive value layouts are rejected; pointer recursion is allowed.

Interfaces list required method prototypes. A formation can implement interfaces by naming them after a colon; required methods must match by name, return type, and ordered parameter types and must be exposed.

```wpp
interface Damageable {
    void damage(int amount);
};

formation Player : Damageable {
expose:
    int health;
    void damage(int amount) { health -= amount; }
};
```

Enums declare named variants, referenced with scope qualification (`Color::Red`). Namespaces qualify declarations using `::` (`game::calculate`). Interfaces cannot be used as value types.

## Expressions and operators

Expressions include literals, identifiers, parentheses, function calls, member access (`.` or `->`), array indexing, unary operators, binary operators, assignments, and the conditional expression `?:`. Expressions are parsed with C++-style precedence for the operators implemented by this frontend:

| Binding (tightest first) | Operators | Associativity |
| --- | --- | --- |
| Postfix | calls `()`, member access `.`/`->`, indexing `[]`, postfix `++ --` | Left to right |
| Prefix | `++ -- + - ! ~ & *` | Right to left |
| Multiplicative | `* / %` | Left to right |
| Additive | `+ -` | Left to right |
| Relational | `< <= > >=` | Left to right |
| Equality | `== !=` | Left to right |
| Bitwise AND, XOR, OR | `&`, `^`, `|` | Left to right |
| Logical AND, OR | `&&`, `||` | Left to right, short-circuiting |
| Conditional | `?:` | Right to left |
| Assignment | `= += -= *= /= %= &= |= ^=` | Right to left |
| Comma | `,` | Left to right |

The parser recognizes additional shift tokens lexically, but shift expressions are not yet part of the parsed language. Expressions are not implicitly treated as statements with special stream behavior; output is an ordinary function call such as `broadcast(value)`.

## Type checking rules

- There are no implicit boolean/numeric conversions. Conditions require `bool`.
- Numeric arithmetic requires a safe common numeric type. `+` also concatenates two strings. `%`, bitwise operators, and `~` require integer types.
- Relational comparisons require compatible numeric types. Equality supports compatible numeric types and matching `bool`, `char`, `string`, enum, or pointer types.
- The analyzer permits lossless widening between integer types, `float` to `double`, and integer-to-float conversions only when every source value is exactly representable. Narrowing conversions are rejected except integer literals whose value fits the destination type.
- Assignment, initialization, function arguments, and returns use those conversion rules. Pointer assignments accept matching pointee types and conversions between `void*` and object pointers; `nullptr` converts to any pointer type. An array can decay to a pointer to its element type or bind to a compatible unsized array parameter. The analyzer rejects taking a mutable pointer to a constant.
- Unary `&` requires a mutable lvalue. Unary `*` requires a pointer and an `unsafe` block. Pointer indexing, indexing an unsized array parameter, pointer member access, pointer arithmetic/increment/decrement, pointer subtraction, and relational pointer comparisons also require `unsafe`. Pointer equality is allowed outside unsafe blocks. `claim(size)` returns `void*`; `release(pointer)` deallocates a pointer returned by `claim`, and both are built-in functions.
- Indexing requires an integer index and an array or pointer base. Constant out-of-bounds indices into fixed arrays are rejected, and dynamic indices into fixed arrays receive a native runtime bounds check. Pointer and unsized-array indexing has no runtime bounds metadata.
- Function calls validate arity and argument conversions. Overload selection prefers the lowest conversion cost and diagnoses ambiguity. `broadcast` accepts the displayable scalar, string, enum, or pointer types when `<wagner/console>` is imported.
- Structure member lookup checks member existence and `expose`/`conceal` access. Method calls apply the same overload and access checks. Since methods have no const qualifier yet, calling a method on a constant formation value is rejected.

The `int` type is signed 32-bit, fixed-width integer types have the width and signedness in their names, `byte` and `u8` are both unsigned 8-bit types with lossless conversions between them, and `usize` is 64-bit for the initial Linux x86-64 target. `char` holds one Unicode scalar. Floating values use IEEE-754 binary32 and binary64. The backend checks runtime indices into fixed arrays and uses LLVM's natural target layout for formations. Raw pointers remain unchecked and can cause undefined behavior; see [MEMORY_MODEL.md](MEMORY_MODEL.md) for allocation, lifetime, alignment, `unsafe`, and layout rules.

## Diagnostics and compiler boundary

Lexical, syntax, and semantic failures prevent `wpp check` or `wpp build` from succeeding. `validate_file` returns a `ValidatedProgram` only after parsing and semantic analysis both succeed. Code generation accepts that validated representation, never an unchecked AST. `wpp build --emit-llvm` writes optimized, verified LLVM IR; `--emit-obj` writes an x86-64 object; regular builds link an ELF executable. `wpp run` compiles and runs a temporary native executable. See [ARCHITECTURE.md](ARCHITECTURE.md) for the toolchain and current backend boundary.
