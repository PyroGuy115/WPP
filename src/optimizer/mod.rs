//! LLVM IR verification and optimization using the installed LLVM tools.

use std::fs;

use crate::toolchain::{ensure_llvm_compatible, run_tool, TempWorkspace, ToolError};

/// Assemble and verify generated IR, run LLVM's standard O2 pipeline, and return optimized IR.
pub fn optimize_ir(ir: &str) -> Result<String, ToolError> {
    ensure_llvm_compatible()?;
    let workspace = TempWorkspace::new("opt")?;
    let input_ir = workspace.path().join("input.ll");
    let bitcode = workspace.path().join("input.bc");
    let optimized_ir = workspace.path().join("optimized.ll");
    fs::write(&input_ir, ir)
        .map_err(|error| ToolError(format!("cannot write temporary LLVM IR: {error}")))?;

    run_tool(
        "llvm-as",
        [input_ir.as_os_str(), "-o".as_ref(), bitcode.as_os_str()],
    )?;
    run_tool(
        "opt",
        [
            "-passes=default<O2>".as_ref(),
            "-verify-each".as_ref(),
            "-S".as_ref(),
            bitcode.as_os_str(),
            "-o".as_ref(),
            optimized_ir.as_os_str(),
        ],
    )?;
    fs::read_to_string(&optimized_ir)
        .map_err(|error| ToolError(format!("cannot read optimized LLVM IR: {error}")))
}
