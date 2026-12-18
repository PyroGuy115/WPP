//! Native runtime support is currently emitted as LLVM IR helpers by `codegen`.
//! Keep allocator operations behind the `wpp_claim`/`wpp_release` runtime boundary so a future
//! allocator policy can replace the current libc implementation without changing AST lowering.
//! A separately compiled runtime library is planned as the runtime grows.
