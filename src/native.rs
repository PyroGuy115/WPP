//! End-to-end native compilation from validated source to LLVM IR, objects, or executables.

use std::error::Error;
use std::fmt;
use std::fs;
use std::path::Path;

use crate::codegen::generate_ir;
use crate::compiler::{validate_file, ValidationError};
use crate::linker;
use crate::optimizer::optimize_ir;
use crate::toolchain::ToolError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Executable,
    Object,
    LlvmIr,
}

#[derive(Debug)]
pub enum NativeBuildError {
    Validation(ValidationError),
    Codegen(String),
    Tool(ToolError),
    Io(String),
}

impl fmt::Display for NativeBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(error) => error.fmt(f),
            Self::Codegen(message) => write!(f, "wpp: LLVM code generation failed: {message}"),
            Self::Tool(error) => write!(f, "wpp: {error}"),
            Self::Io(message) => write!(f, "wpp: {message}"),
        }
    }
}

impl Error for NativeBuildError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Validation(error) => Some(error),
            Self::Tool(error) => Some(error),
            Self::Codegen(_) | Self::Io(_) => None,
        }
    }
}

impl From<ToolError> for NativeBuildError {
    fn from(value: ToolError) -> Self {
        Self::Tool(value)
    }
}

/// Compile a source file through semantic validation, LLVM verification and optimization,
/// followed by the requested native output stage.
pub fn compile_file(
    source: impl AsRef<Path>,
    output: impl AsRef<Path>,
    kind: OutputKind,
) -> Result<(), NativeBuildError> {
    let validated = validate_file(source).map_err(NativeBuildError::Validation)?;
    let ir = generate_ir(&validated).map_err(|error| NativeBuildError::Codegen(error.message))?;
    let optimized = optimize_ir(&ir)?;
    let output = output.as_ref();
    match kind {
        OutputKind::Executable => linker::compile_executable(&optimized, output)?,
        OutputKind::Object => linker::emit_object(&optimized, output)?,
        OutputKind::LlvmIr => fs::write(output, optimized).map_err(|error| {
            NativeBuildError::Io(format!("cannot write `{}`: {error}", output.display()))
        })?,
    }
    Ok(())
}
