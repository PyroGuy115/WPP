# Wagner++

Wagner++ (`.wpp`) is a statically typed, C++-style programming language with distinctive control-flow keywords. The compiler is written in Rust and compiles directly to native Linux x86-64 ELF executables through LLVM. It does not use an interpreter, virtual machine, or C/C++ source as an intermediate language.

## Requirements

- Rust and Cargo.
- Linux x86-64 for native executable output.
- Matching LLVM `llvm-as`, `opt`, and `llc` tools, plus Clang of the same major version.
- The system C library for console I/O and executable linking.

The CLI version and help commands do not require LLVM. Native builds verify that the installed LLVM tools and Clang have compatible versions.

## Example

```wpp
muster <wagner/console>;

void greet() {
    broadcast("Hello from Wagner++!\n");
}

int main() {
    greet();
    return 0;
}
```

## Build and test the compiler

```sh
cargo build --release
cargo test --all-targets
```

## Use the compiler

```sh
wpp --version
wpp --help
wpp check examples/hello.wpp
wpp build examples/hello.wpp
wpp build examples/hello.wpp -o hello
wpp build examples/hello.wpp --emit-llvm -o hello.ll
wpp build examples/hello.wpp --emit-obj -o hello.o
wpp run examples/hello.wpp
```

`build` without an output option writes an executable beside the source. `--emit-llvm` writes optimized, verified LLVM IR, and `--emit-obj` writes an x86-64 ELF object. `run` compiles to a temporary executable, connects the program to the current terminal input/output, and returns the program's exit code.

## Native subset

The backend currently lowers scalar values and fixed-width integers, strings, arrays, pointers, global and local variables, functions and overloads, structures and methods, member access, arithmetic and comparisons, assignments, conditionals, loops, and loop control. `unsafe` marks raw pointer dereference/indexing, pointer arithmetic, pointer subtraction, pointer member access, and relational pointer comparisons. `claim(size)` and `release(pointer)` provide native heap allocation. Fixed arrays receive runtime bounds checks, and each function is limited to 1 MiB of declared local/parameter storage. `<wagner/console>` provides native `broadcast(...)` output and `receive(...)` input for strings and scalar values. Quoted `.wpp` imports are compiled into the same executable.

The raw pointer API does not track lifetimes or validate arbitrary pointers. Read [the memory model](docs/MEMORY_MODEL.md) before using pointer or heap operations.

Interfaces remain compile-time contracts. The broader standard library and additional language features are still under development; see the [roadmap](docs/ROADMAP.md) for the current boundary.

The current syntax uses ordinary function declarations with `return`, `constant`, and `broadcast(...)`. The earlier `command`, `withdraw`, `signal <<`, and `listen >>` proposal is not accepted syntax.

## Documentation

- [Language specification](docs/LANGUAGE_SPEC.md)
- [Keywords](docs/KEYWORDS.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Memory model](docs/MEMORY_MODEL.md)
- [Lexer notes](docs/LEXER.md)
- [Roadmap](docs/ROADMAP.md)
