# Wagner++ Standard Library

The first native standard-library surface is the built-in `<wagner/console>` module:

```wpp
muster <wagner/console>;

string name;
receive(name);
broadcast("Hello, ", name, "!\n");
```

`broadcast(...)` prints strings, booleans, characters, integers, floating-point values, and pointers in argument order. `receive(...)` reads one string line or parses one scalar value; invalid input terminates the program with status 1. Character input follows the active C locale, while output uses UTF-8.

The console API is currently implemented as compiler built-ins lowered to LLVM IR runtime helpers and libc calls. No separate `.wpp` module is needed. `<wagner/math>` is recognized by the frontend but does not yet provide a native API. More standard-library modules will be implemented and documented as native support is added.
