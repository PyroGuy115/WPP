# Wagner++ Keywords

This is the keyword set for the current language revision. The earlier `command`/`withdraw`/stream proposal was superseded; those words are ordinary identifiers, not aliases.

## Language keywords

| Keyword | Meaning |
| --- | --- |
| `formation` | Declares a structure with fields and methods. |
| `front` | Starts an `if` statement. |
| `otherwise` | Starts an `else` branch. |
| `hold` | Starts a `while` loop. |
| `march` | Starts a C-style three-clause `for` loop. |
| `return` | Returns from the current function. |
| `rally` | Breaks out of the innermost loop. |
| `advance` | Continues the innermost loop. |
| `muster` | Imports a standard module or `.wpp` source file. |
| `constant` | Declares a variable or field that cannot be assigned after initialization. |
| `expose` | Makes following formation members publicly accessible. |
| `conceal` | Makes following formation members accessible only inside their formation. |
| `interface` | Declares required method signatures. |
| `enum` | Declares a nominal enumeration and its variants. |
| `namespace` | Groups declarations under a qualified name. |
| `this` | Refers to the current formation value inside a method. |
| `unsafe` | Marks a block containing raw pointer operations whose safety is the programmer's responsibility. |

`otherwise` may only follow a `front` branch. `rally` and `advance` are valid only inside `hold` or `march` loops.

`nullptr` is a null pointer literal. `claim(size)` and `release(pointer)` are built-in memory functions, not keywords. See [MEMORY_MODEL.md](MEMORY_MODEL.md) for their ownership contract and for the pointer operations that require `unsafe`.

## Built-in types

| Keyword | Initial type |
| --- | --- |
| `void` | Function return type only. |
| `bool` | Boolean. |
| `char` | Unicode scalar value. |
| `byte` | Unsigned 8-bit integer. |
| `int` | Signed 32-bit integer. |
| `i8`, `i16`, `i32`, `i64` | Signed fixed-width integers. |
| `u8`, `u16`, `u32`, `u64` | Unsigned fixed-width integers. |
| `usize` | Unsigned pointer-sized integer (64-bit on the initial target). |
| `float` | IEEE-754 binary32. |
| `double` | IEEE-754 binary64. |
| `string` | UTF-8 string value. |

Pointer types use a C-style suffix, such as `int*`. Arrays use a declaration suffix, such as `int values[4]`.

## Literals and ordinary names

`true` and `false` are boolean literals. `broadcast` is a standard-library function exported by `<wagner/console>`; it is not a keyword. Other names such as `endline` are ordinary identifiers unless a module declares them.

The superseded spellings `command`, `withdraw`, `signal`, `listen`, `accord`, `mutiny`, `parley`, `resolve`, and `ceasefire` are ordinary identifiers in this revision. Conventional C++ words such as `if`, `else`, `while`, `for`, `class`, `struct`, `const`, `public`, and `private` are also ordinary identifiers and are not aliases.
