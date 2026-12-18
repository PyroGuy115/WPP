# Wagner++

Wagner++ (`.wpp`) is a statically typed, C++-style language designed to compile to native Linux x86-64 ELF executables through LLVM. The compiler is implemented in Rust and is being built in phases.

## Current status

Phases 1 through 4 provide the Cargo foundation, CLI, lexer, parser, structured AST, tests, and the official syntax and language rules. The CLI's `--version`, `--help`, `lex`, and syntax-only `check` commands work. Semantic analysis, type checking, native compilation, and the `build` and `run` commands are still under development; a successful `check` only confirms that source syntax parses.

## Build and test

Install Rust and Cargo, then run:

```sh
cargo build
cargo test
```

LLVM and Clang are detected development dependencies for the planned native backend. The parser and syntax checker do not use LLVM yet.

## CLI

```sh
wpp --version
wpp --help
wpp build examples/hello.wpp
wpp check examples/hello.wpp
wpp run examples/hello.wpp
wpp lex examples/hello.wpp
```

With Cargo, run the same commands using `cargo run -- <arguments>`.

## Documentation

- [Language specification](docs/LANGUAGE_SPEC.md)
- [Keywords](docs/KEYWORDS.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Lexer notes](docs/LEXER.md)
- [Roadmap](docs/ROADMAP.md)
