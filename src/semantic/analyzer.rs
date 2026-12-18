use std::collections::{HashMap, HashSet};

use crate::ast::{
    AccessModifier, AssignmentOperator, BinaryOperator, Block, Declaration, Expression,
    ExpressionKind, ForInitializer, FormationDecl, FormationMember, FunctionDecl, ImportPath,
    Literal, Program, Statement, StatementKind, TypeKind, TypeRef, UnaryOperator, VariableDecl,
};
use crate::lexer::token::{Position, Span};

use super::diagnostics::SemanticError;
use super::symbols::{
    EnumSymbol, FunctionSymbol, ImportedModuleSymbol, InterfaceSymbol, ScopeSymbols,
    StructureSymbol, SymbolTable, VariableStorage, VariableSymbol,
};
use super::Type;

#[derive(Debug, Clone)]
pub struct SemanticModel {
    pub symbols: SymbolTable,
    pub expression_types: HashMap<Span, Type>,
    /// Expression types keyed by source filename so imported units cannot collide on spans.
    pub expression_types_by_source: HashMap<String, HashMap<Span, Type>>,
    /// Overload resolutions keyed by source filename and call-expression span.
    pub resolved_calls_by_source: HashMap<String, HashMap<Span, FunctionSymbol>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeclKind {
    Value,
    Function,
    Type,
    Namespace,
}

#[derive(Debug, Clone)]
struct Scope {
    owner: String,
    symbols: HashMap<String, VariableSymbol>,
}

#[derive(Debug, Clone)]
struct FunctionWork {
    function: FunctionDecl,
    namespace: Vec<String>,
    structure: Option<String>,
    filename: String,
    source: Option<String>,
}

#[derive(Debug, Clone)]
struct InitializerWork {
    variable: VariableDecl,
    namespace: Vec<String>,
    structure: Option<String>,
    filename: String,
    source: Option<String>,
}

pub(super) fn analyze_programs(
    filename: &str,
    source: Option<&str>,
    units: Vec<(Option<ImportPath>, Program, String, Option<String>)>,
    imports: HashMap<ImportPath, ImportedModuleSymbol>,
    initial_errors: Vec<SemanticError>,
) -> Result<SemanticModel, Vec<SemanticError>> {
    Analyzer::new(filename, source, units, imports, initial_errors).run()
}

struct Analyzer {
    filename: String,
    source: Option<String>,
    units: Vec<(Option<ImportPath>, Program, String, Option<String>)>,
    errors: Vec<SemanticError>,
    symbols: SymbolTable,
    declaration_kinds: HashMap<String, DeclKind>,
    scopes: Vec<Scope>,
    current_namespace: Vec<String>,
    current_structure: Option<String>,
    current_return: Option<Type>,
    loop_depth: usize,
    unsafe_depth: usize,
    functions_to_check: Vec<FunctionWork>,
    initializers_to_check: Vec<InitializerWork>,
    expression_types: HashMap<Span, Type>,
    expression_types_by_source: HashMap<String, HashMap<Span, Type>>,
    resolved_calls_by_source: HashMap<String, HashMap<Span, FunctionSymbol>>,
}

impl Analyzer {
    fn new(
        filename: &str,
        source: Option<&str>,
        units: Vec<(Option<ImportPath>, Program, String, Option<String>)>,
        imports: HashMap<ImportPath, ImportedModuleSymbol>,
        errors: Vec<SemanticError>,
    ) -> Self {
        let mut symbols = SymbolTable {
            imported_modules: imports,
            ..SymbolTable::default()
        };
        let at = units
            .last()
            .map_or_else(empty_span, |(_, program, _, _)| program.span);
        let mut declaration_kinds = HashMap::new();
        declaration_kinds.insert("claim".into(), DeclKind::Function);
        declaration_kinds.insert("release".into(), DeclKind::Function);
        if symbols
            .imported_modules
            .contains_key(&ImportPath::Module(vec!["wagner".into(), "console".into()]))
        {
            symbols.functions.insert(
                "broadcast".into(),
                vec![FunctionSymbol {
                    name: "broadcast".into(),
                    return_type: Type::Void,
                    parameter_types: Vec::new(),
                    parameter_names: Vec::new(),
                    defined: true,
                    variadic: true,
                    access: None,
                    span: at,
                }],
            );
            declaration_kinds.insert("broadcast".into(), DeclKind::Function);
            declaration_kinds.insert("receive".into(), DeclKind::Function);
        }
        Self {
            filename: filename.into(),
            source: source.map(str::to_owned),
            units,
            errors,
            symbols,
            declaration_kinds,
            scopes: Vec::new(),
            current_namespace: Vec::new(),
            current_structure: None,
            current_return: None,
            loop_depth: 0,
            unsafe_depth: 0,
            functions_to_check: Vec::new(),
            initializers_to_check: Vec::new(),
            expression_types: HashMap::new(),
            expression_types_by_source: HashMap::new(),
            resolved_calls_by_source: HashMap::new(),
        }
    }

    fn run(mut self) -> Result<SemanticModel, Vec<SemanticError>> {
        let units = std::mem::take(&mut self.units);
        for (_, program, filename, source) in &units {
            self.filename.clone_from(filename);
            self.source.clone_from(source);
            self.collect_types(&program.declarations, &[]);
        }
        for (_, program, filename, source) in &units {
            self.filename.clone_from(filename);
            self.source.clone_from(source);
            self.collect_values(&program.declarations, &[]);
        }
        self.check_structure_layouts();
        self.check_interface_implementations();
        self.check_global_and_field_initializers();
        self.check_function_bodies();
        if self.errors.is_empty() {
            Ok(SemanticModel {
                symbols: self.symbols,
                expression_types: self.expression_types,
                expression_types_by_source: self.expression_types_by_source,
                resolved_calls_by_source: self.resolved_calls_by_source,
            })
        } else {
            Err(self.errors)
        }
    }

    fn collect_types(&mut self, declarations: &[Declaration], namespace: &[String]) {
        for declaration in declarations {
            match declaration {
                Declaration::Namespace(decl) => {
                    let mut nested = namespace.to_vec();
                    nested.push(decl.name.clone());
                    let full = nested.join("::");
                    if !self.reserve_name(&full, DeclKind::Namespace, decl.span, true) {
                        continue;
                    }
                    self.symbols.namespaces.insert(full);
                    self.collect_types(&decl.declarations, &nested);
                }
                Declaration::Formation(decl) => {
                    let full = qualify(namespace, &decl.name);
                    if self.reserve_name(&full, DeclKind::Type, decl.span, false) {
                        self.symbols
                            .structures
                            .entry(full.clone())
                            .or_insert_with(|| StructureSymbol {
                                name: full,
                                fields: HashMap::new(),
                                methods: HashMap::new(),
                                implements: Vec::new(),
                                span: Some(decl.span),
                                filename: self.filename.clone(),
                                source: self.source.clone(),
                            });
                    }
                }
                Declaration::Enum(decl) => {
                    let full = qualify(namespace, &decl.name);
                    if self.reserve_name(&full, DeclKind::Type, decl.span, false) {
                        let mut symbol = EnumSymbol {
                            name: full.clone(),
                            variants: HashMap::new(),
                            span: Some(decl.span),
                        };
                        for variant in &decl.variants {
                            if symbol
                                .variants
                                .insert(variant.name.clone(), variant.span)
                                .is_some()
                            {
                                self.error(
                                    variant.span,
                                    format!("duplicate enum variant `{}`", variant.name),
                                );
                            }
                        }
                        self.symbols.enums.insert(full, symbol);
                    }
                }
                Declaration::Interface(decl) => {
                    let full = qualify(namespace, &decl.name);
                    if self.reserve_name(&full, DeclKind::Type, decl.span, false) {
                        self.symbols.interfaces.insert(
                            full.clone(),
                            InterfaceSymbol {
                                name: full,
                                methods: HashMap::new(),
                                span: Some(decl.span),
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }

    fn collect_values(&mut self, declarations: &[Declaration], namespace: &[String]) {
        for declaration in declarations {
            match declaration {
                Declaration::Namespace(decl) => {
                    let mut nested = namespace.to_vec();
                    nested.push(decl.name.clone());
                    self.collect_values(&decl.declarations, &nested);
                }
                Declaration::Variable(variable) => {
                    let name = qualify(namespace, &variable.name);
                    if !self.reserve_name(&name, DeclKind::Value, variable.span, false) {
                        continue;
                    }
                    if variable.is_constant && variable.initializer.is_none() {
                        self.error(
                            variable.span,
                            format!("constant `{name}` requires an initializer"),
                        );
                    }
                    let Some(ty) = self.resolve_type(&variable.ty, namespace, false) else {
                        continue;
                    };
                    let symbol = VariableSymbol {
                        name: name.clone(),
                        ty,
                        is_constant: variable.is_constant,
                        initialized: true,
                        storage: VariableStorage::Global,
                        access: None,
                        span: variable.span,
                    };
                    self.symbols.globals.insert(name.clone(), symbol);
                    if variable.initializer.is_some() {
                        self.initializers_to_check.push(InitializerWork {
                            variable: variable.clone(),
                            namespace: namespace.to_vec(),
                            structure: None,
                            filename: self.filename.clone(),
                            source: self.source.clone(),
                        });
                    }
                }
                Declaration::Function(function) => {
                    self.register_free_function(function, namespace);
                }
                Declaration::Formation(formation) => {
                    self.collect_formation(formation, namespace);
                }
                Declaration::Interface(interface) => {
                    self.collect_interface(interface, namespace);
                }
                Declaration::Enum(_) => {}
            }
        }
    }

    fn collect_formation(&mut self, formation: &FormationDecl, namespace: &[String]) {
        let full = qualify(namespace, &formation.name);
        if self.symbols.structures.get(&full).and_then(|s| s.span) != Some(formation.span) {
            return;
        }
        let implements = formation
            .implements
            .iter()
            .map(|name| self.resolve_name(name, namespace))
            .collect();
        if let Some(symbol) = self.symbols.structures.get_mut(&full) {
            symbol.implements = implements;
        }
        let mut access = AccessModifier::Conceal;
        for member in &formation.members {
            match member {
                FormationMember::AccessLabel(new_access, _) => access = *new_access,
                FormationMember::Field(field) => {
                    if field.is_constant && field.initializer.is_none() {
                        self.error(
                            field.span,
                            format!(
                                "constant field `{}::{}` requires an initializer",
                                full, field.name
                            ),
                        );
                    }
                    let Some(ty) = self.resolve_type(&field.ty, namespace, false) else {
                        continue;
                    };
                    let field_symbol = VariableSymbol {
                        name: field.name.clone(),
                        ty,
                        is_constant: field.is_constant,
                        initialized: true,
                        storage: VariableStorage::Field,
                        access: Some(access),
                        span: field.span,
                    };
                    let Some(structure_symbol) = self.symbols.structures.get_mut(&full) else {
                        continue;
                    };
                    if structure_symbol.fields.contains_key(&field.name)
                        || structure_symbol.methods.contains_key(&field.name)
                    {
                        self.error(
                            field.span,
                            format!(
                                "duplicate or conflicting member `{}` in formation `{full}`",
                                field.name
                            ),
                        );
                    } else {
                        structure_symbol
                            .fields
                            .insert(field.name.clone(), field_symbol);
                    }
                    if field.initializer.is_some() {
                        self.initializers_to_check.push(InitializerWork {
                            variable: field.clone(),
                            namespace: namespace.to_vec(),
                            structure: Some(full.clone()),
                            filename: self.filename.clone(),
                            source: self.source.clone(),
                        });
                    }
                }
                FormationMember::Method(method) => {
                    self.register_method(method, namespace, &full, access)
                }
            }
        }
    }

    fn collect_interface(&mut self, interface: &crate::ast::InterfaceDecl, namespace: &[String]) {
        let full = qualify(namespace, &interface.name);
        if self.symbols.interfaces.get(&full).and_then(|s| s.span) != Some(interface.span) {
            return;
        }
        for method in &interface.methods {
            let Some(symbol) =
                self.function_symbol(method, namespace, Some(AccessModifier::Expose), false)
            else {
                continue;
            };
            let Some(interface_symbol) = self.symbols.interfaces.get_mut(&full) else {
                continue;
            };
            insert_overload(
                &mut interface_symbol.methods,
                method.span,
                symbol,
                &mut self.errors,
                &self.filename,
                self.source.as_deref(),
            );
        }
    }

    fn register_free_function(&mut self, function: &FunctionDecl, namespace: &[String]) {
        let full = qualify(namespace, &function.name);
        if !self.reserve_name(&full, DeclKind::Function, function.span, true) {
            return;
        }
        let Some(mut symbol) =
            self.function_symbol(function, namespace, None, function.body.is_some())
        else {
            return;
        };
        symbol.name = full.clone();
        insert_overload(
            &mut self.symbols.functions,
            function.span,
            symbol,
            &mut self.errors,
            &self.filename,
            self.source.as_deref(),
        );
        if function.body.is_some() {
            self.functions_to_check.push(FunctionWork {
                function: function.clone(),
                namespace: namespace.to_vec(),
                structure: None,
                filename: self.filename.clone(),
                source: self.source.clone(),
            });
        }
    }

    fn register_method(
        &mut self,
        method: &FunctionDecl,
        namespace: &[String],
        structure: &str,
        access: AccessModifier,
    ) {
        if let Some(struct_symbol) = self.symbols.structures.get_mut(structure) {
            if struct_symbol.fields.contains_key(&method.name) {
                self.error(
                    method.span,
                    format!(
                        "method `{}` conflicts with a field in `{structure}`",
                        method.name
                    ),
                );
                return;
            }
        }
        let Some(symbol) =
            self.function_symbol(method, namespace, Some(access), method.body.is_some())
        else {
            return;
        };
        if let Some(struct_symbol) = self.symbols.structures.get_mut(structure) {
            insert_overload(
                &mut struct_symbol.methods,
                method.span,
                symbol,
                &mut self.errors,
                &self.filename,
                self.source.as_deref(),
            );
        }
        if method.body.is_some() {
            self.functions_to_check.push(FunctionWork {
                function: method.clone(),
                namespace: namespace.to_vec(),
                structure: Some(structure.to_owned()),
                filename: self.filename.clone(),
                source: self.source.clone(),
            });
        }
    }

    fn function_symbol(
        &mut self,
        function: &FunctionDecl,
        namespace: &[String],
        access: Option<AccessModifier>,
        defined: bool,
    ) -> Option<FunctionSymbol> {
        let return_type = self.resolve_type(&function.return_type, namespace, true)?;
        let mut parameter_types = Vec::with_capacity(function.parameters.len());
        let mut parameter_names = Vec::with_capacity(function.parameters.len());
        for parameter in &function.parameters {
            let Some(ty) = self.resolve_type(&parameter.ty, namespace, false) else {
                return None;
            };
            parameter_types.push(ty);
            parameter_names.push(parameter.name.clone());
        }
        Some(FunctionSymbol {
            name: function.name.clone(),
            return_type,
            parameter_types,
            parameter_names,
            defined,
            variadic: false,
            access,
            span: function.span,
        })
    }

    fn resolve_type(
        &mut self,
        reference: &TypeRef,
        namespace: &[String],
        allow_void: bool,
    ) -> Option<Type> {
        let mut ty = match &reference.kind {
            TypeKind::Void => Type::Void,
            TypeKind::Bool => Type::Bool,
            TypeKind::Char => Type::Char,
            TypeKind::Byte => Type::Byte,
            TypeKind::Int => Type::Int,
            TypeKind::I8 => Type::I8,
            TypeKind::I16 => Type::I16,
            TypeKind::I32 => Type::I32,
            TypeKind::I64 => Type::I64,
            TypeKind::U8 => Type::U8,
            TypeKind::U16 => Type::U16,
            TypeKind::U32 => Type::U32,
            TypeKind::U64 => Type::U64,
            TypeKind::Usize => Type::Usize,
            TypeKind::Float => Type::Float,
            TypeKind::Double => Type::Double,
            TypeKind::String => Type::String,
            TypeKind::Named(name) => {
                let full = self.resolve_name(name, namespace);
                if self.symbols.structures.contains_key(&full) {
                    Type::Structure(full)
                } else if self.symbols.enums.contains_key(&full) {
                    Type::Enum(full)
                } else if self.symbols.interfaces.contains_key(&full) {
                    Type::Interface(full)
                } else {
                    self.error(reference.span, format!("unknown type `{name}`"));
                    return None;
                }
            }
        };
        if ty == Type::Void
            && (!allow_void
                || reference.pointer_depth == 0 && !reference.array_dimensions.is_empty())
        {
            self.error(reference.span, "`void` is not a value type");
            return None;
        }
        for _ in 0..reference.pointer_depth {
            ty = Type::Pointer(Box::new(ty));
        }
        for dimension in reference.array_dimensions.iter().rev() {
            let size = match dimension {
                None => None,
                Some(expression) => match self.constant_array_size(expression) {
                    Some(size) if size > 0 => Some(size),
                    Some(_) => {
                        self.error(expression.span, "array size must be greater than zero");
                        return None;
                    }
                    None => {
                        self.error(
                            expression.span,
                            "array size must be a non-negative integer constant",
                        );
                        return None;
                    }
                },
            };
            if ty == Type::Void {
                self.error(reference.span, "arrays cannot have element type `void`");
                return None;
            }
            ty = Type::Array(Box::new(ty), size);
        }
        if matches!(ty, Type::Interface(_)) {
            self.error(reference.span, "interfaces cannot be used as value types");
            return None;
        }
        Some(ty)
    }

    fn constant_array_size(&self, expression: &Expression) -> Option<usize> {
        let ExpressionKind::Literal(Literal::Integer(value)) = &expression.kind else {
            return None;
        };
        let normalized = value.replace('_', "");
        let parsed = if let Some(hex) = normalized
            .strip_prefix("0x")
            .or_else(|| normalized.strip_prefix("0X"))
        {
            usize::from_str_radix(hex, 16).ok()
        } else if let Some(binary) = normalized
            .strip_prefix("0b")
            .or_else(|| normalized.strip_prefix("0B"))
        {
            usize::from_str_radix(binary, 2).ok()
        } else {
            normalized.parse().ok()
        };
        parsed
    }

    fn reserve_name(&mut self, name: &str, kind: DeclKind, span: Span, allow_same: bool) -> bool {
        match self.declaration_kinds.get(name).copied() {
            None => {
                self.declaration_kinds.insert(name.to_owned(), kind);
                true
            }
            Some(existing)
                if allow_same
                    && (existing == kind
                        || existing == DeclKind::Function && kind == DeclKind::Function
                        || existing == DeclKind::Namespace && kind == DeclKind::Namespace) =>
            {
                true
            }
            Some(_) => {
                self.error(
                    span,
                    format!("duplicate or conflicting declaration of `{name}`"),
                );
                false
            }
        }
    }

    fn resolve_name(&self, name: &str, namespace: &[String]) -> String {
        if name.contains("::") {
            return name.to_owned();
        }
        for length in (0..=namespace.len()).rev() {
            let candidate = qualify(&namespace[..length], name);
            if self.declaration_kinds.contains_key(&candidate)
                || self.symbols.structures.contains_key(&candidate)
                || self.symbols.enums.contains_key(&candidate)
                || self.symbols.interfaces.contains_key(&candidate)
                || self.symbols.functions.contains_key(&candidate)
                || self.symbols.globals.contains_key(&candidate)
            {
                return candidate;
            }
        }
        qualify(namespace, name)
    }

    fn error(&mut self, span: Span, message: impl Into<String>) {
        self.errors.push(SemanticError::new(
            &self.filename,
            self.source.as_deref(),
            span,
            message,
        ));
    }

    fn check_structure_layouts(&mut self) {
        let structures = self.symbols.structures.clone();
        for (name, structure) in &structures {
            let old_filename = std::mem::replace(&mut self.filename, structure.filename.clone());
            let old_source = std::mem::replace(&mut self.source, structure.source.clone());
            let mut visited = HashSet::new();
            let mut stack = Vec::new();
            if let Some((span, cycle)) =
                find_value_cycle(name, &structures, &mut visited, &mut stack)
            {
                self.error(
                    span,
                    format!(
                        "formation has an infinitely sized value cycle: {}",
                        cycle.join(" -> ")
                    ),
                );
            }
            self.filename = old_filename;
            self.source = old_source;
        }
    }

    fn check_interface_implementations(&mut self) {
        let structures: Vec<_> = self.symbols.structures.values().cloned().collect();
        for structure in structures {
            let old_filename = std::mem::replace(&mut self.filename, structure.filename.clone());
            let old_source = std::mem::replace(&mut self.source, structure.source.clone());
            for interface_name in &structure.implements {
                let Some(interface) = self.symbols.interfaces.get(interface_name).cloned() else {
                    let span = structure.span.unwrap_or_else(empty_span);
                    self.error(
                        span,
                        format!(
                            "formation `{}` implements unknown interface `{interface_name}`",
                            structure.name
                        ),
                    );
                    continue;
                };
                for (method_name, required_overloads) in interface.methods {
                    for required in required_overloads {
                        let actual = structure.methods.get(&method_name).and_then(|overloads| {
                            overloads.iter().find(|method| {
                                method.access == Some(AccessModifier::Expose)
                                    && method.parameter_types == required.parameter_types
                                    && method.return_type == required.return_type
                            })
                        });
                        if actual.is_none() {
                            self.error(structure.span.unwrap_or_else(empty_span), format!(
                                "formation `{}` does not provide exposed method `{}` required by interface `{}`",
                                structure.name, required.signature(), interface_name
                            ));
                        }
                    }
                }
            }
            self.filename = old_filename;
            self.source = old_source;
        }
    }

    fn check_global_and_field_initializers(&mut self) {
        let work = std::mem::take(&mut self.initializers_to_check);
        for initializer in work {
            let Some(value) = initializer.variable.initializer.as_ref() else {
                continue;
            };
            let old_filename = std::mem::replace(&mut self.filename, initializer.filename.clone());
            let old_source = std::mem::replace(&mut self.source, initializer.source.clone());
            let name = if let Some(structure) = &initializer.structure {
                self.symbols
                    .structures
                    .get(structure)
                    .and_then(|s| s.fields.get(&initializer.variable.name))
                    .map(|v| v.ty.clone())
            } else {
                let full = self.resolve_name(&initializer.variable.name, &initializer.namespace);
                self.symbols.globals.get(&full).map(|v| v.ty.clone())
            };
            let Some(expected) = name else { continue };
            let old_namespace =
                std::mem::replace(&mut self.current_namespace, initializer.namespace.clone());
            let old_structure =
                std::mem::replace(&mut self.current_structure, initializer.structure.clone());
            let actual = self.check_expression(value, false);
            if let Some(actual) = actual {
                if self
                    .expression_conversion_cost(value, &actual.ty, &expected)
                    .is_none()
                {
                    self.error(
                        value.span,
                        format!("cannot initialize `{}` with `{}`", expected, actual.ty),
                    );
                }
            }
            self.current_namespace = old_namespace;
            self.current_structure = old_structure;
            self.filename = old_filename;
            self.source = old_source;
        }
    }

    fn check_function_bodies(&mut self) {
        let work = std::mem::take(&mut self.functions_to_check);
        for item in work {
            let old_filename = std::mem::replace(&mut self.filename, item.filename.clone());
            let old_source = std::mem::replace(&mut self.source, item.source.clone());
            let old_namespace =
                std::mem::replace(&mut self.current_namespace, item.namespace.clone());
            let old_structure =
                std::mem::replace(&mut self.current_structure, item.structure.clone());
            let return_type = self
                .resolve_type(&item.function.return_type, &item.namespace, true)
                .unwrap_or(Type::Void);
            self.current_return = Some(return_type.clone());
            self.push_scope(format!("function {}", item.function.name));
            for parameter in &item.function.parameters {
                let Some(ty) = self.resolve_type(&parameter.ty, &item.namespace, false) else {
                    continue;
                };
                if self.current_scope_contains(&parameter.name) {
                    self.error(
                        parameter.span,
                        format!("duplicate parameter `{}`", parameter.name),
                    );
                } else {
                    self.declare_local(VariableSymbol {
                        name: parameter.name.clone(),
                        ty,
                        is_constant: false,
                        initialized: true,
                        storage: VariableStorage::Parameter,
                        access: None,
                        span: parameter.span,
                    });
                }
            }
            let always_returns = item
                .function
                .body
                .as_ref()
                .is_some_and(|body| self.check_block(body, false));
            if return_type != Type::Void && !always_returns {
                self.error(
                    item.function.span,
                    format!(
                        "non-void function `{}` may finish without returning `{return_type}`",
                        item.function.name
                    ),
                );
            }
            self.pop_scope();
            self.current_return = None;
            self.current_namespace = old_namespace;
            self.current_structure = old_structure;
            self.filename = old_filename;
            self.source = old_source;
        }
    }

    fn check_block(&mut self, block: &Block, create_scope: bool) -> bool {
        if create_scope {
            self.push_scope("block".into());
        }
        let mut returns = false;
        for statement in &block.statements {
            let statement_returns = self.check_statement(statement);
            if !returns {
                returns = statement_returns;
            }
        }
        if create_scope {
            self.pop_scope();
        }
        returns
    }

    fn check_statement(&mut self, statement: &Statement) -> bool {
        match &statement.kind {
            StatementKind::Block(block) => self.check_block(block, true),
            StatementKind::Variable(variable) => {
                let Some(ty) =
                    self.resolve_type(&variable.ty, &self.current_namespace.clone(), false)
                else {
                    return false;
                };
                if let Some(initializer) = &variable.initializer {
                    if let Some(actual) = self.check_expression(initializer, false) {
                        if self
                            .expression_conversion_cost(initializer, &actual.ty, &ty)
                            .is_none()
                        {
                            self.error(
                                initializer.span,
                                format!("cannot initialize `{}` with `{}`", ty, actual.ty),
                            );
                        }
                    }
                }
                let initialized = variable.initializer.is_some() || is_default_initialized(&ty);
                if variable.is_constant && variable.initializer.is_none() {
                    self.error(
                        variable.span,
                        format!("constant `{}` requires an initializer", variable.name),
                    );
                }
                if self.current_scope_contains(&variable.name) {
                    self.error(
                        variable.span,
                        format!("duplicate variable `{}` in this scope", variable.name),
                    );
                } else {
                    self.declare_local(VariableSymbol {
                        name: variable.name.clone(),
                        ty,
                        is_constant: variable.is_constant,
                        initialized,
                        storage: VariableStorage::Local,
                        access: None,
                        span: variable.span,
                    });
                }
                false
            }
            StatementKind::Expression(expression) => {
                self.check_expression(expression, false);
                false
            }
            StatementKind::Empty => false,
            StatementKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                if let Some(info) = self.check_expression(condition, false) {
                    self.require_bool(condition.span, &info.ty, "front condition");
                }
                let before = self.scopes.clone();
                let then_returns = self.check_scoped_statement(then_branch);
                let after_then = self.scopes.clone();
                self.scopes = before.clone();
                let else_returns = if let Some(branch) = else_branch {
                    self.check_scoped_statement(branch)
                } else {
                    false
                };
                let after_else = self.scopes.clone();
                self.merge_branch_initialization(
                    &before,
                    &after_then,
                    then_returns,
                    &after_else,
                    else_returns,
                    else_branch.is_some(),
                );
                else_branch.is_some() && then_returns && else_returns
            }
            StatementKind::While { condition, body } => {
                if let Some(info) = self.check_expression(condition, false) {
                    self.require_bool(condition.span, &info.ty, "hold condition");
                }
                let before = self.scopes.clone();
                self.loop_depth += 1;
                self.check_scoped_statement(body);
                self.loop_depth -= 1;
                self.scopes = before;
                false
            }
            StatementKind::For {
                initializer,
                condition,
                update,
                body,
            } => {
                self.push_scope("march loop".into());
                match initializer {
                    Some(ForInitializer::Variable(variable)) => {
                        self.check_statement(&Statement {
                            kind: StatementKind::Variable(variable.clone()),
                            span: variable.span,
                        });
                    }
                    Some(ForInitializer::Expression(expression)) => {
                        self.check_expression(expression, false);
                    }
                    None => {}
                }
                if let Some(condition) = condition {
                    if let Some(info) = self.check_expression(condition, false) {
                        self.require_bool(condition.span, &info.ty, "march condition");
                    }
                }
                let before_body = self.scopes.clone();
                self.loop_depth += 1;
                self.check_scoped_statement(body);
                if let Some(update) = update {
                    self.check_expression(update, false);
                }
                self.loop_depth -= 1;
                self.scopes = before_body;
                self.pop_scope();
                false
            }
            StatementKind::Return(value) => {
                let expected = self.current_return.clone().unwrap_or(Type::Void);
                match (expected, value) {
                    (Type::Void, Some(expression)) => {
                        self.check_expression(expression, false);
                        self.error(expression.span, "void function cannot return a value");
                    }
                    (Type::Void, None) => {}
                    (expected, None) => self.error(
                        statement.span,
                        format!("return requires a value of type `{expected}`"),
                    ),
                    (expected, Some(expression)) => {
                        if let Some(actual) = self.check_expression(expression, false) {
                            if self
                                .expression_conversion_cost(expression, &actual.ty, &expected)
                                .is_none()
                            {
                                self.error(
                                    expression.span,
                                    format!(
                                        "cannot return `{}` from function returning `{expected}`",
                                        actual.ty
                                    ),
                                );
                            }
                        }
                    }
                }
                true
            }
            StatementKind::Break => {
                if self.loop_depth == 0 {
                    self.error(statement.span, "`rally` is only valid inside a loop");
                }
                false
            }
            StatementKind::Continue => {
                if self.loop_depth == 0 {
                    self.error(statement.span, "`advance` is only valid inside a loop");
                }
                false
            }
            StatementKind::Unsafe(block) => {
                self.unsafe_depth += 1;
                let returns = self.check_block(block, true);
                self.unsafe_depth -= 1;
                returns
            }
        }
    }

    fn check_scoped_statement(&mut self, statement: &Statement) -> bool {
        if matches!(statement.kind, StatementKind::Block(_)) {
            self.check_statement(statement)
        } else {
            self.push_scope("controlled statement".into());
            let returns = self.check_statement(statement);
            self.pop_scope();
            returns
        }
    }

    fn require_bool(&mut self, span: Span, ty: &Type, context: &str) {
        if *ty != Type::Bool {
            self.error(
                span,
                format!("{context} must have type `bool`, found `{ty}`"),
            );
        }
    }

    fn require_unsafe(&mut self, span: Span, operation: &str) {
        if self.unsafe_depth == 0 {
            self.error(span, format!("{operation} requires an `unsafe` block"));
        }
    }

    fn push_scope(&mut self, owner: String) {
        self.scopes.push(Scope {
            owner,
            symbols: HashMap::new(),
        });
    }

    fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            self.symbols.local_scopes.push(ScopeSymbols {
                owner: scope.owner,
                symbols: scope.symbols,
            });
        }
    }

    fn current_scope_contains(&self, name: &str) -> bool {
        self.scopes
            .last()
            .is_some_and(|scope| scope.symbols.contains_key(name))
    }

    fn declare_local(&mut self, symbol: VariableSymbol) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.symbols.insert(symbol.name.clone(), symbol);
        }
    }

    fn lookup_variable(&self, name: &str) -> Option<VariableSymbol> {
        if !name.contains("::") {
            for scope in self.scopes.iter().rev() {
                if let Some(symbol) = scope.symbols.get(name) {
                    return Some(symbol.clone());
                }
            }
            if let Some(structure) = &self.current_structure {
                if let Some(field) = self
                    .symbols
                    .structures
                    .get(structure)
                    .and_then(|s| s.fields.get(name))
                {
                    return Some(field.clone());
                }
            }
        }
        let full = self.resolve_name(name, &self.current_namespace);
        self.symbols.globals.get(&full).cloned()
    }

    fn merge_branch_initialization(
        &mut self,
        before: &[Scope],
        then_scopes: &[Scope],
        then_returns: bool,
        else_scopes: &[Scope],
        else_returns: bool,
        has_else: bool,
    ) {
        self.scopes = before.to_vec();
        for (scope_index, scope) in self.scopes.iter_mut().enumerate() {
            for (name, variable) in &mut scope.symbols {
                let initial = variable.initialized;
                let then_init = then_scopes
                    .get(scope_index)
                    .and_then(|s| s.symbols.get(name))
                    .map_or(initial, |v| v.initialized);
                let else_init = if has_else {
                    else_scopes
                        .get(scope_index)
                        .and_then(|s| s.symbols.get(name))
                        .map_or(initial, |v| v.initialized)
                } else {
                    initial
                };
                variable.initialized = match (then_returns, else_returns, has_else) {
                    (true, false, true) => else_init,
                    (false, true, true) => then_init,
                    _ => then_init && else_init,
                };
            }
        }
    }

    fn check_expression(&mut self, expression: &Expression, want_place: bool) -> Option<ExprInfo> {
        let info = match &expression.kind {
            ExpressionKind::Literal(literal) => self.literal_type(literal, expression.span),
            ExpressionKind::Identifier(name) => {
                self.check_identifier(name, expression.span, want_place)
            }
            ExpressionKind::This => match &self.current_structure {
                Some(name) => Some(ExprInfo {
                    ty: Type::Structure(name.clone()),
                    lvalue: true,
                    mutable: true,
                }),
                None => {
                    self.error(
                        expression.span,
                        "`this` is only available in a formation method",
                    );
                    None
                }
            },
            ExpressionKind::Unary {
                operator,
                operand,
                is_postfix,
            } => self.check_unary(*operator, operand, *is_postfix, expression.span, want_place),
            ExpressionKind::Binary {
                operator,
                left,
                right,
            } => {
                let left_info = self.check_expression(left, false);
                let right_info = self.check_expression(right, false);
                self.binary_result(
                    *operator,
                    left_info.as_ref().map(|v| &v.ty),
                    right_info.as_ref().map(|v| &v.ty),
                    expression.span,
                )
                .map(|ty| ExprInfo {
                    ty,
                    lvalue: false,
                    mutable: false,
                })
            }
            ExpressionKind::Assignment {
                operator,
                target,
                value,
            } => self.check_assignment(*operator, target, value, expression.span),
            ExpressionKind::Conditional {
                condition,
                then_value,
                else_value,
            } => {
                let condition_info = self.check_expression(condition, false);
                if let Some(info) = condition_info {
                    self.require_bool(condition.span, &info.ty, "conditional expression condition");
                }
                let then_info = self.check_expression(then_value, false);
                let else_info = self.check_expression(else_value, false);
                match (then_info, else_info) {
                    (Some(left), Some(right)) => {
                        self.common_type(&left.ty, &right.ty).map(|ty| ExprInfo {
                            ty,
                            lvalue: false,
                            mutable: false,
                        })
                    }
                    _ => None,
                }
            }
            ExpressionKind::Call { callee, arguments } => {
                self.check_call(callee, arguments, expression.span)
            }
            ExpressionKind::MemberAccess { object, member } => {
                self.check_member(object, member, expression.span, want_place)
            }
            ExpressionKind::Index { object, index } => {
                self.check_index(object, index, expression.span, want_place)
            }
        };
        if let Some(info) = &info {
            self.expression_types
                .insert(expression.span, info.ty.clone());
            self.expression_types_by_source
                .entry(self.filename.clone())
                .or_default()
                .insert(expression.span, info.ty.clone());
        }
        info
    }

    fn literal_type(&mut self, literal: &Literal, span: Span) -> Option<ExprInfo> {
        let ty = match literal {
            Literal::Integer(value) => {
                let normalized = value.replace('_', "");
                let parsed = if let Some(hex) = normalized
                    .strip_prefix("0x")
                    .or_else(|| normalized.strip_prefix("0X"))
                {
                    i64::from_str_radix(hex, 16).ok()
                } else if let Some(binary) = normalized
                    .strip_prefix("0b")
                    .or_else(|| normalized.strip_prefix("0B"))
                {
                    i64::from_str_radix(binary, 2).ok()
                } else {
                    normalized.parse::<i64>().ok()
                };
                if parsed.is_none_or(|number| number > i32::MAX as i64 || number < i32::MIN as i64)
                {
                    self.error(
                        span,
                        format!("integer literal `{value}` is outside the range of `int`"),
                    );
                    return None;
                }
                Type::Int
            }
            Literal::Floating(value) => {
                let is_float = value.ends_with('f') || value.ends_with('F');
                let numeric = value.trim_end_matches(['f', 'F']);
                let parsed = numeric.parse::<f64>().ok();
                if parsed.is_none_or(|number| !number.is_finite()) {
                    self.error(
                        span,
                        format!("floating-point literal `{value}` is out of range"),
                    );
                    return None;
                }
                if is_float && parsed.is_some_and(|number| !(number as f32).is_finite()) {
                    self.error(
                        span,
                        format!("floating-point literal `{value}` is out of range for `float`"),
                    );
                    return None;
                }
                if is_float {
                    Type::Float
                } else {
                    Type::Double
                }
            }
            Literal::Boolean(_) => Type::Bool,
            Literal::String(_) => Type::String,
            Literal::Character(_) => Type::Char,
            Literal::NullPointer => Type::Null,
        };
        Some(ExprInfo {
            ty,
            lvalue: false,
            mutable: false,
        })
    }

    fn check_identifier(&mut self, name: &str, span: Span, want_place: bool) -> Option<ExprInfo> {
        if let Some(variable) = self.lookup_variable(name) {
            if !want_place && !variable.initialized && variable.storage == VariableStorage::Local {
                self.error(
                    span,
                    format!("variable `{name}` may be read before it is initialized"),
                );
            }
            return Some(ExprInfo {
                ty: variable.ty,
                lvalue: true,
                mutable: !variable.is_constant,
            });
        }
        if let Some(ty) = self.enum_variant_type(name) {
            return Some(ExprInfo {
                ty,
                lvalue: false,
                mutable: false,
            });
        }
        let full = self.resolve_name(name, &self.current_namespace);
        if self.symbols.functions.contains_key(&full) {
            self.error(span, format!("function `{name}` cannot be used as a value"));
        } else {
            self.error(span, format!("undefined variable `{name}`"));
        }
        None
    }

    fn enum_variant_type(&self, name: &str) -> Option<Type> {
        let (type_name, variant) = name.rsplit_once("::")?;
        let full = self.resolve_name(type_name, &self.current_namespace);
        let enumeration = self.symbols.enums.get(&full)?;
        enumeration
            .variants
            .contains_key(variant)
            .then(|| Type::Enum(full))
    }

    fn check_unary(
        &mut self,
        operator: UnaryOperator,
        operand: &Expression,
        postfix: bool,
        span: Span,
        want_place: bool,
    ) -> Option<ExprInfo> {
        use UnaryOperator as U;
        match operator {
            U::AddressOf => {
                let value = self.check_expression(operand, true)?;
                if !value.lvalue {
                    self.error(operand.span, "address-of requires an lvalue");
                    return None;
                }
                if !value.mutable {
                    self.error(operand.span, "cannot take a mutable pointer to a constant");
                    return None;
                }
                Some(ExprInfo {
                    ty: Type::Pointer(Box::new(value.ty)),
                    lvalue: false,
                    mutable: false,
                })
            }
            U::Dereference => {
                self.require_unsafe(span, "raw pointer dereference");
                let value = self.check_expression(operand, false)?;
                let Type::Pointer(pointee) = value.ty else {
                    self.error(
                        operand.span,
                        format!("cannot dereference non-pointer type `{}`", value.ty),
                    );
                    return None;
                };
                if pointee.as_ref() == &Type::Void {
                    self.error(operand.span, "cannot dereference `void*`");
                    return None;
                }
                Some(ExprInfo {
                    ty: *pointee,
                    lvalue: true,
                    mutable: true,
                })
            }
            U::LogicalNot => {
                let value = self.check_expression(operand, false)?;
                if value.ty != Type::Bool {
                    self.error(
                        operand.span,
                        format!("operator `!` requires `bool`, found `{}`", value.ty),
                    );
                    return None;
                }
                Some(ExprInfo {
                    ty: Type::Bool,
                    lvalue: false,
                    mutable: false,
                })
            }
            U::BitwiseNot => {
                let value = self.check_expression(operand, false)?;
                if !value.ty.is_integer() {
                    self.error(
                        operand.span,
                        format!("operator `~` requires an integer, found `{}`", value.ty),
                    );
                    return None;
                }
                Some(ExprInfo {
                    ty: value.ty,
                    lvalue: false,
                    mutable: false,
                })
            }
            U::Positive | U::Negate => {
                if operator == U::Negate && is_min_i32_magnitude(operand) {
                    return Some(ExprInfo {
                        ty: Type::Int,
                        lvalue: false,
                        mutable: false,
                    });
                }
                let value = self.check_expression(operand, false)?;
                if !value.ty.is_numeric() {
                    self.error(
                        operand.span,
                        format!(
                            "unary operator requires a numeric operand, found `{}`",
                            value.ty
                        ),
                    );
                    return None;
                }
                Some(ExprInfo {
                    ty: value.ty,
                    lvalue: false,
                    mutable: false,
                })
            }
            U::Increment | U::Decrement => {
                let place = self.check_expression(operand, true)?;
                if !place.lvalue {
                    self.error(operand.span, "increment and decrement require an lvalue");
                    return None;
                }
                // The operation reads the old value, so detect uninitialized locals too.
                self.check_expression(operand, false);
                if !place.mutable {
                    self.error(operand.span, "cannot modify a constant");
                    return None;
                }
                let pointer = matches!(&place.ty, Type::Pointer(_));
                if pointer {
                    self.require_unsafe(span, "pointer arithmetic");
                    if matches!(&place.ty, Type::Pointer(inner) if **inner == Type::Void) {
                        self.error(operand.span, "cannot increment or decrement `void*`");
                        return None;
                    }
                }
                if !place.ty.is_numeric() && !pointer {
                    self.error(
                        operand.span,
                        format!(
                            "increment and decrement require a numeric or object-pointer type, found `{}`",
                            place.ty
                        ),
                    );
                    return None;
                }
                Some(ExprInfo {
                    ty: place.ty,
                    lvalue: !postfix && want_place,
                    mutable: false,
                })
            }
        }
    }

    fn check_assignment(
        &mut self,
        operator: AssignmentOperator,
        target: &Expression,
        value: &Expression,
        span: Span,
    ) -> Option<ExprInfo> {
        let target_info = self.check_expression(target, true)?;
        if !target_info.lvalue {
            self.error(target.span, "assignment target is not an lvalue");
            return None;
        }
        if !target_info.mutable {
            self.error(target.span, "cannot assign to a constant");
            return None;
        }
        if operator != AssignmentOperator::Assign {
            self.check_expression(target, false);
        }
        let value_info = self.check_expression(value, false)?;
        if operator == AssignmentOperator::Assign {
            if self
                .expression_conversion_cost(value, &value_info.ty, &target_info.ty)
                .is_none()
            {
                self.error(
                    value.span,
                    format!("cannot assign `{}` to `{}`", value_info.ty, target_info.ty),
                );
                return None;
            }
        } else {
            let binary = assignment_to_binary(operator);
            let result =
                self.binary_result(binary, Some(&target_info.ty), Some(&value_info.ty), span)?;
            if result.conversion_cost_to(&target_info.ty).is_none() {
                self.error(
                    span,
                    format!(
                        "compound assignment result `{result}` cannot be stored in `{}`",
                        target_info.ty
                    ),
                );
                return None;
            }
        }
        self.mark_initialized(target);
        Some(ExprInfo {
            ty: target_info.ty,
            lvalue: false,
            mutable: false,
        })
    }

    fn binary_result(
        &mut self,
        operator: BinaryOperator,
        left: Option<&Type>,
        right: Option<&Type>,
        span: Span,
    ) -> Option<Type> {
        use BinaryOperator as B;
        let (Some(left), Some(right)) = (left, right) else {
            return None;
        };
        let result = match operator {
            B::Comma => return Some(right.clone()),
            B::LogicalAnd | B::LogicalOr if *left == Type::Bool && *right == Type::Bool => {
                Type::Bool
            }
            B::LogicalAnd | B::LogicalOr => {
                self.error(
                    span,
                    format!("logical operators require `bool`, found `{left}` and `{right}`"),
                );
                return None;
            }
            B::Add if *left == Type::String && *right == Type::String => Type::String,
            B::Subtract
                if matches!((left, right), (Type::Pointer(left), Type::Pointer(right))
                    if left == right && left.as_ref() != &Type::Void) =>
            {
                self.require_unsafe(span, "pointer subtraction");
                Type::I64
            }
            B::Add | B::Subtract
                if (matches!(left, Type::Pointer(inner) if inner.as_ref() != &Type::Void)
                    && right.is_integer())
                    || (operator == B::Add
                        && matches!(right, Type::Pointer(inner) if inner.as_ref() != &Type::Void)
                        && left.is_integer()) =>
            {
                self.require_unsafe(span, "pointer arithmetic");
                if matches!(left, Type::Pointer(_)) {
                    left.clone()
                } else {
                    right.clone()
                }
            }
            B::Add | B::Subtract | B::Multiply | B::Divide => {
                match self.common_numeric(left, right) {
                    Some(ty) => ty,
                    None => {
                        self.error(span, format!("arithmetic operator requires compatible numeric operands, found `{left}` and `{right}`"));
                        return None;
                    }
                }
            }
            B::Remainder | B::BitwiseAnd | B::BitwiseOr | B::BitwiseXor => {
                if !left.is_integer() || !right.is_integer() {
                    self.error(span, format!("integer operator requires integer operands, found `{left}` and `{right}`"));
                    return None;
                }
                match self.common_numeric(left, right) {
                    Some(ty) => ty,
                    None => {
                        self.error(
                            span,
                            format!(
                                "integer operands `{left}` and `{right}` have no safe common type"
                            ),
                        );
                        return None;
                    }
                }
            }
            B::Equal | B::NotEqual => {
                if left.is_numeric()
                    && right.is_numeric()
                    && self.common_numeric(left, right).is_some()
                {
                    Type::Bool
                } else if (*left == Type::Null && matches!(right, Type::Pointer(_)))
                    || (*right == Type::Null && matches!(left, Type::Pointer(_)))
                    || (*left == Type::Null && *right == Type::Null)
                    || (matches!(left, Type::Pointer(_))
                        && matches!(right, Type::Pointer(_))
                        && (left.conversion_cost_to(right).is_some()
                            || right.conversion_cost_to(left).is_some()))
                {
                    Type::Bool
                } else if left == right
                    && matches!(
                        left,
                        Type::Bool | Type::Char | Type::String | Type::Enum(_) | Type::Pointer(_)
                    )
                {
                    Type::Bool
                } else {
                    self.error(
                        span,
                        format!("cannot compare `{left}` and `{right}` for equality"),
                    );
                    return None;
                }
            }
            B::Less | B::LessEqual | B::Greater | B::GreaterEqual => {
                if matches!(left, Type::Pointer(_))
                    && matches!(right, Type::Pointer(_))
                    && (left.conversion_cost_to(right).is_some()
                        || right.conversion_cost_to(left).is_some())
                {
                    self.require_unsafe(span, "relational pointer comparison");
                } else if !left.is_numeric()
                    || !right.is_numeric()
                    || self.common_numeric(left, right).is_none()
                {
                    self.error(span, format!("relational operators require compatible numeric operands, found `{left}` and `{right}`"));
                    return None;
                }
                Type::Bool
            }
        };
        Some(result)
    }

    fn common_numeric(&self, left: &Type, right: &Type) -> Option<Type> {
        if left.conversion_cost_to(right).is_some() {
            return Some(right.clone());
        }
        if right.conversion_cost_to(left).is_some() {
            return Some(left.clone());
        }
        None
    }

    fn common_type(&self, left: &Type, right: &Type) -> Option<Type> {
        if left == right {
            return Some(left.clone());
        }
        if left.conversion_cost_to(right).is_some() {
            return Some(right.clone());
        }
        if right.conversion_cost_to(left).is_some() {
            return Some(left.clone());
        }
        None
    }

    fn expression_conversion_cost(
        &self,
        expression: &Expression,
        source: &Type,
        target: &Type,
    ) -> Option<u16> {
        if let Some(cost) = source.conversion_cost_to(target) {
            return Some(cost);
        }
        if !source.is_integer() {
            return None;
        }
        let value = integer_constant_signed(expression)?;
        integer_value_fits(value, target).then_some(32)
    }

    fn check_member(
        &mut self,
        object: &Expression,
        member: &str,
        span: Span,
        _want_place: bool,
    ) -> Option<ExprInfo> {
        let object_info = self.check_expression(object, false)?;
        let structure_name = match &object_info.ty {
            Type::Structure(name) => name.clone(),
            Type::Pointer(inner) => {
                self.require_unsafe(span, "raw pointer member access");
                match inner.as_ref() {
                    Type::Structure(name) => name.clone(),
                    _ => {
                        self.error(
                            object.span,
                            format!(
                                "member access requires a formation, found `{}`",
                                object_info.ty
                            ),
                        );
                        return None;
                    }
                }
            }
            _ => {
                self.error(
                    object.span,
                    format!(
                        "member access requires a formation, found `{}`",
                        object_info.ty
                    ),
                );
                return None;
            }
        };
        let Some(structure) = self.symbols.structures.get(&structure_name) else {
            self.error(
                object.span,
                format!("unknown formation type `{structure_name}`"),
            );
            return None;
        };
        if let Some(field) = structure.fields.get(member) {
            if field.access == Some(AccessModifier::Conceal)
                && self.current_structure.as_deref() != Some(&structure_name)
            {
                self.error(
                    span,
                    format!("member `{member}` of `{structure_name}` is concealed"),
                );
                return None;
            }
            let mutable_object = object_info.mutable || matches!(object_info.ty, Type::Pointer(_));
            return Some(ExprInfo {
                ty: field.ty.clone(),
                lvalue: object_info.lvalue,
                mutable: mutable_object && !field.is_constant,
            });
        }
        if structure.methods.contains_key(member) {
            let inside = self.current_structure.as_deref() == Some(&structure_name);
            let exposed = structure.methods.get(member).is_some_and(|methods| {
                methods
                    .iter()
                    .any(|method| method.access == Some(AccessModifier::Expose))
            });
            if !inside && !exposed {
                self.error(
                    span,
                    format!("method `{member}` of `{structure_name}` is concealed"),
                );
            } else {
                self.error(span, format!("method `{member}` must be called"));
            }
        } else {
            self.error(
                span,
                format!("formation `{structure_name}` has no member `{member}`"),
            );
        }
        None
    }

    fn check_index(
        &mut self,
        object: &Expression,
        index: &Expression,
        span: Span,
        want_place: bool,
    ) -> Option<ExprInfo> {
        let object_info = self.check_expression(object, want_place)?;
        let index_info = self.check_expression(index, false)?;
        if !index_info.ty.is_integer() {
            self.error(
                index.span,
                format!("array index must be an integer, found `{}`", index_info.ty),
            );
            return None;
        }
        let is_raw_pointer = matches!(object_info.ty, Type::Pointer(_))
            || matches!(object_info.ty, Type::Array(_, None));
        if is_raw_pointer {
            self.require_unsafe(span, "raw pointer indexing");
            self.check_expression(object, false);
        }
        let element = match &object_info.ty {
            Type::Array(element, size) => {
                if let (Some(size), Some(index_value)) = (*size, integer_constant_signed(index)) {
                    if index_value < 0 || index_value >= size as i128 {
                        self.error(index.span, format!("array index {index_value} is out of bounds for array of size {size}"));
                        return None;
                    }
                }
                element.as_ref().clone()
            }
            Type::Pointer(element) if **element != Type::Void => element.as_ref().clone(),
            Type::Pointer(_) => {
                self.error(
                    span,
                    "cannot index `void*`; convert it to an object pointer first",
                );
                return None;
            }
            other => {
                self.error(span, format!("cannot index value of type `{other}`"));
                return None;
            }
        };
        Some(ExprInfo {
            ty: element,
            lvalue: true,
            mutable: object_info.mutable || is_raw_pointer,
        })
    }

    fn check_call(
        &mut self,
        callee: &Expression,
        arguments: &[Expression],
        span: Span,
    ) -> Option<ExprInfo> {
        if let ExpressionKind::Identifier(name) = &callee.kind {
            if name == "claim" {
                if self.lookup_variable(name).is_some() {
                    self.error(callee.span, "variable `claim` is not callable");
                    return None;
                }
                if arguments.len() != 1 {
                    self.error(
                        span,
                        format!(
                            "`claim` expects one size argument, found {}",
                            arguments.len()
                        ),
                    );
                    return None;
                }
                let size = self.check_expression(&arguments[0], false)?;
                if !size.ty.is_integer() {
                    self.error(
                        arguments[0].span,
                        format!("`claim` size must be an integer, found `{}`", size.ty),
                    );
                    return None;
                }
                return Some(ExprInfo {
                    ty: Type::Pointer(Box::new(Type::Void)),
                    lvalue: false,
                    mutable: false,
                });
            }
            if name == "release" {
                if self.lookup_variable(name).is_some() {
                    self.error(callee.span, "variable `release` is not callable");
                    return None;
                }
                if arguments.len() != 1 {
                    self.error(
                        span,
                        format!(
                            "`release` expects one pointer argument, found {}",
                            arguments.len()
                        ),
                    );
                    return None;
                }
                let pointer = self.check_expression(&arguments[0], false)?;
                if !matches!(&pointer.ty, Type::Pointer(_) | Type::Null) {
                    self.error(
                        arguments[0].span,
                        format!(
                            "`release` requires a pointer or `nullptr`, found `{}`",
                            pointer.ty
                        ),
                    );
                    return None;
                }
                return Some(ExprInfo {
                    ty: Type::Void,
                    lvalue: false,
                    mutable: false,
                });
            }
            let console_imported = self
                .symbols
                .imported_modules
                .contains_key(&ImportPath::Module(vec!["wagner".into(), "console".into()]));
            if name == "receive" && console_imported {
                if self.lookup_variable(name).is_some() {
                    self.error(callee.span, "variable `receive` is not callable");
                    return None;
                }
                if arguments.len() != 1 {
                    self.error(
                        span,
                        format!(
                            "`receive` expects one mutable argument, found {}",
                            arguments.len()
                        ),
                    );
                    return None;
                }
                let target = &arguments[0];
                let target_info = self.check_expression(target, true)?;
                if !target_info.lvalue || !target_info.mutable {
                    self.error(target.span, "`receive` requires a mutable lvalue");
                    return None;
                }
                if !matches!(
                    target_info.ty,
                    Type::String
                        | Type::Bool
                        | Type::Char
                        | Type::Byte
                        | Type::Int
                        | Type::I8
                        | Type::I16
                        | Type::I32
                        | Type::I64
                        | Type::U8
                        | Type::U16
                        | Type::U32
                        | Type::U64
                        | Type::Usize
                        | Type::Float
                        | Type::Double
                ) {
                    self.error(
                        target.span,
                        format!("`receive` cannot read a value of type `{}`", target_info.ty),
                    );
                    return None;
                }
                self.mark_initialized(target);
                return Some(ExprInfo {
                    ty: Type::Void,
                    lvalue: false,
                    mutable: false,
                });
            }
        }

        let mut argument_types = Vec::with_capacity(arguments.len());
        let mut valid = true;
        for argument in arguments {
            if let Some(info) = self.check_expression(argument, false) {
                argument_types.push(info.ty);
            } else {
                valid = false;
                argument_types.push(Type::Void);
            }
        }
        if !valid {
            return None;
        }

        match &callee.kind {
            ExpressionKind::Identifier(name) => {
                if self.lookup_variable(name).is_some() {
                    self.error(callee.span, format!("variable `{name}` is not callable"));
                    return None;
                }
                let console_imported = self
                    .symbols
                    .imported_modules
                    .contains_key(&ImportPath::Module(vec!["wagner".into(), "console".into()]));
                if name == "broadcast" && console_imported {
                    if let Some(return_type) = self
                        .symbols
                        .functions
                        .get("broadcast")
                        .and_then(|list| list.first())
                        .map(|function| function.return_type.clone())
                    {
                        for (argument, ty) in arguments.iter().zip(&argument_types) {
                            if !is_broadcastable(ty) {
                                self.error(
                                    argument.span,
                                    format!("`broadcast` cannot display `{ty}`"),
                                );
                            }
                        }
                        return Some(ExprInfo {
                            ty: return_type,
                            lvalue: false,
                            mutable: false,
                        });
                    }
                }

                if let Some(structure) = &self.current_structure {
                    if let Some(candidates) = self
                        .symbols
                        .structures
                        .get(structure)
                        .and_then(|s| s.methods.get(name))
                        .cloned()
                    {
                        if let Some(function) = self.select_overload(
                            name,
                            &candidates,
                            &argument_types,
                            arguments,
                            span,
                            false,
                        ) {
                            self.record_resolved_call(span, &function);
                            return Some(ExprInfo {
                                ty: function.return_type,
                                lvalue: false,
                                mutable: false,
                            });
                        }
                        return None;
                    }
                }

                let full = self.resolve_name(name, &self.current_namespace);
                if let Some(candidates) = self.symbols.functions.get(&full).cloned() {
                    let function = self.select_overload(
                        name,
                        &candidates,
                        &argument_types,
                        arguments,
                        span,
                        false,
                    )?;
                    self.record_resolved_call(span, &function);
                    return Some(ExprInfo {
                        ty: function.return_type,
                        lvalue: false,
                        mutable: false,
                    });
                }
                if let Some(Type::Structure(structure)) = self.resolve_type_name(name) {
                    if argument_types.is_empty() {
                        return Some(ExprInfo {
                            ty: Type::Structure(structure),
                            lvalue: false,
                            mutable: false,
                        });
                    }
                    self.error(
                        span,
                        format!("formation `{name}` has no constructor accepting arguments"),
                    );
                    return None;
                }
                self.error(callee.span, format!("undefined function `{name}`"));
                None
            }
            ExpressionKind::MemberAccess { object, member } => {
                let object_info = self.check_expression(object, false)?;
                let structure_name = match &object_info.ty {
                    Type::Structure(name) => name.clone(),
                    Type::Pointer(pointee) => match pointee.as_ref() {
                        Type::Structure(name) => name.clone(),
                        _ => {
                            self.error(
                                object.span,
                                format!(
                                    "method call requires a formation, found `{}`",
                                    object_info.ty
                                ),
                            );
                            return None;
                        }
                    },
                    _ => {
                        self.error(
                            object.span,
                            format!(
                                "method call requires a formation, found `{}`",
                                object_info.ty
                            ),
                        );
                        return None;
                    }
                };
                let Some(candidates) = self
                    .symbols
                    .structures
                    .get(&structure_name)
                    .and_then(|s| s.methods.get(member))
                    .cloned()
                else {
                    self.error(
                        callee.span,
                        format!("formation `{structure_name}` has no method `{member}`"),
                    );
                    return None;
                };
                let inside = self.current_structure.as_deref() == Some(&structure_name);
                if matches!(object_info.ty, Type::Structure(_))
                    && object_info.lvalue
                    && !object_info.mutable
                {
                    self.error(
                        object.span,
                        "cannot call a method on a constant formation value",
                    );
                    return None;
                }
                let function = self.select_overload(
                    member,
                    &candidates,
                    &argument_types,
                    arguments,
                    span,
                    !inside,
                )?;
                self.record_resolved_call(span, &function);
                Some(ExprInfo {
                    ty: function.return_type,
                    lvalue: false,
                    mutable: false,
                })
            }
            _ => {
                self.check_expression(callee, false);
                self.error(callee.span, "called expression is not a function");
                None
            }
        }
    }

    fn record_resolved_call(&mut self, span: Span, function: &FunctionSymbol) {
        self.resolved_calls_by_source
            .entry(self.filename.clone())
            .or_default()
            .insert(span, function.clone());
    }

    fn select_overload(
        &mut self,
        name: &str,
        candidates: &[FunctionSymbol],
        arguments: &[Type],
        argument_nodes: &[Expression],
        call_span: Span,
        exposed_only: bool,
    ) -> Option<FunctionSymbol> {
        let visible: Vec<_> = candidates
            .iter()
            .filter(|candidate| !exposed_only || candidate.access == Some(AccessModifier::Expose))
            .collect();
        if visible.is_empty() && !candidates.is_empty() {
            self.error(call_span, format!("method `{name}` is concealed"));
            return None;
        }
        let mut ranked: Vec<(u32, FunctionSymbol)> = Vec::new();
        for candidate in &visible {
            if candidate.variadic {
                if arguments.iter().all(is_broadcastable) {
                    ranked.push((100, (*candidate).clone()));
                }
                continue;
            }
            if candidate.parameter_types.len() != arguments.len() {
                continue;
            }
            let mut score = 0u32;
            let mut matches = true;
            for ((actual, expected), expression) in arguments
                .iter()
                .zip(&candidate.parameter_types)
                .zip(argument_nodes)
            {
                if let Some(cost) = self.expression_conversion_cost(expression, actual, expected) {
                    score += u32::from(cost);
                } else {
                    matches = false;
                    break;
                }
            }
            if !matches {
                continue;
            }
            ranked.push((score, (*candidate).clone()));
        }
        ranked.sort_by_key(|(cost, _)| *cost);
        if let Some((best_cost, best)) = ranked.first() {
            if ranked.get(1).is_some_and(|(cost, _)| cost == best_cost) {
                self.error(
                    call_span,
                    format!("call to `{name}` is ambiguous between matching overloads"),
                );
                return None;
            }
            return Some(best.clone());
        }

        let same_arity: Vec<_> = visible
            .iter()
            .filter(|candidate| {
                !candidate.variadic && candidate.parameter_types.len() == arguments.len()
            })
            .collect();
        if let Some(candidate) = same_arity.first() {
            if let Some((index, ((actual, expected), _expression))) = arguments
                .iter()
                .zip(&candidate.parameter_types)
                .zip(argument_nodes)
                .enumerate()
                .find(|(_, ((actual, expected), expression))| {
                    self.expression_conversion_cost(expression, actual, expected)
                        .is_none()
                })
            {
                let location = argument_nodes
                    .get(index)
                    .map_or(call_span, |node| node.span);
                self.error(
                    location,
                    format!(
                        "argument {} to `{name}` expects `{expected}`, found `{actual}`",
                        index + 1
                    ),
                );
                return None;
            }
        }
        if visible.iter().all(|candidate| {
            !candidate.variadic && candidate.parameter_types.len() != arguments.len()
        }) {
            let expected = visible
                .first()
                .map(|candidate| candidate.parameter_types.len())
                .unwrap_or(0);
            self.error(
                call_span,
                format!(
                    "function `{name}` expects {expected} argument(s), found {}",
                    arguments.len()
                ),
            );
        } else if !visible.is_empty() {
            let types = arguments
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            self.error(
                call_span,
                format!("no overload of `{name}` accepts ({types})"),
            );
        }
        None
    }

    fn resolve_type_name(&self, name: &str) -> Option<Type> {
        let full = self.resolve_name(name, &self.current_namespace);
        if self.symbols.structures.contains_key(&full) {
            Some(Type::Structure(full))
        } else if self.symbols.enums.contains_key(&full) {
            Some(Type::Enum(full))
        } else {
            None
        }
    }

    fn mark_initialized(&mut self, target: &Expression) {
        match &target.kind {
            ExpressionKind::Identifier(name) if !name.contains("::") => {
                for scope in self.scopes.iter_mut().rev() {
                    if let Some(variable) = scope.symbols.get_mut(name) {
                        variable.initialized = true;
                        return;
                    }
                }
                let full = self.resolve_name(name, &self.current_namespace);
                if let Some(variable) = self.symbols.globals.get_mut(&full) {
                    variable.initialized = true;
                }
            }
            ExpressionKind::MemberAccess { object, .. } | ExpressionKind::Index { object, .. } => {
                self.mark_initialized(object)
            }
            ExpressionKind::Unary {
                operator: UnaryOperator::Dereference,
                ..
            } => {}
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
struct ExprInfo {
    ty: Type,
    lvalue: bool,
    mutable: bool,
}

fn qualify(namespace: &[String], name: &str) -> String {
    if namespace.is_empty() {
        name.to_owned()
    } else {
        format!("{}::{name}", namespace.join("::"))
    }
}

fn empty_span() -> Span {
    let p = Position {
        offset: 0,
        line: 1,
        column: 1,
    };
    Span { start: p, end: p }
}

fn insert_overload(
    overloads: &mut HashMap<String, Vec<FunctionSymbol>>,
    span: Span,
    symbol: FunctionSymbol,
    errors: &mut Vec<SemanticError>,
    filename: &str,
    source: Option<&str>,
) {
    let list = overloads.entry(symbol.name.clone()).or_default();
    if let Some(existing) = list
        .iter_mut()
        .find(|old| old.parameter_types == symbol.parameter_types)
    {
        if existing.return_type != symbol.return_type {
            errors.push(SemanticError::new(
                filename,
                source,
                span,
                format!(
                    "conflicting return type for `{}`: previously `{}`, now `{}`",
                    symbol.signature(),
                    existing.return_type,
                    symbol.return_type
                ),
            ));
        } else if existing.defined && symbol.defined {
            errors.push(SemanticError::new(
                filename,
                source,
                span,
                format!(
                    "function `{}` is defined more than once",
                    symbol.signature()
                ),
            ));
        } else if symbol.defined {
            existing.defined = true;
            existing.span = symbol.span;
        }
    } else {
        list.push(symbol);
    }
}

fn assignment_to_binary(operator: AssignmentOperator) -> BinaryOperator {
    match operator {
        AssignmentOperator::Assign => BinaryOperator::Comma,
        AssignmentOperator::Add => BinaryOperator::Add,
        AssignmentOperator::Subtract => BinaryOperator::Subtract,
        AssignmentOperator::Multiply => BinaryOperator::Multiply,
        AssignmentOperator::Divide => BinaryOperator::Divide,
        AssignmentOperator::Remainder => BinaryOperator::Remainder,
        AssignmentOperator::BitwiseAnd => BinaryOperator::BitwiseAnd,
        AssignmentOperator::BitwiseOr => BinaryOperator::BitwiseOr,
        AssignmentOperator::BitwiseXor => BinaryOperator::BitwiseXor,
    }
}

fn is_default_initialized(ty: &Type) -> bool {
    match ty {
        Type::String | Type::Structure(_) | Type::Array(_, _) => true,
        _ => false,
    }
}

fn is_broadcastable(ty: &Type) -> bool {
    matches!(
        ty,
        Type::String
            | Type::Bool
            | Type::Char
            | Type::Byte
            | Type::Int
            | Type::I8
            | Type::I16
            | Type::I32
            | Type::I64
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::Usize
            | Type::Float
            | Type::Double
            | Type::Enum(_)
            | Type::Pointer(_)
    )
}

fn integer_constant(expression: &Expression) -> Option<u64> {
    let ExpressionKind::Literal(Literal::Integer(value)) = &expression.kind else {
        return None;
    };
    let normalized = value.replace('_', "");
    if let Some(hex) = normalized
        .strip_prefix("0x")
        .or_else(|| normalized.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).ok()
    } else if let Some(binary) = normalized
        .strip_prefix("0b")
        .or_else(|| normalized.strip_prefix("0B"))
    {
        u64::from_str_radix(binary, 2).ok()
    } else {
        normalized.parse().ok()
    }
}

fn integer_constant_signed(expression: &Expression) -> Option<i128> {
    match &expression.kind {
        ExpressionKind::Literal(Literal::Integer(value)) => {
            let normalized = value.replace('_', "");
            let parsed = if let Some(hex) = normalized
                .strip_prefix("0x")
                .or_else(|| normalized.strip_prefix("0X"))
            {
                u128::from_str_radix(hex, 16).ok()
            } else if let Some(binary) = normalized
                .strip_prefix("0b")
                .or_else(|| normalized.strip_prefix("0B"))
            {
                u128::from_str_radix(binary, 2).ok()
            } else {
                normalized.parse::<u128>().ok()
            }?;
            i128::try_from(parsed).ok()
        }
        ExpressionKind::Unary {
            operator: UnaryOperator::Negate,
            operand,
            ..
        } => integer_constant_signed(operand)?.checked_neg(),
        _ => None,
    }
}

fn integer_value_fits(value: i128, target: &Type) -> bool {
    if *target == Type::Char {
        return (0..=0x10_FFFF).contains(&value) && !(0xD800..=0xDFFF).contains(&value);
    }
    let Some(info) = target.integer_info() else {
        return false;
    };
    if info.signed {
        let max = (1i128 << (info.bits - 1)) - 1;
        let min = -(1i128 << (info.bits - 1));
        (min..=max).contains(&value)
    } else {
        value >= 0 && value <= (1i128 << info.bits) - 1
    }
}

fn is_min_i32_magnitude(expression: &Expression) -> bool {
    integer_constant(expression) == Some(2_147_483_648)
}

fn find_value_cycle(
    root: &str,
    structures: &HashMap<String, StructureSymbol>,
    visited: &mut HashSet<String>,
    stack: &mut Vec<String>,
) -> Option<(Span, Vec<String>)> {
    if stack.iter().any(|name| name == root) {
        return None;
    }
    if visited.contains(root) {
        return None;
    }
    stack.push(root.to_owned());
    let structure = structures.get(root)?;
    for field in structure.fields.values() {
        let Some(target) = inline_structure_type(&field.ty) else {
            continue;
        };
        if let Some(index) = stack.iter().position(|name| name == &target) {
            let mut cycle = stack[index..].to_vec();
            cycle.push(target);
            stack.pop();
            return Some((field.span, cycle));
        }
        if let Some(cycle) = find_value_cycle(&target, structures, visited, stack) {
            stack.pop();
            return Some(cycle);
        }
    }
    stack.pop();
    visited.insert(root.to_owned());
    None
}

fn inline_structure_type(ty: &Type) -> Option<String> {
    match ty {
        Type::Structure(name) => Some(name.clone()),
        Type::Array(element, _) => inline_structure_type(element),
        Type::Pointer(_) => None,
        _ => None,
    }
}
