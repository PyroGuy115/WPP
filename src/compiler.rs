use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{ImportPath, Program};
use crate::parser::{parse_named, FrontendError};
use crate::semantic::{
    analyze_with_modules, analyze_with_source_modules, SemanticError, SemanticModel, SourceModule,
};

/// A program that has passed parsing, name resolution, and type checking.
/// Later compiler stages should accept this wrapper instead of a bare AST.
#[derive(Debug, Clone)]
pub struct ValidatedProgram {
    program: Program,
    semantic: SemanticModel,
    filename: String,
    imported_units: Vec<ValidatedUnit>,
}

/// An imported source module retained for code generation.
#[derive(Debug, Clone)]
pub struct ValidatedUnit {
    filename: String,
    program: Program,
}

impl ValidatedProgram {
    /// The AST is available only after successful parsing and semantic analysis.
    pub fn program(&self) -> &Program {
        &self.program
    }

    /// The symbol/type information produced while validating the AST.
    pub fn semantic(&self) -> &SemanticModel {
        &self.semantic
    }

    pub fn filename(&self) -> &str {
        &self.filename
    }

    pub fn imported_units(&self) -> &[ValidatedUnit] {
        &self.imported_units
    }
}

impl ValidatedUnit {
    pub fn filename(&self) -> &str {
        &self.filename
    }

    pub fn program(&self) -> &Program {
        &self.program
    }
}

#[derive(Debug)]
pub enum ValidationError {
    Io { filename: String, message: String },
    Frontend(FrontendError),
    Semantic(Vec<SemanticError>),
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { filename, message } => write!(f, "wpp: cannot read `{filename}`: {message}"),
            Self::Frontend(error) => error.fmt(f),
            Self::Semantic(errors) => {
                for (index, error) in errors.iter().enumerate() {
                    if index > 0 {
                        writeln!(f)?;
                    }
                    write!(f, "{error}")?;
                }
                Ok(())
            }
        }
    }
}

impl Error for ValidationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Frontend(error) => Some(error),
            Self::Semantic(errors) => errors.first().map(|error| error as &(dyn Error + 'static)),
            Self::Io { .. } => None,
        }
    }
}

/// Parse and semantically analyze one source unit with caller-supplied modules.
pub fn validate_source(
    filename: &str,
    source: &str,
    modules: &HashMap<ImportPath, Program>,
) -> Result<ValidatedProgram, ValidationError> {
    let program = parse_named(filename, source).map_err(ValidationError::Frontend)?;
    let semantic = analyze_with_modules(filename, Some(source), &program, modules)
        .map_err(ValidationError::Semantic)?;
    let mut imported_units = modules
        .iter()
        .map(|(path, program)| ValidatedUnit {
            filename: display_import_path(path),
            program: program.clone(),
        })
        .collect::<Vec<_>>();
    imported_units.sort_by(|left, right| left.filename.cmp(&right.filename));
    Ok(ValidatedProgram {
        program,
        semantic,
        filename: filename.to_owned(),
        imported_units,
    })
}

/// Read a source file, load its quoted imports, and validate it before later compiler stages.
pub fn validate_file(path: impl AsRef<Path>) -> Result<ValidatedProgram, ValidationError> {
    let path = path.as_ref();
    let filename = path.to_string_lossy().into_owned();
    let source = fs::read_to_string(path).map_err(|error| ValidationError::Io {
        filename: filename.clone(),
        message: error.to_string(),
    })?;
    let program = parse_named(&filename, &source).map_err(ValidationError::Frontend)?;
    let mut modules = HashMap::new();
    let mut visited = HashSet::new();
    let mut imported_units = Vec::new();
    load_quoted_imports(
        path,
        &program,
        &mut modules,
        &mut imported_units,
        &mut visited,
    )?;
    let semantic = analyze_with_source_modules(&filename, Some(&source), &program, &modules)
        .map_err(ValidationError::Semantic)?;
    Ok(ValidatedProgram {
        program,
        semantic,
        filename,
        imported_units,
    })
}

fn load_quoted_imports(
    importer_path: &Path,
    program: &Program,
    modules: &mut HashMap<ImportPath, SourceModule>,
    ordered_units: &mut Vec<ValidatedUnit>,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), ValidationError> {
    for import in &program.imports {
        let ImportPath::File(relative) = &import.path else {
            continue;
        };
        let resolved = importer_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(relative);
        let normalized = normalize_path(&resolved);
        if !visited.insert(normalized.clone()) {
            continue;
        }
        let filename = normalized.to_string_lossy().into_owned();
        let source = fs::read_to_string(&normalized).map_err(|error| ValidationError::Io {
            filename: filename.clone(),
            message: error.to_string(),
        })?;
        let imported = parse_named(&filename, &source).map_err(ValidationError::Frontend)?;
        ordered_units.push(ValidatedUnit {
            filename: filename.clone(),
            program: imported.clone(),
        });
        modules.insert(
            import.path.clone(),
            SourceModule {
                filename: filename.clone(),
                source: Some(source),
                program: imported.clone(),
            },
        );
        load_quoted_imports(&normalized, &imported, modules, ordered_units, visited)?;
    }
    Ok(())
}

fn display_import_path(path: &ImportPath) -> String {
    match path {
        ImportPath::Module(parts) => format!("<{}>", parts.join("/")),
        ImportPath::File(path) => path.clone(),
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if normalized
                    .components()
                    .next_back()
                    .is_some_and(|component| matches!(component, std::path::Component::Normal(_)))
                {
                    normalized.pop();
                } else if !path.is_absolute() {
                    normalized.push("..");
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::normalize_path;
    use std::path::{Path, PathBuf};

    #[test]
    fn preserves_parent_components_when_normalizing_relative_paths() {
        assert_eq!(
            normalize_path(Path::new("../../shared/module.wpp")),
            PathBuf::from("../../shared/module.wpp")
        );
        assert_eq!(
            normalize_path(Path::new("project/src/../module.wpp")),
            PathBuf::from("project/module.wpp")
        );
    }
}
