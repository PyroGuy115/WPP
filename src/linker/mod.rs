//! LLVM object emission and native executable linking.

use std::fs;
use std::path::Path;

use crate::toolchain::{
    ensure_llvm_compatible, output_text, parse_llvm_major, run_tool, TempWorkspace, ToolError,
};

/// Emit an x86-64 Linux ELF relocatable object from verified LLVM IR.
pub fn emit_object(ir: &str, output: impl AsRef<Path>) -> Result<(), ToolError> {
    ensure_llvm_compatible()?;
    let output = output.as_ref();
    ensure_parent(output)?;
    let workspace = TempWorkspace::new("llc")?;
    let input_ir = workspace.path().join("module.ll");
    fs::write(&input_ir, ir)
        .map_err(|error| ToolError(format!("cannot write temporary LLVM IR: {error}")))?;
    run_tool(
        "llc",
        [
            "-mtriple=x86_64-pc-linux-gnu".as_ref(),
            "-filetype=obj".as_ref(),
            "-relocation-model=pic".as_ref(),
            "-O=2".as_ref(),
            input_ir.as_os_str(),
            "-o".as_ref(),
            output.as_os_str(),
        ],
    )?;
    Ok(())
}

/// Link a native object into an ELF executable with Clang's system linker driver.
pub fn link_object(object: impl AsRef<Path>, output: impl AsRef<Path>) -> Result<(), ToolError> {
    let output = output.as_ref();
    ensure_parent(output)?;
    let llvm_version = run_tool("llc", ["--version"])?;
    let llvm_major = parse_llvm_major(&output_text(&llvm_version)).ok_or_else(|| {
        ToolError("could not determine LLVM version reported by `llc`".to_owned())
    })?;
    let clang = find_clang(llvm_major)?;
    let clang_version = run_tool(&clang, ["--version"])?;
    let clang_major = parse_llvm_major(&output_text(&clang_version))
        .ok_or_else(|| ToolError(format!("could not determine version reported by `{clang}`")))?;
    if clang_major != llvm_major {
        return Err(ToolError(format!(
            "LLVM/Clang version mismatch: llc is {llvm_major}, but {clang} is {clang_major}"
        )));
    }
    run_tool(
        &clang,
        [
            object.as_ref().as_os_str(),
            "-o".as_ref(),
            output.as_os_str(),
        ],
    )?;
    Ok(())
}

pub(crate) fn compile_executable(ir: &str, output: impl AsRef<Path>) -> Result<(), ToolError> {
    let workspace = TempWorkspace::new("link")?;
    let object = workspace.path().join("program.o");
    emit_object(ir, &object)?;
    link_object(object, output)
}

fn ensure_parent(path: &Path) -> Result<(), ToolError> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        if !parent.is_dir() {
            return Err(ToolError(format!(
                "output directory `{}` does not exist",
                parent.display()
            )));
        }
    }
    Ok(())
}

fn find_clang(llvm_major: u32) -> Result<String, ToolError> {
    if let Some(clang) = std::env::var_os("WPP_CLANG") {
        return Ok(clang.to_string_lossy().into_owned());
    }
    let versioned = format!("clang-{llvm_major}");
    for candidate in ["clang", versioned.as_str()] {
        if std::process::Command::new(candidate)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
        {
            return Ok(candidate.to_owned());
        }
    }
    Err(ToolError(format!(
        "cannot find Clang {llvm_major} (set WPP_CLANG or install matching Clang)"
    )))
}
