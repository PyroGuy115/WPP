# Compiler Architecture

Wagner++ is implemented as a Rust library and the `wpp` command-line compiler. The native backend consumes a `ValidatedProgram`; invalid source never reaches code generation.

## Development environment

The toolchain used to implement and verify the current backend is Rust/Cargo 1.100.1 and LLVM/Clang 23.1.7 on Linux x86-64. Native output currently targets `x86_64-pc-linux-gnu` and ELF.

## Compilation pipeline

```text
source file
    -> lexer -> parser -> AST -> semantic analysis
    -> ValidatedProgram -> textual LLVM IR
    -> llvm-as verification -> opt default O2 pipeline (-verify-each)
    -> llc x86-64 object -> Clang/system linker -> ELF executable
```

`wpp build --emit-llvm` writes optimized, verified textual LLVM IR. `--emit-obj` stops after LLVM object emission. A regular build links the object with Clang; `wpp run` builds to a temporary ELF and executes it. The compiler checks that `llvm-as`, `opt`, and `llc` share a major version, then checks that Clang matches before linking.

The backend emits LLVM IR directly from the Wagner++ AST. It does not generate C or C++ source and does not execute programs through an interpreter or virtual machine. Runtime calls use libc for formatted console I/O, line input, allocation, and string operations. LLVM runtime helpers implement Wagner++ string concatenation, character output, input validation, and global initialization.

## Modules

| Path | Responsibility | Status |
| --- | --- | --- |
| `src/main.rs` | Launch the `wpp` CLI | Implemented |
| `src/cli.rs` | Parse CLI arguments and dispatch commands | Version, help, lex, check, build, and run implemented |
| `src/compiler.rs` | Parse files, load quoted imports, and perform semantic validation | Implemented |
| `src/lexer/` | Tokens, source locations, and lexical diagnostics | Implemented |
| `src/parser/` | Declarations, statements, and Pratt expressions | Implemented |
| `src/ast/` | Structured declarations, statements, types, and expressions | Implemented |
| `src/semantic/` | Symbol tables, scopes, type checking, and control-flow checks | Implemented for the documented initial language subset |
| `src/codegen/` | Lower validated programs to LLVM IR | Implemented for the current native subset |
| `src/optimizer/` | Verify and optimize IR with LLVM tools | Implemented with LLVM `llvm-as` and `opt` |
| `src/linker/` | Emit x86-64 objects and link ELF executables | Implemented with `llc` and Clang |
| `src/native.rs` | Orchestrate validation through native output | Implemented |
| `src/toolchain.rs` | Version checks, process invocation, temporary workspaces | Implemented |
| `src/runtime/` | Runtime support | Minimal helpers are currently emitted as LLVM IR by codegen |
| `std/` | Wagner++ standard library | Console is currently a built-in module; broader library is planned |
| `tests/` | Lexer, parser, semantic, CLI, and native integration tests | Implemented |

## Native runtime and imports

`<wagner/console>` exposes `broadcast(...)` and `receive(...)`. The compiler lowers these operations to LLVM calls and small LLVM IR runtime functions; the module does not need to be compiled as a `.wpp` file. `broadcast` supports strings, booleans, characters, integers, floating-point values, and pointers. `receive` reads a full line into strings and parses scalar values, exiting with status 1 on invalid input. Character input uses the active C locale; character output encodes Unicode scalar values as UTF-8.

The initial memory runtime lowers `claim(size)` to `malloc` with size validation and allocation-failure termination, and `release(pointer)` to `free`. Local fixed arrays use stack storage, dynamic fixed-array indices get runtime bounds checks, and declared per-function stack storage is capped at 1 MiB. Formations follow LLVM's natural x86-64 data layout. Raw pointer operations requiring programmer responsibility are checked by semantic analysis against `unsafe` blocks. See [MEMORY_MODEL.md](MEMORY_MODEL.md) for exact safety and lifetime rules.

Quoted source imports are loaded recursively, checked with the root program, and emitted into the same executable. Module names such as `<wagner/math>` are currently frontend declarations only unless code generation has a native implementation for their API.

## Semantic validation boundary

`compiler::validate_source` and `compiler::validate_file` return `ValidatedProgram` only after successful parsing and semantic analysis. The wrapper retains the AST, semantic model, filename, and loaded source modules. The native compiler rejects unsupported backend constructs before writing the requested output.

For language rules and the supported frontend subset, see [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md), [KEYWORDS.md](KEYWORDS.md), and [ROADMAP.md](ROADMAP.md).
