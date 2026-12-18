# Compiler Architecture

Wagner++ is implemented as a Rust library and a small `wpp` executable. Frontend stages are separated into modules so the semantic layer and future native backend can evolve independently.

## Development environment

- Host: CachyOS Linux, x86-64, 64-bit.
- Rust and Cargo: 1.100.1.
- LLVM and Clang: 23.1.7.

## Current pipeline

```text
src/main.rs -> src/cli.rs -> src/compiler.rs
                           -> lexer -> parser -> AST
                           -> semantic analysis -> ValidatedProgram
```

`wpp lex` prints token locations. Parsing produces structured AST nodes and source-located syntax diagnostics. Semantic analysis builds symbol registries, resolves declarations and uses, checks types and control flow, and produces a `SemanticModel`. `wpp check` succeeds only after both frontend and semantic validation succeed. `build` and `run` are currently explicit development placeholders.

The intended next pipeline stage is:

```text
ValidatedProgram -> LLVM IR -> LLVM optimization
                 -> native object code -> system linker -> ELF
```

No LLVM IR generator or native executable path is implemented yet. Later code generation must accept a `ValidatedProgram`, not an unchecked AST. C and C++ are not intermediate languages; no interpreter or virtual machine is planned as the primary runtime model.

## Modules

| Path | Responsibility | Status |
| --- | --- | --- |
| `src/cli.rs` | Command-line parsing and dispatch | Version, help, lex, check implemented; build/run pending |
| `src/compiler.rs` | Parse and validate files; load quoted imports | Implemented through semantic validation |
| `src/lexer/` | Tokens, spans, filename tracking, lexical diagnostics | Implemented |
| `src/parser/` | Parse declarations, statements, and Pratt expressions | Implemented |
| `src/ast/` | Structured declarations, statements, types, and expressions | Implemented |
| `src/semantic/` | Symbols, scope, type checking, control flow, diagnostics | Implemented for the documented initial subset |
| `src/diagnostics/` | Shared diagnostic infrastructure | Reserved for common diagnostics |
| `src/codegen/` | LLVM IR generation | Planned |
| `src/optimizer/` | LLVM optimization | Planned |
| `src/linker/` | Native executable linking | Planned |
| `src/runtime/` | Runtime integration | Planned |
| `std/` | Wagner++ standard library | Planned; console is currently a semantic builtin |
| `tests/` | Lexer, parser, CLI, and semantic integration tests | Implemented |

## Semantic validation boundary

`compiler::validate_source` and `compiler::validate_file` return `ValidatedProgram` only on success. The wrapper contains the AST and semantic model used by later phases. `wpp check` reports lexical, syntax, import, and semantic errors before returning success. The current module loading model supports built-in module paths and recursively loaded quoted source files.

For language details and the implemented subset, see [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md), [KEYWORDS.md](KEYWORDS.md), and [ROADMAP.md](ROADMAP.md).
