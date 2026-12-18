# Wagner++ Compiler Roadmap

## Phase 1: Project foundation — implemented

- Establish the Rust/Cargo project, modular source layout, versioned CLI, and documentation.
- Detect and document the host, Rust, LLVM, and Clang toolchain.
- Provide `wpp --version`, `wpp --help`, `wpp lex`, `wpp check`, `wpp build`, and `wpp run`.
- Verify the Cargo project and CLI with unit and integration tests.

## Phase 2: Language design — revised and implemented

- Define the official C++-style syntax using `formation`, `front`, `otherwise`, `hold`, `march`, `return`, `constant`, `expose`, and `conceal`.
- Use ordinary function declarations, `return`, and `broadcast(...)` instead of the superseded `command`/`withdraw` and stream-operator proposal.
- Specify types, imports, scopes, structures, interfaces, enums, namespaces, expressions, and type conversions.

## Phase 3: Lexer — implemented

- Recognize language/type keywords, literals, operators, and punctuation.
- Track filenames, byte offsets, line/column locations, and render source excerpts for errors.
- Detect malformed numbers, strings, characters, escapes, comments, and invalid characters.
- Cover token forms and error cases with lexer tests.

## Phase 4: Parser and abstract syntax tree — implemented

- Parse imports, functions and prototypes, formations, interfaces, enums, namespaces, variables, statements, and expressions into structured AST nodes.
- Use a Pratt parser for expressions and report source-located syntax diagnostics.
- Reject the superseded `command`, `withdraw`, and stream-expression syntax.

## Phase 5: Semantic analysis and type checking — implemented

- Build symbol registries for globals, locals, parameters, functions and overloads, formations and members, interfaces, enums, namespaces, and imports.
- Check lexical scope and shadowing, names, declaration conflicts, initialization, access control, and recursive formation layouts.
- Type-check expressions, assignments, calls, overloads, returns, control flow, pointers, arrays, members, and interface conformance.
- Stop before code generation when parsing or semantic validation fails.

## Phase 6: LLVM IR and native code generation — implemented

- Lower semantically validated Wagner++ programs directly to LLVM IR for Linux x86-64.
- Generate functions, globals, scalar values, arrays, pointers, structures, expressions, control flow, and native entry point `main`.
- Verify IR with `llvm-as` and LLVM's verifier before proceeding.
- Emit x86-64 object files with `llc` and link ELF executables through Clang and the system linker.
- Support `wpp build`, `--emit-llvm`, `--emit-obj`, and `wpp run`.
- Exercise native output, exit codes, control flow, structures, imports, arrays, pointers, console input/output, and invalid-source rejection in integration tests.

## Phase 7: Low-level memory management — initial implementation complete

- Add C-style raw pointers, null pointers, pointer-to-pointer types, address-of, dereference, pointer arithmetic, comparisons, and pointer parameters/returns.
- Require `unsafe` for dereferencing/indexing raw pointers, raw pointer member access, pointer arithmetic/subtraction, and relational pointer comparisons.
- Implement `claim`/`release` on the native allocator, including invalid-size validation, allocation-failure termination, and null release.
- Support fixed-size contiguous arrays with compile-time and runtime bounds checks and a 1 MiB declared stack-storage limit per function.
- Use LLVM's natural target layout for formations and document ownership, lifetime, alignment, undefined behavior, and unsupported layout features in `docs/MEMORY_MODEL.md`.
- Exercise pointer and heap behavior through native integration tests, including simulated allocator exhaustion.

## Phase 8: Standard library and language completion — in progress

- Move toward documented Wagner++ standard-library modules, beginning with the currently built-in console API.
- Add native implementations for more standard modules and expand code generation to further language features.
- Keep documented support aligned with native integration tests.

## Current implementation boundary

The compiler emits native x86-64 ELF executables and does not use an interpreter, virtual machine, or C/C++ intermediate source. Interfaces are compile-time contracts. The broader standard library and some advanced language constructs do not yet have native implementations; unsupported backend constructs return a compiler error. Use `wpp check` to validate source without invoking LLVM, or `wpp build` to generate a native artifact.
