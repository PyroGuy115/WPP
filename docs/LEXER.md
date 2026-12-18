# Lexer Notes

The lexer accepts UTF-8 source and emits a final EOF token. `lex_named(filename, source)` returns a `LexedSource` containing the filename and token stream; each token has a byte-offset span and one-based line and Unicode-scalar column positions. LF, CRLF, and CR line endings are tracked correctly. The filename is stored once per token stream rather than copied into every token. The convenience `lex(source)` API uses `<memory>` as its source name.

## Token categories

The lexer recognizes identifiers, Wagner++ keywords, reserved C++-style type/access words, integer and floating-point literals, boolean literals, decoded strings, character literals, operators, braces, parentheses, brackets, semicolons, commas, colons, scope operators, member and pointer operators, and `<`/`>` delimiters. `<` and `>` are emitted as ordinary operator tokens; the parser interprets them as comparisons or template delimiters from context.

`true` and `false` produce `BooleanLiteral` tokens. Type names such as `int`, `string`, and `auto` produce keyword tokens. `class`, `struct`, and the standard C++ control-flow spellings remain identifiers, as documented in [KEYWORDS.md](KEYWORDS.md).

## Literals

Integer literals support decimal, `0x` hexadecimal, and `0b` binary notation, with `_` separators only between digits. Leading zero does not imply octal. Floating literals support a decimal point, an exponent, and an optional `f`/`F` suffix. Integer suffixes are rejected. The lexer checks malformed prefixes, separators, exponents, suffixes, and repeated decimal points; numeric range/type checking belongs to semantic analysis.

String and character literals decode `\\`, `\"`, `\'`, `\n`, `\r`, `\t`, and `\0`. A character literal must contain exactly one Unicode scalar. Newlines in literals, unsupported escapes, and unterminated literals are errors.

## Comments and diagnostics

Whitespace, `//` line comments, and non-nesting `/* ... */` block comments are supported. Unterminated block comments are errors.

The lexer stops at the first error. `LexError` carries the source filename, span, message, source line, and a caret prefix. Its display output includes `file:line:column`, the message, and a source excerpt with a caret. Unknown characters and malformed literals produce these diagnostics.
