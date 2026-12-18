mod analyzer;
mod diagnostics;
mod symbols;
mod types;

use std::collections::{HashMap, HashSet, VecDeque};

use crate::ast::{Declaration, ImportPath, Program};

pub use analyzer::SemanticModel;
pub use diagnostics::SemanticError;
pub use symbols::{
    EnumSymbol, FunctionSymbol, ImportedModuleSymbol, InterfaceSymbol, ScopeSymbols,
    StructureSymbol, SymbolTable, VariableStorage, VariableSymbol,
};
pub use types::{IntegerInfo, Type};

/// Parsed source for one imported module, retained for accurate diagnostics.
#[derive(Debug, Clone)]
pub struct SourceModule {
    pub filename: String,
    pub source: Option<String>,
    pub program: Program,
}

/// Analyze one translation unit and its built-in standard-library imports.
pub fn analyze(program: &Program) -> Result<SemanticModel, Vec<SemanticError>> {
    analyze_named("<memory>", None, program)
}

/// Analyze a translation unit, retaining source excerpts in diagnostics.
pub fn analyze_named(
    filename: &str,
    source: Option<&str>,
    program: &Program,
) -> Result<SemanticModel, Vec<SemanticError>> {
    analyze_with_modules(filename, source, program, &HashMap::new())
}

/// Analyze a translation unit with already parsed imported source modules.
/// Keys in `modules` must match the corresponding `muster` import path.
pub fn analyze_with_modules(
    filename: &str,
    source: Option<&str>,
    program: &Program,
    modules: &HashMap<ImportPath, Program>,
) -> Result<SemanticModel, Vec<SemanticError>> {
    let modules = modules
        .iter()
        .map(|(path, program)| {
            (
                path.clone(),
                SourceModule {
                    filename: display_import(path),
                    source: None,
                    program: program.clone(),
                },
            )
        })
        .collect();
    analyze_with_source_modules(filename, source, program, &modules)
}

/// Analyze with imported source and filename metadata retained for diagnostics.
pub fn analyze_with_source_modules(
    filename: &str,
    source: Option<&str>,
    program: &Program,
    modules: &HashMap<ImportPath, SourceModule>,
) -> Result<SemanticModel, Vec<SemanticError>> {
    let mut units = Vec::new();
    let mut imported_symbols = HashMap::new();
    let mut errors = Vec::new();
    let mut seen = HashSet::new();
    let mut pending: VecDeque<(Option<ImportPath>, Program, String, Option<String>)> =
        VecDeque::new();
    pending.push_back((
        None,
        program.clone(),
        filename.to_owned(),
        source.map(str::to_owned),
    ));

    while let Some((module_path, unit, unit_filename, unit_source)) = pending.pop_front() {
        if let Some(path) = &module_path {
            if !seen.insert(path.clone()) {
                continue;
            }
            imported_symbols
                .entry(path.clone())
                .or_insert_with(|| ImportedModuleSymbol {
                    path: path.clone(),
                    exports: exported_names(&unit.declarations),
                });
        }
        for import in &unit.imports {
            if seen.contains(&import.path) {
                continue;
            }
            if is_builtin_module(&import.path) {
                seen.insert(import.path.clone());
                let exports = match &import.path {
                    ImportPath::Module(parts)
                        if parts == &["wagner".to_owned(), "console".to_owned()] =>
                    {
                        HashSet::from(["broadcast".to_owned(), "receive".to_owned()])
                    }
                    _ => HashSet::new(),
                };
                imported_symbols.insert(
                    import.path.clone(),
                    ImportedModuleSymbol {
                        path: import.path.clone(),
                        exports,
                    },
                );
                continue;
            }
            if let Some(module) = modules.get(&import.path) {
                pending.push_back((
                    Some(import.path.clone()),
                    module.program.clone(),
                    module.filename.clone(),
                    module.source.clone(),
                ));
            } else {
                errors.push(SemanticError::new(
                    &unit_filename,
                    unit_source.as_deref(),
                    import.span,
                    format!(
                        "cannot resolve imported module `{}`",
                        display_import(&import.path)
                    ),
                ));
                // Mark it seen so duplicate imports produce one diagnostic.
                seen.insert(import.path.clone());
            }
        }
        units.push((module_path, unit, unit_filename, unit_source));
    }

    analyzer::analyze_programs(filename, source, units, imported_symbols, errors)
}

fn is_builtin_module(path: &ImportPath) -> bool {
    matches!(path, ImportPath::Module(parts) if parts == &["wagner".to_owned(), "console".to_owned()] || parts == &["wagner".to_owned(), "math".to_owned()])
}

fn display_import(path: &ImportPath) -> String {
    match path {
        ImportPath::Module(parts) => format!("<{}>", parts.join("/")),
        ImportPath::File(file) => format!("{file:?}"),
    }
}

fn exported_names(declarations: &[Declaration]) -> HashSet<String> {
    fn collect(
        declarations: &[Declaration],
        namespace: &mut Vec<String>,
        output: &mut HashSet<String>,
    ) {
        for declaration in declarations {
            match declaration {
                Declaration::Namespace(decl) => {
                    namespace.push(decl.name.clone());
                    collect(&decl.declarations, namespace, output);
                    namespace.pop();
                }
                Declaration::Function(decl) => {
                    output.insert(qualify(namespace, &decl.name));
                }
                Declaration::Variable(decl) => {
                    output.insert(qualify(namespace, &decl.name));
                }
                Declaration::Formation(decl) => {
                    output.insert(qualify(namespace, &decl.name));
                }
                Declaration::Enum(decl) => {
                    output.insert(qualify(namespace, &decl.name));
                }
                Declaration::Interface(decl) => {
                    output.insert(qualify(namespace, &decl.name));
                }
            }
        }
    }
    let mut exports = HashSet::new();
    collect(declarations, &mut Vec::new(), &mut exports);
    exports
}

fn qualify(namespace: &[String], name: &str) -> String {
    if namespace.is_empty() {
        name.to_owned()
    } else {
        format!("{}::{name}", namespace.join("::"))
    }
}
