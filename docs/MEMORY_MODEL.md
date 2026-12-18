# Wagner++ Memory Model

## Status and target

This document describes the initial native memory model for Linux x86-64. Wagner++ uses ordinary machine pointers and native stack, static, and heap storage. The compiler does not use Rust ownership or borrowing rules, and it does not track pointer lifetimes. Code that violates the rules below can have undefined behavior.

## Storage duration

- **Local variables and parameters** use storage in the function's native stack frame. Fixed-size local arrays occupy contiguous storage in that frame. Each array element has the element type's native size and alignment. Arrays are default-initialized according to their element type; scalar elements begin at zero.
- **Globals** have static storage duration and are emitted as native global data.
- **Heap blocks** are requested with `claim(size)` and released with `release(pointer)`. `claim` returns uninitialized storage; initialize it before reading it.
- Formation values use the target's natural LLVM data layout. Fields remain in declaration order. The target determines field offsets, inter-field padding, alignment, and trailing padding.

The compiler limits statically declared local storage and parameters to 1 MiB per function. This is a compile-time limit on the declared frame storage tracked by the compiler; recursion can still consume more total process stack and may exhaust the operating system's stack. Globals and heap allocations are not counted against this per-function limit.

Fixed arrays use a positive compile-time length. A constant out-of-range index is diagnosed. Indexing a fixed array with a runtime index emits a bounds check and terminates the program with status 1 and `wpp: array index out of bounds` if the index is invalid. An array parameter declared with `[]` has no known bound and is treated as raw pointer storage for indexing; its index operations require `unsafe`. Raw pointer indexing is unbounded and also requires `unsafe`.

## Pointer values and lifetimes

Pointer types use C-style stars: `int*`, `char**`, and so on. `nullptr` is the null pointer literal. It can initialize or assign to any pointer type and can be compared for equality with pointers. Pointer equality is permitted outside an `unsafe` block; relational pointer comparisons are unsafe.

Taking an address with `&` produces a pointer to the lvalue. The pointer is valid only while the referenced object is alive and at the same address. In particular, a pointer to a local variable must not be used after that variable's scope ends or after its function returns. Returning such a pointer, storing it globally, or passing it to code that keeps it past the object's lifetime creates a dangling pointer.

Raw pointers do not extend or check an object's lifetime. The programmer is responsible for ensuring that a pointer is initialized, points to a live object of a compatible type, has suitable alignment, and is not used after that object is destroyed or its storage is released. Wagner++ currently has no automatic destructor, move, or cleanup behavior.

Pointer arithmetic, increment/decrement, subtraction, and relational comparisons require `unsafe`. Arithmetic is defined only within one array/object allocation, including a pointer one element past its end. Dereferencing that one-past pointer is invalid. Pointer subtraction is valid only for pointers into the same array/object and returns an `i64` element distance. `void*` cannot be dereferenced, indexed, or used in pointer arithmetic; convert it through a typed initialization or assignment where the language permits the conversion.

## Heap allocation

```wpp
int main() {
    int* values = claim(4 * 8);
    unsafe {
        values[0] = 10;
        values[1] = 20;
    }
    release(values);
    return 0;
}
```

`claim` takes one integer byte count and returns `void*`. The current runtime calls the platform allocator (`malloc`), which supplies alignment suitable for ordinary types on this target. Wagner++ does not yet expose over-aligned types or an aligned-allocation API. A zero size or a size above `PTRDIFF_MAX` is rejected. If the allocator cannot satisfy the request, the runtime prints `wpp: allocation error` and exits with status 1; allocation failure does not return `nullptr`.

`release` takes one pointer and calls the platform deallocator (`free`). Releasing `nullptr` is valid. Otherwise, pass only the original, still-live base pointer returned by `claim`, exactly once. Do not release an interior pointer, stack/global address, string literal, or pointer already released. The runtime does not track allocations and cannot generally detect invalid frees or double releases.

The size validation applies to the integer value passed to `claim`. If the program computes that value with overflowing arithmetic first, the overflow is not checked by the current compiler.

## `unsafe` blocks

`unsafe { ... }` marks operations whose correctness depends on raw memory assumptions. In the current implementation these operations require an unsafe block:

- Raw pointer dereference (`*pointer`) and pointer indexing (`pointer[index]`).
- Member access through a raw formation pointer (`pointer->field` or its equivalent parsed member form).
- Pointer arithmetic, pointer increment/decrement, and pointer subtraction.
- Relational comparisons between raw pointers.

Address-of, storing/copying/returning pointer values, passing pointer arguments, null comparisons, `claim`, and `release` do not require an unsafe block. They can still be misused: passing a dangling pointer or releasing a non-`claim` pointer violates the memory contract. An unsafe block does not make invalid operations safe; it records that the programmer accepts responsibility.

Inline assembly, hardware register access, foreign memory, direct system calls, custom allocators, and atomic memory operations are not implemented. If added, their unsafe boundary will be specified separately.

## Alignment and structures

The current backend uses LLVM's natural target layout for scalar, array, pointer, and formation types. Fixed arrays are contiguous and each element follows the target's natural alignment. Formation fields retain source order, and LLVM inserts target-appropriate padding. There is no packed-structure attribute, explicit field alignment, `sizeof`/`offsetof` operator, or stable cross-target layout guarantee yet. The current Linux x86-64 layout should not be treated as a general C ABI guarantee.

## Undefined behavior and limitations

Undefined behavior includes dereferencing null, dangling, misaligned, uninitialized, out-of-bounds, or otherwise invalid pointers; reading uninitialized heap bytes; invalid pointer arithmetic or subtraction; data races; and invalid `release` calls. The compiler cannot prove that arbitrary raw pointers are valid and will not claim to detect every invalid pointer operation. LLVM optimization may assume that undefined behavior does not occur.

The current implementation provides native pointers, fixed-size arrays, natural formation layout, `claim`/`release`, compile-time constant array checks, and runtime bounds checks for dynamic indices into fixed arrays. It does not provide a general memory-safety guarantee, dynamic bounds metadata for pointers, double-release protection, over-aligned allocation, custom allocators, RAII, object construction/destruction, or foreign-function memory contracts.

## Extension points

Code generation routes allocation and release through the internal `wpp_claim` and `wpp_release` runtime boundary. A future allocator policy can replace those helpers without changing pointer AST or expression lowering. Arena and pool allocators can be exposed as separate library APIs with explicit lifetime contracts. Atomics need dedicated types and LLVM atomic orderings. Manual construction/destruction needs initialization and destruction semantics in the type checker and code generator. RAII and move operations need explicit scope-exit and value-transfer rules. Reference types need a separate type and lifetime design; they will not be implemented by silently changing raw-pointer behavior.
