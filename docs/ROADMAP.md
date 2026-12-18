# Wagner++ Compiler Roadmap

## Phase 1: Project foundation — implemented

- Create the Rust/Cargo project and modular source directory layout.
- Detect and document the host, Rust, LLVM, and Clang toolchain.
- Implement `wpp --version`, `wpp --help`, and the initial CLI routes.
- Keep `wpp lex` working and expose the `build`, `check`, and `run` routes; `check` gained syntax parsing in Phase 4.
- Add language, keyword, architecture, and roadmap documentation plus unit and integration tests.
- Verify with `cargo fmt --all -- --check`, `cargo build`, and `cargo test --all-targets`.

## Phase 2: Official language design — implemented

- Define the initial grammar, keyword meanings, type rules, scope, function rules, operator precedence, formations, accords, imports, streams, exceptions, and termination behavior.
- Mark unsupported and future syntax explicitly before parser implementation.
- Add `string` and `auto` to the lexer vocabulary to match the initial type design.

## Phase 3: Lexer — implemented

- Recognize language and conventional type/access keywords, literals, operators, and punctuation.
- Track source filenames, byte offsets, line/column positions, and provide source excerpts for lexical errors.
- Detect malformed numbers, strings, character literals, comments, escapes, and invalid characters.
- Verify all token spellings and invalid-input cases with unit tests; retain CLI coverage with integration tests.
- Verify with 17 lexer unit tests, 4 CLI integration tests, and a release build.

## Phase 4: Parser and abstract syntax tree — implemented

- Define structured AST nodes and source spans for programs, imports, types, variables, formations, accords, functions, statements, and expressions.
- Parse prototypes, definitions, parameters, declarations, nested blocks, imports, stream expressions, control flow, exceptions, and member access.
- Use a Pratt parser for expressions with C++-style precedence and associativity, including assignments, conditional expressions, calls, and postfix operators.
- Report source-located syntax errors with filename, line, column, excerpt, and caret.
- Implement syntax-only `wpp check`; semantic analysis and type checking remain Phase 5 work.
- Verify with 12 parser integration tests, 5 CLI integration tests, 17 lexer unit tests, a release build, and a full Cargo test run.

## Phase 5: Semantic analysis and type checking — planned

- Resolve names, scopes, imports, and formation members.
- Check types and control-flow rules before code generation.

## Phase 6: LLVM IR generation — planned

- Lower the typed AST to LLVM IR for Linux x86-64.
- Verify generated IR and report unsupported constructs.

## Phase 7: Optimization and native executable output — planned

- Run LLVM optimization passes.
- Emit native object code and link ELF executables through the system toolchain.

## Phase 8: Standard library and language completion — planned

- Add the Wagner++ standard library and expand the language in tested, documented increments.
