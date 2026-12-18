# Wagner++

Wagner++ (`.wpp`) is a statically typed, C++-style language with Wagner-specific control-flow words. The compiler is written in Rust. Its planned native target is Linux x86-64 ELF through LLVM.

## Current status

The Cargo project, CLI, lexer, parser, structured AST, semantic analyzer, and type checker are implemented and covered by tests. `wpp check` validates names, scopes, types, function calls, returns, structures, interfaces, pointers, arrays, and control flow. `wpp build` and `wpp run` still report that native compilation is under development; LLVM IR generation and linking are not implemented yet.

The current syntax uses ordinary C++-style function declarations with `return`, `constant`, and `broadcast(...)` for console output. The superseded `command`, `withdraw`, `signal <<`, and `listen >>` syntax is not accepted as language syntax.

## Example

```wpp
muster <wagner/console>;

void greet() {
    broadcast("Hello from Wagner++!");
}

int main() {
    greet();
    return 0;
}
```

## Build and test

With Rust and Cargo installed:

```sh
cargo build
cargo test --all-targets
```

LLVM and Clang are documented development tools for the planned native backend. The current frontend and semantic checker do not invoke them.

## CLI

```sh
wpp --version
wpp --help
wpp lex examples/hello.wpp
wpp check examples/hello.wpp
wpp build examples/hello.wpp
wpp run examples/hello.wpp
```

The `build` and `run` commands are placeholders until the LLVM and linker phases are implemented.

## Documentation

- [Language specification](docs/LANGUAGE_SPEC.md)
- [Keywords](docs/KEYWORDS.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Lexer notes](docs/LEXER.md)
- [Roadmap](docs/ROADMAP.md)
