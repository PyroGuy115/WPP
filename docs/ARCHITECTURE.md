# Compiler Architecture

The compiler is organized as a Rust library with a small executable entry point. Each pipeline area has its own module so later phases can be implemented without putting the compiler in one file.

## Detected development environment

- Host: CachyOS Linux, x86-64, 64-bit.
- Rust and Cargo: 1.100.1.
- LLVM and Clang: 23.1.7.

## Current implementation flow

```text
src/main.rs -> src/cli.rs -> lexer -> parser -> AST
```

`wpp lex <file.wpp>` prints tokens with line and column locations. The parser builds structured declaration, statement, and expression nodes, and reports syntax diagnostics with the source filename, line, column, excerpt, and caret. `wpp check <file.wpp>` currently performs this syntax parse only; it does not resolve names or check types. `--version` and `--help` are available. The `build` and `run` routes remain under development.

The official syntax and intended static semantics are described in `docs/LANGUAGE_SPEC.md` and `docs/KEYWORDS.md`. Parsing and AST construction are implemented; semantic analysis and type checking remain future work.

## Planned pipeline

```text
CLI -> compiler orchestration -> lexer -> parser -> AST
    -> semantic analysis and type checking -> LLVM IR
    -> LLVM optimization -> native object code -> linker -> ELF executable
```

The planned native backend uses LLVM for Linux x86-64. C and C++ are not intermediate languages. No interpreter or virtual machine is planned as the primary execution model.

## Source layout

| Path | Responsibility | Status |
| --- | --- | --- |
| `src/cli.rs` | Command-line parsing and dispatch | Initial CLI implemented |
| `src/compiler.rs` | Coordinate compiler phases | Placeholder for later phases |
| `src/lexer/` | Tokens, source spans, filename tracking, diagnostics, lexical analysis | Implemented |
| `src/parser/` | Parse tokens into declarations, statements, and Pratt-parsed expressions; report syntax diagnostics | Implemented |
| `src/ast/` | Structured AST nodes with source spans | Implemented |
| `src/semantic/` | Name and type analysis | Planned |
| `src/diagnostics/` | Shared compiler diagnostics | Planned |
| `src/codegen/` | LLVM IR generation | Planned |
| `src/optimizer/` | LLVM optimization | Planned |
| `src/linker/` | Native executable linking | Planned |
| `src/runtime/` | Runtime integration | Planned |
| `std/` | Wagner++ standard library | Planned |
| `tests/` | CLI and parser integration tests | Implemented for lexer, parser, and syntax-only check |
