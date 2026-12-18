# Wagner++ Compiler Roadmap

## Phase 1: Project foundation — implemented

- Establish the Rust/Cargo project, modular source layout, versioned CLI, and documentation.
- Detect and document the host, Rust, LLVM, and Clang toolchain.
- Provide `wpp --version`, `wpp --help`, `wpp lex`, `wpp check`, `wpp build`, and `wpp run` routes.
- Verify the Cargo project and CLI with unit and integration tests.

## Phase 2: Language design — revised and implemented

- Define the official C++-style syntax using `formation`, `front`, `otherwise`, `hold`, `march`, `return`, `constant`, `expose`, and `conceal`.
- Replace the original proposal's `command`/`withdraw` and stream operators with ordinary function declarations, `return`, and `broadcast(...)`.
- Specify types, imports, scopes, structures, interfaces, enums, namespaces, expressions, and type conversions in the language reference.

## Phase 3: Lexer — implemented

- Recognize current language/type keywords, literals, operators, and punctuation.
- Track filenames, byte offsets, line/column locations, and render source excerpts for errors.
- Detect malformed numbers, strings, characters, escapes, comments, and invalid characters.
- Cover token forms and error cases with lexer tests.

## Phase 4: Parser and abstract syntax tree — implemented

- Parse imports, functions and prototypes, formations, interfaces, enums, namespaces, variables, statements, and expressions into structured AST nodes.
- Use a Pratt parser for expressions and report source-located syntax errors.
- Reject the superseded `command`, `withdraw`, and stream-expression syntax.

## Phase 5: Semantic analysis and type checking — implemented

- Build symbol registries for globals, locals, parameters, functions and overloads, formations and members, interfaces, enums, namespaces, and imports.
- Check lexical scope and shadowing, names, declaration conflicts, initialization, access control, and recursive formation layouts.
- Type-check expressions, assignments, calls, overloads, returns, control flow, pointers, arrays, members, and interface conformance.
- Make `wpp check` stop on lexical, syntax, or semantic errors. Later stages should consume only `ValidatedProgram` values.
- Cover successful programs and semantic errors with integration tests.

## Phase 6: LLVM IR generation — planned

- Lower semantically validated Wagner++ ASTs to LLVM IR for Linux x86-64.
- Verify generated IR and reject constructs that do not yet have a backend implementation.

## Phase 7: Optimization and native executable output — planned

- Run LLVM optimization passes, emit native object files, and link ELF executables.
- Implement `wpp build` and `wpp run` only when the full native path is tested.

## Phase 8: Standard library and language completion — planned

- Implement the `wagner` modules, beginning with console I/O, and document their exported APIs.
- Expand language features in tested increments.

## Current boundary

`wpp check` performs semantic analysis. `wpp build` and `wpp run` still report that native code generation is under development; no LLVM IR generator or interpreter is present yet.
