# Wagner++ Keywords

This list defines the language spellings and their status in the initial design. `docs/LANGUAGE_SPEC.md` defines their grammar and semantics.

## Language keywords

| Keyword | Meaning and initial status |
| --- | --- |
| `command` | Declares a function or method. |
| `formation` | Declares a class-like value type with fields and methods. |
| `accord` | Declares a contract of required method signatures. Formations may implement accords. |
| `front` | Conditional statement (`if`). |
| `otherwise` | Alternative branch (`else`). |
| `hold` | Conditional loop (`while`). |
| `march` | Three-clause loop (`for`). |
| `withdraw` | Return from the current command. |
| `rally` | Exit the innermost loop (`break`). |
| `advance` | Continue the innermost loop (`continue`). |
| `muster` | Import a standard module or source file. |
| `mutiny` | Throw a string exception. |
| `parley` | Begin a string exception-handling block (`try`). |
| `resolve` | Catch the exception from a `parley` block (`catch`). |
| `signal` | Standard output stream expression; requires `<wagner/io>`. |
| `listen` | Standard input stream expression; requires `<wagner/io>`. |
| `ceasefire` | Terminate the process successfully. |

## Initial types and type-related words

| Word | Status |
| --- | --- |
| `void` | Supported function return type; not a value type. |
| `bool` | Supported boolean type. |
| `char` | Supported Unicode scalar type. |
| `int` | Supported signed 32-bit integer type. |
| `float` | Supported IEEE-754 binary32 type. |
| `double` | Supported IEEE-754 binary64 type. |
| `string` | Supported UTF-8 string value type. |
| `auto` | Supported variable declaration specifier; infers a value type from an initializer. |
| `const` | Makes a variable or field immutable after initialization. |

Fixed-width integer types are planned as `int8`, `int16`, `int32`, `int64`, `uint8`, `uint16`, `uint32`, and `uint64`. They are not in the initial type system. `int` remains signed 32-bit.

## Other reserved words

`true` and `false` are boolean literals. `public` and `private` are formation access labels. `this` refers to the current formation value inside a method.

The lexer also reserves `nullptr`, `long`, `short`, `signed`, `unsigned`, `static`, `protected`, `new`, and `delete` for possible future language features. The initial grammar does not accept them as declarations or expressions. In particular, pointers, allocation, static members, protected inheritance, and the corresponding C++ type modifiers are not supported initially.

The C++ spellings `if`, `else`, `while`, `for`, `return`, `break`, `continue`, `import`, `throw`, `try`, `catch`, `class`, and `struct` are not Wagner++ keywords or aliases. They remain ordinary identifiers.

## Standard-library names

`endline` is not a keyword. It is a name exported by `<wagner/io>` and writes a newline and flushes output. Names exported by `<wagner/math>` are specified by the standard library, not by the keyword set.
