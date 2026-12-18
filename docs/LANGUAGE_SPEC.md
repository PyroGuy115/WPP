# Wagner++ Language Specification

## Status and conformance

This document defines Wagner++'s initial syntax and intended semantics. The compiler currently tokenizes source and parses the supported declarations, statements, and expressions into a structured AST. Semantic analysis, type checking, code generation, and executable building are not implemented yet; parsing a program does not establish that it is semantically valid or executable.

The language is statically typed and uses C++-style declarations, functions, formations, expressions, braces, parentheses, semicolons, and member access. Its control-flow, import, exception, stream, and termination words use Wagner++ spellings. The intended target is native Linux x86-64 ELF through LLVM. C or C++ is not an intermediate language, and an interpreter or virtual machine is not the primary execution model.

## Source files and translation units

Source files use UTF-8 and the `.wpp` extension. A translation unit has zero or more imports followed by zero or more declarations. Imports are only allowed before declarations. `//` begins a line comment and `/* ... */` delimits a non-nesting block comment.

Names are case-sensitive. An identifier starts with an ASCII letter or `_` and continues with ASCII letters, digits, or `_`. A name may not be a reserved keyword. Unicode is supported in string and character literals, but not in identifiers in the initial language.

## Grammar notation

The grammar below uses EBNF: `{ x }` means zero or more repetitions, `[ x ]` means optional, and quoted text denotes a token. Whitespace and comments may appear between tokens. `identifier`, `integer-literal`, `floating-literal`, `character-literal`, and `string-literal` are lexical tokens.

### Translation units and imports

```ebnf
translation-unit       = { import-declaration }, { top-level-declaration }, EOF ;
import-declaration     = "muster", import-path, ";" ;
import-path            = string-literal | "<", module-path, ">" ;
module-path            = identifier, { "/", identifier } ;
top-level-declaration  = function-declaration
                       | formation-declaration
                       | accord-declaration
                       | variable-declaration ;
```

Angle-bracket paths name compiler or standard-library modules, such as `<wagner/io>`. A quoted path names a `.wpp` source file relative to the importing file. Imports are resolved once; duplicate imports are harmless and import cycles are errors. Names exported by imports enter the importing module's top-level scope. Aliases and selective imports are not part of the initial language.

`<wagner/io>` provides the `signal` and `listen` streams and the `endline` output manipulator. A program that uses those names must import that module. `<wagner/math>` is a reserved standard-library path; its routines will be specified with the standard library. No math API is part of the initial core language.

### Lexical forms

```ebnf
identifier             = identifier-start, { identifier-start | digit } ;
identifier-start       = ascii-letter | "_" ;
digit                  = "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" ;
decimal-digits         = digit, { digit | "_", digit } ;
integer-literal        = decimal-digits
                       | ( "0x" | "0X" ), hex-digit, { hex-digit | "_", hex-digit }
                       | ( "0b" | "0B" ), binary-digit, { binary-digit | "_", binary-digit } ;
floating-literal       = decimal-digits, ".", [ decimal-digits ], [ exponent ], [ "f" | "F" ]
                       | ".", decimal-digits, [ exponent ], [ "f" | "F" ]
                       | decimal-digits, exponent, [ "f" | "F" ] ;
exponent               = ( "e" | "E" ), [ "+" | "-" ], decimal-digits ;
```

`hex-digit` is an ASCII decimal digit or `a`–`f`/`A`–`F`; `binary-digit` is `0` or `1`. Integer literals are decimal unless they use the explicit hexadecimal or binary prefix; leading zero does not imply octal. A character literal is a single-quoted Unicode scalar or supported escape. A string literal is a double-quoted sequence of Unicode scalars and supported escapes; neither literal may contain an unescaped newline.

`ascii-letter` is `A`–`Z` or `a`–`z`. The supported escape sequences are `\\`, `\"`, `\'`, `\n`, `\r`, `\t`, and `\0`.

## Canonical examples

### Hello World and declarations

```wpp
muster <wagner/io>;

command int main() {
    int age = 25;
    double price = 19.99;
    char grade = 'A';
    bool active = true;
    const int maximum = 100;
    auto number = 42;

    signal << "Hello from Wagner++!" << endline;
    withdraw 0;
}
```

### Functions and control flow

```wpp
muster <wagner/io>;

command int add(int a, int b) {
    withdraw a + b;
}

command int main() {
    int result = add(10, 20);
    front (result >= 30) {
        signal << result << endline;
    } otherwise {
        signal << "Too small" << endline;
    }

    hold (result < 40) {
        result++;
    }

    march (int i = 0; i < 10; i++) {
        signal << i << endline;
    }
    withdraw 0;
}
```

### Formations and accords

```wpp
muster <wagner/io>;

accord Introducible {
    command void introduce();
};

formation Person : Introducible {
public:
    string name;
    int age;

    command void introduce() {
        signal << "My name is " << name << endline;
    }
};
```

### Input and quoted imports

```wpp
muster <wagner/io>;
muster <wagner/math>;
muster "utilities.wpp";

command int main() {
    int age;
    signal << "Enter your age: ";
    listen >> age;
    signal << "Your age is " << age << endline;
    withdraw 0;
}
```

### Types and declarations

```ebnf
value-type             = "bool" | "char" | "int" | "float" | "double"
                       | "string" | identifier ;
return-type            = "void" | value-type ;
variable-type          = value-type | "auto" ;
variable-declaration   = [ "const" ], variable-type, identifier,
                         [ "=", expression ], ";" ;
variable-declaration-without-semicolon
                       = [ "const" ], variable-type, identifier,
                         [ "=", expression ] ;
function-declaration   = "command", return-type, identifier, "("
                         [ parameter-list ], ")", ( block | ";" ) ;
parameter-list         = parameter, { ",", parameter } ;
parameter              = value-type, identifier ;
accord-declaration     = "accord", identifier, "{",
                         { function-signature }, "}", ";" ;
function-signature     = "command", return-type, identifier, "("
                         [ parameter-list ], ")", ";" ;
```

Declarations use C++-style order: `int age = 25;` and `command int add(int a, int b)`. A function declaration ending in `;` is a prototype; a declaration with a block is a definition. Function parameter names are required, including in prototypes. Parameters are passed by value. `void` is valid only as a return type; an empty parameter list is written `()`.

One variable is declared per statement. `const` variables and fields require an initializer. `auto` variables also require an initializer, and their type is inferred from that expression; `auto` is not valid for parameters, fields, or function return types. `void` is not a value type and cannot be used for a variable, field, or parameter.

Top-level variables are module globals. Variables declared in a block are local to that block. A local initializer is evaluated when its declaration executes; a field initializer is evaluated for each new formation value. Global initializers are evaluated before `main` in import order and then source order. They may use literals, earlier `const` globals, parentheses, and pure operators, but may not call functions or read mutable globals. A variable without an initializer receives its type's default value: `false`, the zero character, numeric zero, an empty string, or a recursively default-initialized formation value. Global variables receive their default values before explicit initializers are applied. `const` prevents assignment after initialization.

### Formations

```ebnf
formation-declaration  = "formation", identifier, [ ":", accord-list ], "{",
                         { member-declaration }, "}", ";" ;
accord-list            = identifier, { ",", identifier } ;
member-declaration     = access-label | field-declaration | method-declaration ;
access-label           = ( "public" | "private" ), ":" ;
field-declaration      = [ "const" ], value-type, identifier,
                         [ "=", expression ], ";" ;
method-declaration     = "command", return-type, identifier, "("
                         [ parameter-list ], ")", block ;
```

A `formation` declares a nominal value type with fields and `command` methods. As in C++, the declaration ends with a semicolon. Members are private by default. `public:` and `private:` change the access of following members until another access label. Access is checked at each use. Fields are laid out and default-initialized in declaration order. A field initializer is evaluated for each new value. If no initializer is supplied, the field receives its type's default value.

An `accord` declares public method signatures and no storage. A formation following `: AccordName` promises to implement that contract. It must define a public method with the same name, return type, and ordered parameter types; parameter names do not need to match. A formation can implement multiple comma-separated accords. Accord conformance is checked statically; accords are not value types and do not provide runtime dynamic dispatch. Accords cannot extend other accords initially.

Formations have an implicit default initializer and value semantics: assignment, parameter passing, and returns copy the value. By-value recursive field layouts are invalid because they would have infinite size. Custom constructors, destructors, class inheritance, pointers, references, arrays, templates, out-of-line method definitions, and operator overloading are outside the initial language. Methods are defined in the formation body and called with `object.method(...)`; `.` is the initial member-access operator. Inside an instance method, an unqualified name can refer to a field or method, and `this` is a non-reassignable lvalue alias to the current formation value. A const formation value cannot be modified through fields or methods, and cannot call a method because the initial syntax has no const-method qualifier.

### Statements and control flow

```ebnf
block                  = "{", { statement }, "}" ;
statement              = block
                       | variable-declaration
                       | expression, ";"
                       | ";"
                       | "front", "(", expression, ")", statement,
                         [ "otherwise", statement ]
                       | "hold", "(", expression, ")", statement
                       | "march", "(", for-initializer, ";",
                         [ expression ], ";", [ expression ], ")", statement
                       | "withdraw", [ expression ], ";"
                       | "rally", ";"
                       | "advance", ";"
                       | "mutiny", expression, ";"
                       | "parley", block, "resolve", "(", "string",
                         identifier, ")", block
                       | "ceasefire", ";" ;
for-initializer        = variable-declaration-without-semicolon
                       | [ expression ] ;
```

`otherwise` binds to the nearest unmatched `front`. The condition of `front` and `hold` must have type `bool`; Wagner++ does not use implicit truthiness. In a `march`, the initializer, condition, and update are independently optional. A variable declared by the initializer is visible through the condition, update, and loop body, then leaves scope.

`rally` exits the innermost enclosing `hold` or `march`; `advance` begins its next iteration. Both are errors outside a loop. `withdraw expr;` returns a value from a non-void command; `withdraw;` is only valid in a void command. A void command that reaches its closing brace returns implicitly. Every path through a non-void command must return a value or terminate. `ceasefire;` immediately terminates the process with status zero.

`mutiny` throws a value of type `string`. `parley` must have one `resolve (string name)` handler, which catches the first matching string exception from its body. The handler variable is scoped to the `resolve` block. Exceptions propagate through called functions to an enclosing handler; an uncaught exception prints its message and terminates with a nonzero status. Other exception types, multiple handlers, and `finally` are not in the initial language.

### Expressions

```ebnf
expression             = assignment-expression,
                         { ",", assignment-expression } ;
assignment-expression  = conditional-expression,
                         [ assignment-operator, assignment-expression ] ;
conditional-expression = logical-or-expression,
                         [ "?", expression, ":", conditional-expression ] ;
logical-or-expression  = logical-and-expression, { "||", logical-and-expression } ;
logical-and-expression = bitwise-or-expression, { "&&", bitwise-or-expression } ;
bitwise-or-expression  = bitwise-xor-expression, { "|", bitwise-xor-expression } ;
bitwise-xor-expression = bitwise-and-expression, { "^", bitwise-and-expression } ;
bitwise-and-expression = equality-expression, { "&", equality-expression } ;
equality-expression    = relational-expression,
                         { ( "==" | "!=" ), relational-expression } ;
relational-expression  = shift-expression,
                         { ( "<" | "<=" | ">" | ">=" ), shift-expression } ;
shift-expression       = additive-expression,
                         { ( "<<" | ">>" ), additive-expression } ;
additive-expression    = multiplicative-expression,
                         { ( "+" | "-" ), multiplicative-expression } ;
multiplicative-expression = unary-expression,
                            { ( "*" | "/" | "%" ), unary-expression } ;
unary-expression       = ( "+" | "-" | "!" | "~" | "++" | "--" ), unary-expression
                       | postfix-expression ;
postfix-expression     = primary-expression,
                         { "(", [ argument-list ], ")"
                         | ".", identifier
                         | "++"
                         | "--" } ;
argument-list          = assignment-expression,
                         { ",", assignment-expression } ;
primary-expression    = identifier | literal | "this" | "signal" | "listen"
                       | "(", expression, ")" ;
assignment-operator   = "=" | "+=" | "-=" | "*=" | "/=" | "%="
                       | "&=" | "|=" | "^=" | "<<=" | ">>=" ;
literal                = integer-literal | floating-literal
                       | character-literal | string-literal
                       | "true" | "false" ;
```

Calls, member access, and postfix increments bind most tightly. The remaining operators, from highest to lowest precedence, are:

| Precedence | Operators | Associativity |
| --- | --- | --- |
| 1 | `()` call, `.` member access, postfix `++ --` | Left to right |
| 2 | prefix `++ -- + - ! ~` | Right to left |
| 3 | `* / %` | Left to right |
| 4 | `+ -` | Left to right |
| 5 | `<< >>` | Left to right |
| 6 | `< <= > >=` | Left to right |
| 7 | `== !=` | Left to right |
| 8 | `&` | Left to right |
| 9 | `^` | Left to right |
| 10 | `|` | Left to right |
| 11 | `&&` | Left to right, short-circuiting |
| 12 | `||` | Left to right, short-circuiting |
| 13 | `?:` | Right to left |
| 14 | `= += -= *= /= %= &= |= ^= <<= >>=` | Right to left |
| 15 | `,` | Left to right |

`<<` and `>>` are integer shifts when both operands are integers. When the left operand is the imported `signal` or `listen` stream, they perform stream insertion or extraction instead. Stream operators associate left to right, so chains such as `signal << value << endline;` are valid. `signal` writes to standard output: booleans as `true`/`false`, characters and strings as UTF-8, integers in decimal, and floating-point values in locale-independent decimal form, with no implicit separators. `listen` reads from standard input. `listen >> target;` requires a mutable lvalue of type `bool`, `char`, `int`, `float`, `double`, or `string`; it reads the next whitespace-delimited token (one non-whitespace Unicode scalar for `char`). Booleans accept only `true` and `false`. Input conversion failure or end-of-file throws a string exception and leaves the target unchanged. `endline` writes a newline and flushes output; it is a standard-library identifier, not a keyword.

The initial grammar does not include indexing, `->`, scope resolution, address-of, dereference, `new`, or `delete`. Although some of these spellings are tokenized or reserved, they are not valid expressions until a later language revision adds the corresponding types and semantics.

## Type rules

The initial value types are `bool`, `char`, `int`, `float`, `double`, `string`, and declared formation names. `void` is only a return type. `auto` is a declaration specifier that infers one of these value types; it is not itself a type.

| Type | Initial representation and values |
| --- | --- |
| `bool` | `true` or `false` |
| `char` | One Unicode scalar value |
| `int` | Signed 32-bit two's-complement integer (`-2147483648` through `2147483647`) |
| `float` | IEEE-754 binary32 |
| `double` | IEEE-754 binary64 |
| `string` | UTF-8 string value |
| Formation name | Nominal value containing its declared fields |

Fixed-width integer types are planned as `int8`, `int16`, `int32`, `int64`, `uint8`, `uint16`, `uint32`, and `uint64`. They are future types; only signed 32-bit `int` is initially supported.

Integer literals have type `int` and must fit its range. The magnitude `2147483648` is additionally allowed only as the immediate operand of unary `-`, to spell the minimum `int`; the equivalent hexadecimal or binary magnitude is allowed in the same position. Decimal, `0x` hexadecimal, and `0b` binary forms are supported; `_` may separate digits. Integer suffixes are not supported initially. Floating literals without a suffix have type `double`; `f` or `F` makes them `float`. Character literals contain exactly one Unicode scalar. String literals are UTF-8 and support `\\`, `\"`, `\'`, `\n`, `\r`, `\t`, and `\0` escapes.

There are no implicit boolean/numeric conversions. `char` promotes to `int`; `int` converts to `float` or `double`; `float` converts to `double`. Those widening conversions are allowed in initialization, assignment, arguments, and returns. Narrowing conversions are errors. Mixed numeric arithmetic uses the widest participating type. `+` also concatenates two strings. Equality is defined for same-type `bool`, `char`, and `string` (string equality compares UTF-8 contents), and for compatible numeric operands. Relational comparisons require numeric operands. Comparisons return `bool`. Formation values have no equality operator initially.

`!`, `&&`, and `||` require booleans and return `bool`; `&&` and `||` short-circuit. Unary `+` and `-` and binary `+`, `-`, `*`, and `/` require numeric operands. `%`, `~`, bitwise operators, and shifts require `int`. Integer division truncates toward zero; `%` returns the corresponding remainder. Shift counts must be from 0 through 31; right shift sign-extends, and an overflowing left shift is a runtime error. Assignment expressions produce the assigned value. Assignment operators require a mutable lvalue; compound assignments follow the corresponding binary operator's type rules. Prefix and postfix increment/decrement require a mutable `int`, `float`, or `double` lvalue. Integer division by zero, integer overflow, out-of-range integer literals, and invalid shifts are runtime errors. Floating-point arithmetic follows IEEE-754 behavior, including infinities and NaNs.

The condition of `?:` must be `bool`; the result type is the common type of its branches under the widening rules, and only the selected branch is evaluated. The comma operator evaluates its left operand and then its right operand, producing the right operand's type and value.

Free functions and methods may be overloaded by name and ordered parameter types. A free-function prototype and its definition must match in name, return type, and parameter types; parameter names do not need to match. Methods are defined inline and have no separate out-of-line definition. Overloads are selected by parameter types: an exact match is preferred, then a unique set of widening conversions. Ambiguous or missing matches are errors. Return type alone cannot distinguish overloads. Calls, initialization, and returns must produce a value compatible with the declared type. An `auto` initializer cannot have type `void`.

## Functions and entry point

Functions are introduced by `command`, at module scope or inside a formation. They may be declared before their definition, may call functions declared later in the same translation unit, and may recurse. Definitions must match a declaration exactly, and each overload has at most one definition. Nested functions and default arguments are not supported.

An executable's root translation unit has exactly one module-level definition of `command int main()` with no parameters; imported library modules may not define `main`. Its returned `int` is the process exit status. A successful `withdraw 0;` exits with status zero. A non-void function must return on every reachable path unless it terminates through `mutiny` or `ceasefire`.

## Scope and name lookup

Module-level declarations are visible throughout their module. Imported exports join the module scope. Formation and accord names occupy the type namespace; variables and functions occupy the value namespace. Duplicate declarations in the same namespace and scope are errors, except function overloads and a matching function prototype/definition pair. Nested blocks introduce lexical scopes. A local is visible from its declaration to the end of its block; inner blocks may shadow outer locals. Name lookup searches nested local scopes first, then function parameters, then (inside methods) formation members, then module declarations and imports. A local or parameter shadows an unqualified formation member of the same name. Formation members are accessed by unqualified names in their own methods or by `object.member` elsewhere, subject to access control.

Function parameters are in scope throughout the function body. A `march` initializer has a scope covering its condition, update, and body. Local values live until their block exits; globals live for the process lifetime. Formation values and strings use value semantics and are copied on assignment, argument passing, and return.

## Reserved syntax

The lexer recognizes additional C++-style words and operators for compatibility and future design. A recognized token does not imply that the initial grammar supports it. The current supported and reserved words are listed in [KEYWORDS.md](KEYWORDS.md).
