use std::collections::{HashMap, HashSet};

use crate::ast::{AccessModifier, ImportPath};
use crate::lexer::token::Span;

use super::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VariableStorage {
    Global,
    Local,
    Parameter,
    Field,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableSymbol {
    pub name: String,
    pub ty: Type,
    pub is_constant: bool,
    pub initialized: bool,
    pub storage: VariableStorage,
    pub access: Option<AccessModifier>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionSymbol {
    pub name: String,
    pub return_type: Type,
    pub parameter_types: Vec<Type>,
    pub parameter_names: Vec<String>,
    pub defined: bool,
    pub variadic: bool,
    pub access: Option<AccessModifier>,
    pub span: Span,
}

impl FunctionSymbol {
    pub fn signature(&self) -> String {
        let params = self
            .parameter_types
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        format!("{}({params}) -> {}", self.name, self.return_type)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StructureSymbol {
    pub name: String,
    pub fields: HashMap<String, VariableSymbol>,
    pub methods: HashMap<String, Vec<FunctionSymbol>>,
    pub implements: Vec<String>,
    pub span: Option<Span>,
    pub filename: String,
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EnumSymbol {
    pub name: String,
    pub variants: HashMap<String, Span>,
    pub span: Option<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InterfaceSymbol {
    pub name: String,
    pub methods: HashMap<String, Vec<FunctionSymbol>>,
    pub span: Option<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedModuleSymbol {
    pub path: ImportPath,
    pub exports: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeSymbols {
    pub owner: String,
    pub symbols: HashMap<String, VariableSymbol>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SymbolTable {
    pub globals: HashMap<String, VariableSymbol>,
    pub functions: HashMap<String, Vec<FunctionSymbol>>,
    pub structures: HashMap<String, StructureSymbol>,
    pub enums: HashMap<String, EnumSymbol>,
    pub interfaces: HashMap<String, InterfaceSymbol>,
    pub namespaces: HashSet<String>,
    pub imported_modules: HashMap<ImportPath, ImportedModuleSymbol>,
    /// A snapshot of every lexical scope the analyzer visited.
    pub local_scopes: Vec<ScopeSymbols>,
}
