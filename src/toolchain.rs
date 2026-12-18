//! Small process and temporary-directory helpers for the external LLVM toolchain.

use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_WORKSPACE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError(pub String);

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for ToolError {}

pub(crate) struct TempWorkspace {
    path: PathBuf,
}

impl TempWorkspace {
    pub(crate) fn new(label: &str) -> Result<Self, ToolError> {
        let base = std::env::temp_dir();
        for _ in 0..100 {
            let id = NEXT_WORKSPACE.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("wpp-{label}-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(ToolError(format!(
                        "cannot create temporary workspace `{}`: {error}",
                        path.display()
                    )))
                }
            }
        }
        Err(ToolError(
            "cannot reserve a unique temporary workspace".to_owned(),
        ))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(crate) fn run_tool<I, S>(tool: &str, args: I) -> Result<Output, ToolError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let output = Command::new(tool).args(args).output().map_err(|error| {
        ToolError(format!(
            "cannot start `{tool}` (install a matching LLVM/Clang toolchain): {error}"
        ))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let details = if stderr.is_empty() { stdout } else { stderr };
        return Err(ToolError(format!(
            "`{tool}` failed with {}{}",
            output.status,
            if details.is_empty() {
                String::new()
            } else {
                format!(":\n{details}")
            }
        )));
    }
    Ok(output)
}

pub(crate) fn output_text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

pub(crate) fn ensure_llvm_compatible() -> Result<(), ToolError> {
    let mut versions = Vec::new();
    for tool in ["llvm-as", "opt", "llc"] {
        let output = run_tool(tool, ["--version"])?;
        let text = output_text(&output);
        let major = parse_llvm_major(&text).ok_or_else(|| {
            ToolError(format!(
                "could not determine LLVM version reported by `{tool}`"
            ))
        })?;
        versions.push((tool, major));
    }
    let expected = versions[0].1;
    if let Some((tool, actual)) = versions.iter().find(|(_, major)| *major != expected) {
        return Err(ToolError(format!(
            "LLVM tool version mismatch: llvm-as is {expected}, but {tool} is {actual}"
        )));
    }
    Ok(())
}

pub(crate) fn parse_llvm_major(text: &str) -> Option<u32> {
    text.lines().find_map(|line| {
        let marker = line.find("version ")? + "version ".len();
        line[marker..]
            .split(|character: char| !character.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    })
}
