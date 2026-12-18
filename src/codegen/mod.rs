//! LLVM IR generation from semantically validated Wagner++ programs.

use std::collections::HashMap;
use std::error::Error;
use std::fmt;

use crate::ast::{
    AccessModifier, AssignmentOperator, BinaryOperator, Block, Declaration, EnumDecl, Expression,
    ExpressionKind, ForInitializer, FormationDecl, FormationMember, FunctionDecl, ImportPath,
    Literal, NamespaceDecl, Program, Statement, StatementKind, TypeKind, TypeRef, UnaryOperator,
    VariableDecl,
};
use crate::compiler::ValidatedProgram;
use crate::lexer::token::Span;
use crate::semantic::{FunctionSymbol, SemanticModel, Type};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodegenError {
    pub message: String,
}

impl CodegenError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "wpp: code generation: {}", self.message)
    }
}

impl Error for CodegenError {}

#[derive(Debug, Clone)]
struct SourceUnit {
    filename: String,
    program: Program,
}

#[derive(Debug, Clone)]
struct FunctionDef {
    filename: String,
    namespace: Vec<String>,
    owner: Option<String>,
    function: FunctionDecl,
}

#[derive(Debug, Clone)]
struct GlobalDef {
    filename: String,
    namespace: Vec<String>,
    variable: VariableDecl,
}

#[derive(Debug, Clone)]
struct GlobalInfo {
    llvm_name: String,
    ty: Type,
}

#[derive(Debug, Clone)]
struct StructureInfo {
    filename: String,
    namespace: Vec<String>,
    declaration: FormationDecl,
    fields: Vec<(String, Type, bool, Option<Expression>)>,
}

#[derive(Debug, Clone)]
struct StringGlobal {
    name: String,
    value: String,
}

#[derive(Debug, Default)]
struct StringPool {
    entries: Vec<StringGlobal>,
    indices: HashMap<String, usize>,
}

impl StringPool {
    fn intern(&mut self, value: &str) -> String {
        if let Some(index) = self.indices.get(value) {
            return format!("@.wpp.str.{index}");
        }
        let index = self.entries.len();
        self.indices.insert(value.to_owned(), index);
        self.entries.push(StringGlobal {
            name: format!(".wpp.str.{index}"),
            value: value.to_owned(),
        });
        format!("@.wpp.str.{index}")
    }

    fn pointer(&mut self, value: &str) -> String {
        let name = self.intern(value);
        let length = value.as_bytes().len() + 1;
        format!("getelementptr inbounds ([{length} x i8], ptr {name}, i64 0, i64 0)")
    }

    fn render(&self) -> String {
        let mut output = String::new();
        for global in &self.entries {
            let bytes = global.value.as_bytes();
            output.push_str(&format!(
                "@{} = private unnamed_addr constant [{} x i8] c\"{}\\00\", align 1\n",
                global.name,
                bytes.len() + 1,
                llvm_bytes(bytes)
            ));
        }
        output
    }
}

/// Generate LLVM IR for a program which has passed semantic validation.
pub fn generate_ir(validated: &ValidatedProgram) -> Result<String, CodegenError> {
    let mut units = vec![SourceUnit {
        filename: validated.filename().to_owned(),
        program: validated.program().clone(),
    }];
    units.extend(validated.imported_units().iter().map(|unit| SourceUnit {
        filename: unit.filename().to_owned(),
        program: unit.program().clone(),
    }));
    Generator::new(validated.semantic(), units)?.generate()
}

struct Generator<'a> {
    semantic: &'a SemanticModel,
    units: Vec<SourceUnit>,
    structures: HashMap<String, StructureInfo>,
    enums: HashMap<String, (String, EnumDecl)>,
    globals: HashMap<String, GlobalInfo>,
    global_defs: Vec<GlobalDef>,
    functions: Vec<FunctionDef>,
    strings: StringPool,
}

impl<'a> Generator<'a> {
    fn new(semantic: &'a SemanticModel, units: Vec<SourceUnit>) -> Result<Self, CodegenError> {
        let mut generator = Self {
            semantic,
            units,
            structures: HashMap::new(),
            enums: HashMap::new(),
            globals: HashMap::new(),
            global_defs: Vec::new(),
            functions: Vec::new(),
            strings: StringPool::default(),
        };
        generator.collect_declarations()?;
        Ok(generator)
    }

    fn collect_declarations(&mut self) -> Result<(), CodegenError> {
        let units = self.units.clone();
        for unit in &units {
            self.collect_from(&unit.filename, &unit.program.declarations, &[])?;
        }
        Ok(())
    }

    fn collect_from(
        &mut self,
        filename: &str,
        declarations: &[Declaration],
        namespace: &[String],
    ) -> Result<(), CodegenError> {
        for declaration in declarations {
            match declaration {
                Declaration::Namespace(NamespaceDecl {
                    name, declarations, ..
                }) => {
                    let mut nested = namespace.to_vec();
                    nested.push(name.clone());
                    self.collect_from(filename, declarations, &nested)?;
                }
                Declaration::Formation(formation) => {
                    let full = qualify(namespace, &formation.name);
                    let mut fields = Vec::new();
                    let mut access = AccessModifier::Conceal;
                    for member in &formation.members {
                        match member {
                            FormationMember::AccessLabel(next, _) => access = *next,
                            FormationMember::Field(field) => {
                                let ty = resolve_type_ref(&field.ty, namespace, self.semantic)?;
                                fields.push((
                                    field.name.clone(),
                                    ty,
                                    access == AccessModifier::Expose,
                                    field.initializer.clone(),
                                ));
                            }
                            FormationMember::Method(method) => {
                                self.functions.push(FunctionDef {
                                    filename: filename.to_owned(),
                                    namespace: namespace.to_vec(),
                                    owner: Some(full.clone()),
                                    function: method.clone(),
                                });
                            }
                        }
                    }
                    self.structures.insert(
                        full,
                        StructureInfo {
                            filename: filename.to_owned(),
                            namespace: namespace.to_vec(),
                            declaration: formation.clone(),
                            fields,
                        },
                    );
                }
                Declaration::Enum(enumeration) => {
                    let full = qualify(namespace, &enumeration.name);
                    self.enums
                        .insert(full, (filename.to_owned(), enumeration.clone()));
                }
                Declaration::Function(function) => self.functions.push(FunctionDef {
                    filename: filename.to_owned(),
                    namespace: namespace.to_vec(),
                    owner: None,
                    function: function.clone(),
                }),
                Declaration::Variable(variable) => {
                    let full = qualify(namespace, &variable.name);
                    let ty = resolve_type_ref(&variable.ty, namespace, self.semantic)?;
                    self.globals.insert(
                        full.clone(),
                        GlobalInfo {
                            llvm_name: global_name(&full),
                            ty,
                        },
                    );
                    self.global_defs.push(GlobalDef {
                        filename: filename.to_owned(),
                        namespace: namespace.to_vec(),
                        variable: variable.clone(),
                    });
                }
                Declaration::Interface(_) => {}
            }
        }
        Ok(())
    }

    fn generate(mut self) -> Result<String, CodegenError> {
        self.validate_entry_point()?;
        let function_declarations = self.render_function_declarations()?;
        let structure_initializers = self.emit_structure_initializers()?;
        let global_init = self.emit_global_initializer()?;
        let mut function_bodies = String::new();
        let functions = self.functions.clone();
        for definition in &functions {
            if definition.function.body.is_some() {
                function_bodies.push_str(&self.emit_function(definition)?);
                function_bodies.push('\n');
            }
        }
        let runtime = runtime_ir();

        let mut output = String::new();
        output.push_str("; Wagner++ LLVM IR\n");
        output.push_str("target triple = \"x86_64-pc-linux-gnu\"\n\n");
        output.push_str(&self.render_structure_types()?);
        output.push_str(&self.render_global_variables()?);
        output.push_str("\n");
        output.push_str(&runtime.declarations);
        output.push('\n');
        output.push_str(&self.strings.render());
        output.push('\n');
        output.push_str(&function_declarations);
        output.push('\n');
        output.push_str(&runtime.functions);
        output.push_str(&structure_initializers);
        output.push_str(&global_init);
        output.push_str(&function_bodies);
        Ok(output)
    }

    fn validate_entry_point(&self) -> Result<(), CodegenError> {
        let root = self
            .units
            .first()
            .ok_or_else(|| CodegenError::new("empty compilation unit"))?;
        let mut entries = Vec::new();
        collect_main_definitions(&root.program.declarations, &[], &mut entries);
        let imported_main = self.units.iter().skip(1).any(|unit| {
            let mut found = Vec::new();
            collect_main_definitions(&unit.program.declarations, &[], &mut found);
            !found.is_empty()
        });
        if imported_main {
            return Err(CodegenError::new("an imported module cannot define `main`"));
        }
        if entries.len() != 1 {
            return Err(CodegenError::new(format!(
                "an executable needs exactly one root `int main()` definition; found {}",
                entries.len()
            )));
        }
        let main = &entries[0];
        let return_type = resolve_type_ref(&main.return_type, &[], self.semantic)?;
        if return_type != Type::Int || !main.parameters.is_empty() {
            return Err(CodegenError::new(
                "entry point must have signature `int main()`",
            ));
        }
        Ok(())
    }

    fn render_structure_types(&self) -> Result<String, CodegenError> {
        let mut structures = self.structures.iter().collect::<Vec<_>>();
        structures.sort_by(|left, right| left.0.cmp(right.0));
        let mut output = String::new();
        for (name, structure) in structures {
            let fields = structure
                .fields
                .iter()
                .map(|(_, ty, _, _)| llvm_type(ty))
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            output.push_str(&format!(
                "{} = type {{ {fields} }}\n",
                structure_type_name(name)
            ));
        }
        if !output.is_empty() {
            output.push('\n');
        }
        Ok(output)
    }

    fn render_global_variables(&self) -> Result<String, CodegenError> {
        let mut globals = self.global_defs.iter().collect::<Vec<_>>();
        globals.sort_by_key(|global| qualify(&global.namespace, &global.variable.name));
        let mut output = String::new();
        for global in globals {
            let full = qualify(&global.namespace, &global.variable.name);
            let info = self
                .globals
                .get(&full)
                .ok_or_else(|| CodegenError::new(format!("missing global symbol `{full}`")))?;
            output.push_str(&format!(
                "@{} = internal global {} {}, align {}\n",
                info.llvm_name,
                llvm_type(&info.ty)?,
                zero_value(&info.ty)?,
                alignment(&info.ty)
            ));
        }
        Ok(output)
    }

    fn render_function_declarations(&self) -> Result<String, CodegenError> {
        let mut output = String::new();
        let mut declarations = Vec::new();
        for (name, overloads) in &self.semantic.symbols.functions {
            if name == "broadcast" || name == "receive" {
                continue;
            }
            for function in overloads {
                if !function.defined {
                    declarations.push(function.clone());
                }
            }
        }
        declarations.sort_by_key(|function| function_name(function, None));
        for function in declarations {
            let params = function
                .parameter_types
                .iter()
                .map(|ty| llvm_type(ty))
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            output.push_str(&format!(
                "declare {} {}({params})\n",
                llvm_type(&function.return_type)?,
                function_name(&function, None)
            ));
        }
        for (owner, structure) in &self.semantic.symbols.structures {
            for overloads in structure.methods.values() {
                for function in overloads {
                    if !function.defined {
                        let params = function
                            .parameter_types
                            .iter()
                            .map(llvm_type)
                            .collect::<Result<Vec<_>, _>>()?
                            .join(", ");
                        output.push_str(&format!(
                            "declare {} {}(ptr{}{})\n",
                            llvm_type(&function.return_type)?,
                            function_name(function, Some(owner)),
                            if params.is_empty() { "" } else { ", " },
                            params
                        ));
                    }
                }
            }
        }
        Ok(output)
    }

    fn emit_function(&mut self, definition: &FunctionDef) -> Result<String, CodegenError> {
        let (return_type, parameter_types, symbol) = self.function_signature(definition)?;
        let is_main = definition.owner.is_none()
            && definition.namespace.is_empty()
            && definition.function.name == "main";
        let name = function_name(&symbol, definition.owner.as_deref());
        let mut parameters = Vec::new();
        if definition.owner.is_some() {
            parameters.push("ptr %this".to_owned());
        }
        for (index, ty) in parameter_types.iter().enumerate() {
            parameters.push(format!("{} %arg{index}", llvm_type(ty)?));
        }
        let initialize_globals = is_main && self.has_global_initialization();
        let mut emitter = FunctionEmitter::new(
            self.semantic,
            &mut self.strings,
            &self.structures,
            &self.globals,
            &self.enums,
            definition.filename.clone(),
            definition.namespace.clone(),
            definition.owner.clone(),
            return_type.clone(),
        );
        if definition.owner.is_some() {
            emitter.this_pointer = Some("%this".to_owned());
        }
        for (index, parameter) in definition.function.parameters.iter().enumerate() {
            let ty = parameter_types[index].clone();
            let pointer = emitter.allocate_user_storage(&ty, "param")?;
            emitter.emit(format!(
                "store {} %arg{index}, ptr {pointer}, align {}",
                llvm_type(&ty)?,
                memory_alignment(&ty)
            ));
            emitter.declare_local(parameter.name.clone(), Slot { pointer, ty });
        }
        if let Some(body) = &definition.function.body {
            if initialize_globals {
                emitter.emit("call void @_wpp_initialize_globals()".to_owned());
            }
            emitter.emit_block(body, false)?;
        }
        let (allocas, body) = emitter.finish()?;
        Ok(format!(
            "define {} {}({}) {{\nentry:\n{}{}\n}}\n",
            llvm_type(&return_type)?,
            name,
            parameters.join(", "),
            allocas,
            body
        ))
    }

    fn function_signature(
        &self,
        definition: &FunctionDef,
    ) -> Result<(Type, Vec<Type>, FunctionSymbol), CodegenError> {
        let return_type = resolve_type_ref(
            &definition.function.return_type,
            &definition.namespace,
            self.semantic,
        )?;
        let parameter_types = definition
            .function
            .parameters
            .iter()
            .map(|parameter| resolve_type_ref(&parameter.ty, &definition.namespace, self.semantic))
            .collect::<Result<Vec<_>, _>>()?;
        let symbol = if let Some(owner) = &definition.owner {
            self.semantic
                .symbols
                .structures
                .get(owner)
                .and_then(|structure| structure.methods.get(&definition.function.name))
                .and_then(|overloads| {
                    overloads.iter().find(|function| {
                        function.parameter_types == parameter_types
                            && function.return_type == return_type
                    })
                })
        } else {
            let full = qualify(&definition.namespace, &definition.function.name);
            self.semantic
                .symbols
                .functions
                .get(&full)
                .and_then(|overloads| {
                    overloads.iter().find(|function| {
                        function.parameter_types == parameter_types
                            && function.return_type == return_type
                    })
                })
        }
        .cloned()
        .ok_or_else(|| {
            CodegenError::new(format!(
                "semantic symbol missing for function `{}`",
                definition.function.name
            ))
        })?;
        Ok((return_type, parameter_types, symbol))
    }

    fn has_global_initialization(&self) -> bool {
        self.global_defs.iter().any(|global| {
            global.variable.initializer.is_some()
                || needs_default_initialization(
                    &self.globals[&qualify(&global.namespace, &global.variable.name)].ty,
                    &self.structures,
                )
        })
    }

    fn emit_global_initializer(&mut self) -> Result<String, CodegenError> {
        if !self.has_global_initialization() {
            return Ok(String::new());
        }
        let mut emitter = FunctionEmitter::new(
            self.semantic,
            &mut self.strings,
            &self.structures,
            &self.globals,
            &self.enums,
            self.units[0].filename.clone(),
            Vec::new(),
            None,
            Type::Void,
        );
        for global in &self.global_defs {
            let full = qualify(&global.namespace, &global.variable.name);
            let info = &self.globals[&full];
            let pointer = format!("@{}", info.llvm_name);
            emitter.namespace = global.namespace.clone();
            emitter.filename = global.filename.clone();
            if let Some(initializer) = &global.variable.initializer {
                let value = emitter.gen_expression(initializer)?;
                let value = emitter.coerce(value, &info.ty)?;
                emitter.emit(format!(
                    "store {} {}, ptr {pointer}, align {}",
                    llvm_type(&info.ty)?,
                    value.repr,
                    memory_alignment(&info.ty)
                ));
            } else if needs_default_initialization(&info.ty, &self.structures) {
                emitter.emit_default_to_pointer(&pointer, &info.ty)?;
            }
        }
        let (allocas, body) = emitter.finish()?;
        Ok(format!(
            "define internal void @_wpp_initialize_globals() {{\nentry:\n{}{}\n}}\n\n",
            allocas, body
        ))
    }

    fn emit_structure_initializers(&mut self) -> Result<String, CodegenError> {
        let mut structures = self.structures.iter().collect::<Vec<_>>();
        structures.sort_by(|left, right| left.0.cmp(right.0));
        let mut output = String::new();
        for (name, structure) in structures {
            let ty = Type::Structure(name.clone());
            let mut emitter = FunctionEmitter::new(
                self.semantic,
                &mut self.strings,
                &self.structures,
                &self.globals,
                &self.enums,
                structure.filename.clone(),
                structure.namespace.clone(),
                Some(name.clone()),
                ty.clone(),
            );
            let this_pointer = emitter.allocate_user_storage(&ty, "self")?;
            emitter.this_pointer = Some(this_pointer.clone());
            emitter.emit(format!(
                "store {} zeroinitializer, ptr {this_pointer}, align {}",
                llvm_type(&ty)?,
                memory_alignment(&ty)
            ));
            for (index, (field_name, field_type, _, initializer)) in
                structure.fields.iter().enumerate()
            {
                let field_pointer = emitter
                    .structure_field_pointer(&ty, &this_pointer, field_name, index)?
                    .0;
                if needs_default_initialization(field_type, &self.structures) {
                    emitter.emit_default_to_pointer(&field_pointer, field_type)?;
                }
                if let Some(initializer) = initializer {
                    let value = emitter.gen_expression(initializer)?;
                    let value = emitter.coerce(value, field_type)?;
                    emitter.emit(format!(
                        "store {} {}, ptr {field_pointer}, align {}",
                        llvm_type(field_type)?,
                        value.repr,
                        memory_alignment(field_type)
                    ));
                }
            }
            let value = emitter.temp();
            emitter.emit(format!(
                "{value} = load {}, ptr {this_pointer}, align {}",
                llvm_type(&ty)?,
                memory_alignment(&ty)
            ));
            emitter.emit(format!("ret {} {value}", llvm_type(&ty)?));
            emitter.terminated = true;
            let (allocas, body) = emitter.finish()?;
            output.push_str(&format!(
                "define internal {} @{}() {{\nentry:\n{}{}\n}}\n\n",
                llvm_type(&ty)?,
                structure_default_function(name),
                allocas,
                body
            ));
        }
        Ok(output)
    }
}

fn collect_main_definitions<'a>(
    declarations: &'a [Declaration],
    namespace: &[String],
    found: &mut Vec<&'a FunctionDecl>,
) {
    for declaration in declarations {
        match declaration {
            Declaration::Namespace(namespace_decl) => {
                let mut nested = namespace.to_vec();
                nested.push(namespace_decl.name.clone());
                collect_main_definitions(&namespace_decl.declarations, &nested, found);
            }
            Declaration::Function(function)
                if namespace.is_empty() && function.name == "main" && function.body.is_some() =>
            {
                found.push(function);
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
struct Slot {
    pointer: String,
    ty: Type,
}

#[derive(Debug, Clone)]
struct Value {
    repr: String,
    ty: Type,
}

#[derive(Debug, Clone)]
struct LoopLabels {
    break_label: String,
    continue_label: String,
}

struct FunctionEmitter<'a> {
    semantic: &'a SemanticModel,
    strings: &'a mut StringPool,
    structures: &'a HashMap<String, StructureInfo>,
    globals: &'a HashMap<String, GlobalInfo>,
    enums: &'a HashMap<String, (String, EnumDecl)>,
    filename: String,
    namespace: Vec<String>,
    owner: Option<String>,
    return_type: Type,
    output: String,
    allocas: String,
    current_block: String,
    terminated: bool,
    next_temp: usize,
    next_label: usize,
    scopes: Vec<HashMap<String, Slot>>,
    loops: Vec<LoopLabels>,
    this_pointer: Option<String>,
    stack_storage_bytes: usize,
}

impl<'a> FunctionEmitter<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        semantic: &'a SemanticModel,
        strings: &'a mut StringPool,
        structures: &'a HashMap<String, StructureInfo>,
        globals: &'a HashMap<String, GlobalInfo>,
        enums: &'a HashMap<String, (String, EnumDecl)>,
        filename: String,
        namespace: Vec<String>,
        owner: Option<String>,
        return_type: Type,
    ) -> Self {
        Self {
            semantic,
            strings,
            structures,
            globals,
            enums,
            filename,
            namespace,
            owner,
            return_type,
            output: String::new(),
            allocas: String::new(),
            current_block: "entry".to_owned(),
            terminated: false,
            next_temp: 0,
            next_label: 0,
            scopes: vec![HashMap::new()],
            loops: Vec::new(),
            this_pointer: None,
            stack_storage_bytes: 0,
        }
    }

    fn emit(&mut self, line: String) {
        if !self.terminated {
            self.output.push_str("  ");
            self.output.push_str(&line);
            self.output.push('\n');
        }
    }

    fn temp(&mut self) -> String {
        let name = format!("%t{}", self.next_temp);
        self.next_temp += 1;
        name
    }

    fn label(&mut self, prefix: &str) -> String {
        let name = format!("{prefix}.{}", self.next_label);
        self.next_label += 1;
        name
    }

    fn allocate(&mut self, ty: &Type, hint: &str) -> String {
        let name = format!("%{hint}.{}", self.next_temp);
        self.next_temp += 1;
        self.allocas.push_str(&format!(
            "  {name} = alloca {}, align {}\n",
            llvm_type(ty).unwrap_or_else(|_| "i8".to_owned()),
            alignment(ty)
        ));
        name
    }

    fn allocate_user_storage(&mut self, ty: &Type, hint: &str) -> Result<String, CodegenError> {
        const STACK_LIMIT_BYTES: usize = 1024 * 1024;
        let (size, _) = type_layout(ty, self.structures)?;
        let next = self
            .stack_storage_bytes
            .checked_add(size)
            .ok_or_else(|| CodegenError::new("stack frame size overflow"))?;
        if next > STACK_LIMIT_BYTES {
            return Err(CodegenError::new(format!(
                "declared stack storage exceeds the {} KiB per-function limit",
                STACK_LIMIT_BYTES / 1024
            )));
        }
        self.stack_storage_bytes = next;
        Ok(self.allocate(ty, hint))
    }

    fn declare_local(&mut self, name: String, slot: Slot) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, slot);
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
    }

    fn emit_label(&mut self, label: &str) {
        self.output.push_str(&format!("{label}:\n"));
        self.current_block = label.to_owned();
        self.terminated = false;
    }

    fn branch(&mut self, label: &str) {
        self.emit(format!("br label %{label}"));
        self.terminated = true;
    }

    fn conditional_branch(&mut self, condition: &str, yes: &str, no: &str) {
        self.emit(format!("br i1 {condition}, label %{yes}, label %{no}"));
        self.terminated = true;
    }

    fn finish(mut self) -> Result<(String, String), CodegenError> {
        if !self.terminated {
            if self.return_type == Type::Void {
                self.emit("ret void".to_owned());
                self.terminated = true;
            } else {
                return Err(CodegenError::new(format!(
                    "validated function falling through with return type `{}`",
                    self.return_type
                )));
            }
        }
        Ok((self.allocas, self.output))
    }

    fn emit_block(&mut self, block: &Block, create_scope: bool) -> Result<(), CodegenError> {
        if create_scope {
            self.push_scope();
        }
        for statement in &block.statements {
            if self.terminated {
                break;
            }
            self.emit_statement(statement)?;
        }
        if create_scope {
            self.pop_scope();
        }
        Ok(())
    }

    fn emit_statement(&mut self, statement: &Statement) -> Result<(), CodegenError> {
        match &statement.kind {
            StatementKind::Block(block) => self.emit_block(block, true),
            StatementKind::Variable(variable) => self.emit_variable(variable),
            StatementKind::Expression(expression) => {
                self.gen_expression(expression)?;
                Ok(())
            }
            StatementKind::Empty => Ok(()),
            StatementKind::If {
                condition,
                then_branch,
                else_branch,
            } => self.emit_if(condition, then_branch, else_branch.as_deref()),
            StatementKind::While { condition, body } => self.emit_while(condition, body),
            StatementKind::For {
                initializer,
                condition,
                update,
                body,
            } => self.emit_for(
                initializer.as_ref(),
                condition.as_ref(),
                update.as_ref(),
                body,
            ),
            StatementKind::Return(value) => {
                if let Some(value) = value {
                    let value = self.gen_expression(value)?;
                    let value = self.coerce(value, &self.return_type.clone())?;
                    self.emit(format!(
                        "ret {} {}",
                        llvm_type(&self.return_type)?,
                        value.repr
                    ));
                } else {
                    self.emit("ret void".to_owned());
                }
                self.terminated = true;
                Ok(())
            }
            StatementKind::Break => {
                let target = self
                    .loops
                    .last()
                    .ok_or_else(|| CodegenError::new("`rally` outside a loop"))?
                    .break_label
                    .clone();
                self.branch(&target);
                Ok(())
            }
            StatementKind::Continue => {
                let target = self
                    .loops
                    .last()
                    .ok_or_else(|| CodegenError::new("`advance` outside a loop"))?
                    .continue_label
                    .clone();
                self.branch(&target);
                Ok(())
            }
            StatementKind::Unsafe(block) => self.emit_block(block, true),
        }
    }

    fn emit_variable(&mut self, variable: &VariableDecl) -> Result<(), CodegenError> {
        // Evaluate before introducing the new binding, matching semantic shadow resolution.
        let initializer = variable
            .initializer
            .as_ref()
            .map(|value| self.gen_expression(value))
            .transpose()?;
        let ty = resolve_type_ref(&variable.ty, &self.namespace, self.semantic)?;
        let pointer = self.allocate_user_storage(&ty, "var")?;
        let slot = Slot {
            pointer: pointer.clone(),
            ty: ty.clone(),
        };
        self.declare_local(variable.name.clone(), slot);
        if let Some(value) = initializer {
            let value = self.coerce(value, &ty)?;
            self.emit(format!(
                "store {} {}, ptr {pointer}, align {}",
                llvm_type(&ty)?,
                value.repr,
                memory_alignment(&ty)
            ));
        } else {
            self.emit_default_to_pointer(&pointer, &ty)?;
        }
        Ok(())
    }

    fn emit_if(
        &mut self,
        condition: &Expression,
        then_branch: &Statement,
        else_branch: Option<&Statement>,
    ) -> Result<(), CodegenError> {
        let condition_value = self.gen_expression(condition)?;
        let then_label = self.label("if.then");
        let else_label = else_branch.map(|_| self.label("if.else"));
        let merge_label = self.label("if.end");
        self.conditional_branch(
            &condition_value.repr,
            &then_label,
            else_label.as_deref().unwrap_or(&merge_label),
        );

        self.emit_label(&then_label);
        self.emit_statement(then_branch)?;
        let then_falls_through = !self.terminated;
        if then_falls_through {
            self.branch(&merge_label);
        }

        let else_falls_through = if let (Some(branch), Some(label)) = (else_branch, else_label) {
            self.emit_label(&label);
            self.emit_statement(branch)?;
            let falls_through = !self.terminated;
            if falls_through {
                self.branch(&merge_label);
            }
            falls_through
        } else {
            true
        };

        if then_falls_through || else_falls_through {
            self.emit_label(&merge_label);
        } else {
            self.terminated = true;
        }
        Ok(())
    }

    fn emit_while(&mut self, condition: &Expression, body: &Statement) -> Result<(), CodegenError> {
        let condition_label = self.label("while.cond");
        let body_label = self.label("while.body");
        let end_label = self.label("while.end");
        self.branch(&condition_label);
        self.emit_label(&condition_label);
        let value = self.gen_expression(condition)?;
        self.conditional_branch(&value.repr, &body_label, &end_label);
        self.emit_label(&body_label);
        self.loops.push(LoopLabels {
            break_label: end_label.clone(),
            continue_label: condition_label.clone(),
        });
        self.emit_statement(body)?;
        self.loops.pop();
        if !self.terminated {
            self.branch(&condition_label);
        }
        self.emit_label(&end_label);
        Ok(())
    }

    fn emit_for(
        &mut self,
        initializer: Option<&ForInitializer>,
        condition: Option<&Expression>,
        update: Option<&Expression>,
        body: &Statement,
    ) -> Result<(), CodegenError> {
        self.push_scope();
        match initializer {
            Some(ForInitializer::Variable(variable)) => self.emit_variable(variable)?,
            Some(ForInitializer::Expression(expression)) => {
                self.gen_expression(expression)?;
            }
            None => {}
        }
        let condition_label = self.label("for.cond");
        let body_label = self.label("for.body");
        let update_label = self.label("for.update");
        let end_label = self.label("for.end");
        self.branch(&condition_label);
        self.emit_label(&condition_label);
        if let Some(condition) = condition {
            let condition_value = self.gen_expression(condition)?;
            self.conditional_branch(&condition_value.repr, &body_label, &end_label);
        } else {
            self.branch(&body_label);
        }
        self.emit_label(&body_label);
        self.loops.push(LoopLabels {
            break_label: end_label.clone(),
            continue_label: update_label.clone(),
        });
        self.emit_statement(body)?;
        self.loops.pop();
        if !self.terminated {
            self.branch(&update_label);
        }
        self.emit_label(&update_label);
        if let Some(update) = update {
            self.gen_expression(update)?;
        }
        self.branch(&condition_label);
        self.emit_label(&end_label);
        self.pop_scope();
        Ok(())
    }

    fn gen_expression(&mut self, expression: &Expression) -> Result<Value, CodegenError> {
        let ty = self.expression_type(expression.span)?;
        match &expression.kind {
            ExpressionKind::Literal(literal) => self.gen_literal(literal, ty),
            ExpressionKind::Identifier(name) => self.gen_identifier(name, expression.span, ty),
            ExpressionKind::This => {
                let pointer = self
                    .this_pointer
                    .clone()
                    .ok_or_else(|| CodegenError::new("`this` has no current structure"))?;
                let structure = self
                    .owner
                    .clone()
                    .ok_or_else(|| CodegenError::new("`this` outside a formation method"))?;
                let result = self.temp();
                self.emit(format!(
                    "{result} = load {}, ptr {pointer}, align {}",
                    llvm_type(&Type::Structure(structure.clone()))?,
                    memory_alignment(&Type::Structure(structure.clone()))
                ));
                Ok(Value {
                    repr: result,
                    ty: Type::Structure(structure),
                })
            }
            ExpressionKind::Unary {
                operator,
                operand,
                is_postfix,
            } => self.gen_unary(*operator, operand, *is_postfix, ty),
            ExpressionKind::Binary {
                operator: BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr,
                left,
                right,
            } => self.gen_logical_expression(
                match &expression.kind {
                    ExpressionKind::Binary { operator, .. } => *operator,
                    _ => unreachable!(),
                },
                left,
                right,
            ),
            ExpressionKind::Binary {
                operator,
                left,
                right,
            } => self.gen_binary(*operator, left, right, ty),
            ExpressionKind::Assignment {
                operator,
                target,
                value,
            } => self.gen_assignment(*operator, target, value, ty),
            ExpressionKind::Conditional {
                condition,
                then_value,
                else_value,
            } => self.gen_conditional(condition, then_value, else_value, ty),
            ExpressionKind::Call { callee, arguments } => {
                self.gen_call(expression.span, callee, arguments, ty)
            }
            ExpressionKind::MemberAccess { .. } | ExpressionKind::Index { .. } => {
                if matches!(ty, Type::Array(_, _)) {
                    let (pointer, _) = self.gen_lvalue(expression)?;
                    self.decay_array(pointer, &ty)
                } else {
                    let (pointer, actual) = self.gen_lvalue(expression)?;
                    let result = self.temp();
                    self.emit(format!(
                        "{result} = load {}, ptr {pointer}, align {}",
                        llvm_type(&actual)?,
                        memory_alignment(&actual)
                    ));
                    Ok(Value { repr: result, ty })
                }
            }
        }
    }

    fn expression_type(&self, span: Span) -> Result<Type, CodegenError> {
        self.semantic
            .expression_types_by_source
            .get(&self.filename)
            .and_then(|types| types.get(&span))
            .cloned()
            .or_else(|| self.semantic.expression_types.get(&span).cloned())
            .ok_or_else(|| {
                CodegenError::new(format!(
                    "missing semantic type for expression at {}:{}",
                    span.start.line, span.start.column
                ))
            })
    }

    fn gen_literal(&mut self, literal: &Literal, ty: Type) -> Result<Value, CodegenError> {
        let repr = match literal {
            Literal::Integer(value) => parse_integer(value)?.to_string(),
            Literal::Floating(value) => {
                let numeric = value.trim_end_matches(['f', 'F']);
                let value = numeric
                    .parse::<f64>()
                    .map_err(|_| CodegenError::new("invalid floating-point literal"))?;
                if ty == Type::Float {
                    let float = value as f32;
                    format!("0x{:016X}", f64::from(float).to_bits())
                } else {
                    format!("0x{:016X}", value.to_bits())
                }
            }
            Literal::Boolean(value) => value.to_string(),
            Literal::Character(value) => (*value as u32).to_string(),
            Literal::String(value) => self.strings.pointer(value),
            Literal::NullPointer => "null".to_owned(),
        };
        Ok(Value { repr, ty })
    }

    fn gen_identifier(&mut self, name: &str, span: Span, ty: Type) -> Result<Value, CodegenError> {
        if let Some((enumeration, variant)) = self.enum_variant(name) {
            let (_, declaration) = &self.enums[&enumeration];
            let value = declaration
                .variants
                .iter()
                .position(|item| item.name == variant)
                .ok_or_else(|| CodegenError::new(format!("unknown enum variant `{name}`")))?;
            return Ok(Value {
                repr: value.to_string(),
                ty,
            });
        }
        let (pointer, actual) = self.gen_identifier_lvalue(name, span)?;
        if let Type::Array(_, Some(_)) = &actual {
            let result = self.temp();
            self.emit(format!(
                "{result} = getelementptr inbounds {}, ptr {pointer}, i32 0, i32 0",
                llvm_type(&actual)?
            ));
            return Ok(Value { repr: result, ty });
        }
        if matches!(actual, Type::Array(_, None)) {
            let result = self.temp();
            self.emit(format!("{result} = load ptr, ptr {pointer}, align 8"));
            return Ok(Value { repr: result, ty });
        }
        let result = self.temp();
        self.emit(format!(
            "{result} = load {}, ptr {pointer}, align {}",
            llvm_type(&actual)?,
            memory_alignment(&actual)
        ));
        Ok(Value { repr: result, ty })
    }

    fn gen_lvalue(&mut self, expression: &Expression) -> Result<(String, Type), CodegenError> {
        match &expression.kind {
            ExpressionKind::Identifier(name) => self.gen_identifier_lvalue(name, expression.span),
            ExpressionKind::This => {
                let pointer = self
                    .this_pointer
                    .clone()
                    .ok_or_else(|| CodegenError::new("`this` has no current structure"))?;
                let owner = self
                    .owner
                    .clone()
                    .ok_or_else(|| CodegenError::new("`this` outside a formation method"))?;
                Ok((pointer, Type::Structure(owner)))
            }
            ExpressionKind::Unary {
                operator: UnaryOperator::Dereference,
                operand,
                ..
            } => {
                let pointer_value = self.gen_expression(operand)?;
                let Type::Pointer(element) = pointer_value.ty else {
                    return Err(CodegenError::new(
                        "semantic pointer type missing for dereference",
                    ));
                };
                Ok((pointer_value.repr, *element))
            }
            ExpressionKind::MemberAccess { object, member } => {
                let object_type = self.expression_type(object.span)?;
                let (structure_name, receiver) = match object_type {
                    Type::Structure(name) => {
                        let (pointer, _) = self.gen_lvalue(object)?;
                        (name, pointer)
                    }
                    Type::Pointer(pointee) => match *pointee {
                        Type::Structure(name) => {
                            let pointer = self.gen_expression(object)?.repr;
                            (name, pointer)
                        }
                        _ => {
                            return Err(CodegenError::new("member access on non-formation pointer"))
                        }
                    },
                    _ => return Err(CodegenError::new("member access on non-formation value")),
                };
                let structure = self.structures.get(&structure_name).ok_or_else(|| {
                    CodegenError::new(format!("missing layout for formation `{structure_name}`"))
                })?;
                let index = structure
                    .fields
                    .iter()
                    .position(|field| field.0 == *member)
                    .ok_or_else(|| CodegenError::new(format!("unknown field `{member}`")))?;
                self.structure_field_pointer(
                    &Type::Structure(structure_name),
                    &receiver,
                    member,
                    index,
                )
            }
            ExpressionKind::Index { object, index } => {
                let object_type = self.expression_type(object.span)?;
                let index_value = self.gen_expression(index)?;
                let index_value = self.index_to_i64(index_value)?;
                let (element, pointer) = match object_type {
                    Type::Array(element, Some(length)) => {
                        self.guard_array_index(&index_value.repr, length)?;
                        let base = self.gen_expression(object)?.repr;
                        (*element, base)
                    }
                    Type::Array(element, None) => {
                        let base = self.gen_expression(object)?.repr;
                        (*element, base)
                    }
                    Type::Pointer(element) => {
                        let base = self.gen_expression(object)?.repr;
                        (*element, base)
                    }
                    _ => return Err(CodegenError::new("indexing non-array value")),
                };
                let result = self.temp();
                self.emit(format!(
                    "{result} = getelementptr inbounds {}, ptr {pointer}, i64 {}",
                    llvm_type(&element)?,
                    index_value.repr
                ));
                Ok((result, element))
            }
            _ => Err(CodegenError::new(
                "expression is not an assignable location",
            )),
        }
    }

    fn gen_identifier_lvalue(
        &mut self,
        name: &str,
        span: Span,
    ) -> Result<(String, Type), CodegenError> {
        if !name.contains("::") {
            for scope in self.scopes.iter().rev() {
                if let Some(slot) = scope.get(name) {
                    return Ok((slot.pointer.clone(), slot.ty.clone()));
                }
            }
            if let (Some(owner), Some(this_pointer)) =
                (self.owner.clone(), self.this_pointer.clone())
            {
                if let Some(structure) = self.structures.get(&owner) {
                    if let Some(index) = structure.fields.iter().position(|field| field.0 == name) {
                        let ty = structure.fields[index].1.clone();
                        let pointer = self
                            .structure_field_pointer(
                                &Type::Structure(owner.clone()),
                                &this_pointer,
                                name,
                                index,
                            )?
                            .0;
                        return Ok((pointer, ty));
                    }
                }
            }
        }
        let full = self.resolve_global_name(name);
        let global = self.globals.get(&full).ok_or_else(|| {
            CodegenError::new(format!(
                "no storage for identifier `{name}` at {}:{}",
                span.start.line, span.start.column
            ))
        })?;
        Ok((format!("@{}", global.llvm_name), global.ty.clone()))
    }

    fn resolve_global_name(&self, name: &str) -> String {
        if name.contains("::") {
            return name.to_owned();
        }
        for length in (0..=self.namespace.len()).rev() {
            let candidate = qualify(&self.namespace[..length], name);
            if self.globals.contains_key(&candidate) {
                return candidate;
            }
        }
        name.to_owned()
    }

    fn enum_variant(&self, name: &str) -> Option<(String, String)> {
        let (enumeration, variant) = name.rsplit_once("::")?;
        let full = resolve_decl_name(enumeration, &self.namespace, &self.enums)?;
        self.enums
            .get(&full)
            .filter(|(_, decl)| decl.variants.iter().any(|item| item.name == variant))
            .map(|_| (full, variant.to_owned()))
    }

    fn structure_field_pointer(
        &mut self,
        structure_type: &Type,
        receiver: &str,
        _field: &str,
        index: usize,
    ) -> Result<(String, Type), CodegenError> {
        let Type::Structure(name) = structure_type else {
            return Err(CodegenError::new("field lookup requires a formation type"));
        };
        let structure = self
            .structures
            .get(name)
            .ok_or_else(|| CodegenError::new(format!("missing formation `{name}`")))?;
        let field_type = structure
            .fields
            .get(index)
            .map(|field| field.1.clone())
            .ok_or_else(|| CodegenError::new("formation field index out of range"))?;
        let result = self.temp();
        self.emit(format!(
            "{result} = getelementptr inbounds {}, ptr {receiver}, i32 0, i32 {index}",
            llvm_type(structure_type)?
        ));
        Ok((result, field_type))
    }

    fn gen_unary(
        &mut self,
        operator: UnaryOperator,
        operand: &Expression,
        postfix: bool,
        ty: Type,
    ) -> Result<Value, CodegenError> {
        match operator {
            UnaryOperator::AddressOf => {
                let (pointer, actual) = self.gen_lvalue(operand)?;
                Ok(Value {
                    repr: pointer,
                    ty: Type::Pointer(Box::new(actual)),
                })
            }
            UnaryOperator::Dereference => {
                let pointer = self.gen_expression(operand)?;
                let Type::Pointer(actual) = pointer.ty else {
                    return Err(CodegenError::new(
                        "semantic pointer type missing for dereference",
                    ));
                };
                let result = self.temp();
                self.emit(format!(
                    "{result} = load {}, ptr {}, align {}",
                    llvm_type(&actual)?,
                    pointer.repr,
                    memory_alignment(&actual)
                ));
                Ok(Value { repr: result, ty })
            }
            UnaryOperator::Positive => self.gen_expression(operand),
            UnaryOperator::Negate => {
                let value = self.gen_expression(operand)?;
                let result = self.temp();
                if value.ty.is_float() {
                    self.emit(format!(
                        "{result} = fneg {} {}",
                        llvm_type(&value.ty)?,
                        value.repr
                    ));
                } else {
                    self.emit(format!(
                        "{result} = sub {} 0, {}",
                        llvm_type(&value.ty)?,
                        value.repr
                    ));
                }
                Ok(Value { repr: result, ty })
            }
            UnaryOperator::LogicalNot => {
                let value = self.gen_expression(operand)?;
                let result = self.temp();
                self.emit(format!("{result} = xor i1 {}, true", value.repr));
                Ok(Value { repr: result, ty })
            }
            UnaryOperator::BitwiseNot => {
                let value = self.gen_expression(operand)?;
                let result = self.temp();
                self.emit(format!(
                    "{result} = xor {} {}, -1",
                    llvm_type(&value.ty)?,
                    value.repr
                ));
                Ok(Value { repr: result, ty })
            }
            UnaryOperator::Increment | UnaryOperator::Decrement => {
                let (pointer, actual) = self.gen_lvalue(operand)?;
                let old = self.temp();
                self.emit(format!(
                    "{old} = load {}, ptr {pointer}, align {}",
                    llvm_type(&actual)?,
                    memory_alignment(&actual)
                ));
                let next = self.temp();
                if let Type::Pointer(pointee) = &actual {
                    if pointee.as_ref() == &Type::Void {
                        return Err(CodegenError::new("cannot increment or decrement `void*`"));
                    }
                    let offset = if operator == UnaryOperator::Increment {
                        1
                    } else {
                        -1
                    };
                    self.emit(format!(
                        "{next} = getelementptr inbounds {}, ptr {old}, i64 {offset}",
                        llvm_type(pointee)?
                    ));
                } else if actual.is_float() {
                    self.emit(format!(
                        "{next} = {} {} {old}, 1.0",
                        if operator == UnaryOperator::Increment {
                            "fadd"
                        } else {
                            "fsub"
                        },
                        llvm_type(&actual)?
                    ));
                } else {
                    self.emit(format!(
                        "{next} = {} {} {old}, 1",
                        if operator == UnaryOperator::Increment {
                            "add"
                        } else {
                            "sub"
                        },
                        llvm_type(&actual)?
                    ));
                }
                self.emit(format!(
                    "store {} {next}, ptr {pointer}, align {}",
                    llvm_type(&actual)?,
                    alignment(&actual)
                ));
                Ok(Value {
                    repr: if postfix { old } else { next },
                    ty,
                })
            }
        }
    }

    fn gen_logical_expression(
        &mut self,
        operator: BinaryOperator,
        left: &Expression,
        right: &Expression,
    ) -> Result<Value, CodegenError> {
        let left_value = self.gen_expression(left)?;
        let left_block = self.current_block.clone();
        let right_label = self.label("logic.rhs");
        let end_label = self.label("logic.end");
        if operator == BinaryOperator::LogicalAnd {
            self.conditional_branch(&left_value.repr, &right_label, &end_label);
        } else {
            self.conditional_branch(&left_value.repr, &end_label, &right_label);
        }
        self.emit_label(&right_label);
        let right_value = self.gen_expression(right)?;
        let right_block = self.current_block.clone();
        self.branch(&end_label);
        self.emit_label(&end_label);
        let result = self.temp();
        let short_value = if operator == BinaryOperator::LogicalAnd {
            "false"
        } else {
            "true"
        };
        self.emit(format!(
            "{result} = phi i1 [ {short_value}, %{left_block} ], [ {}, %{right_block} ]",
            right_value.repr
        ));
        Ok(Value {
            repr: result,
            ty: Type::Bool,
        })
    }

    fn gen_binary(
        &mut self,
        operator: BinaryOperator,
        left_node: &Expression,
        right_node: &Expression,
        result_type: Type,
    ) -> Result<Value, CodegenError> {
        if operator == BinaryOperator::Comma {
            self.gen_expression(left_node)?;
            return self.gen_expression(right_node);
        }
        let left = self.gen_expression(left_node)?;
        let right = self.gen_expression(right_node)?;
        if matches!(operator, BinaryOperator::Add | BinaryOperator::Subtract)
            && (matches!(left.ty, Type::Pointer(_)) || matches!(right.ty, Type::Pointer(_)))
        {
            if operator == BinaryOperator::Subtract
                && matches!((&left.ty, &right.ty), (Type::Pointer(left), Type::Pointer(right)) if left == right)
            {
                return self.gen_pointer_difference(left, right);
            }
            return self.gen_pointer_arithmetic(operator, left, right);
        }
        if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
            && left.ty == Type::Null
            && right.ty == Type::Null
        {
            return Ok(Value {
                repr: (operator == BinaryOperator::Equal).to_string(),
                ty: Type::Bool,
            });
        }
        if operator == BinaryOperator::Add && left.ty == Type::String && right.ty == Type::String {
            let result = self.temp();
            self.emit(format!(
                "{result} = call ptr @wpp_concat(ptr {}, ptr {})",
                left.repr, right.repr
            ));
            return Ok(Value {
                repr: result,
                ty: Type::String,
            });
        }
        if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
            && left.ty == Type::String
        {
            let compared = self.temp();
            self.emit(format!(
                "{compared} = call i32 @strcmp(ptr {}, ptr {})",
                left.repr, right.repr
            ));
            let result = self.temp();
            self.emit(format!(
                "{result} = icmp {} i32 {compared}, 0",
                if operator == BinaryOperator::Equal {
                    "eq"
                } else {
                    "ne"
                }
            ));
            return Ok(Value {
                repr: result,
                ty: Type::Bool,
            });
        }
        if matches!(
            operator,
            BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual
        ) {
            let compare_type = common_type(&left.ty, &right.ty)
                .ok_or_else(|| CodegenError::new("no common comparison type"))?;
            let left = self.coerce(left, &compare_type)?;
            let right = self.coerce(right, &compare_type)?;
            let opcode = if compare_type.is_float() {
                "fcmp"
            } else {
                "icmp"
            };
            let predicate = comparison_predicate(operator, &compare_type)?;
            let result = self.temp();
            self.emit(format!(
                "{result} = {opcode} {predicate} {} {}, {}",
                llvm_type(&compare_type)?,
                left.repr,
                right.repr
            ));
            return Ok(Value {
                repr: result,
                ty: Type::Bool,
            });
        }
        let left = self.coerce(left, &result_type)?;
        let right = self.coerce(right, &result_type)?;
        self.emit_binary_values(operator, left, right, result_type)
    }

    fn emit_binary_values(
        &mut self,
        operator: BinaryOperator,
        left: Value,
        right: Value,
        ty: Type,
    ) -> Result<Value, CodegenError> {
        let result = self.temp();
        let opcode = if ty.is_float() {
            match operator {
                BinaryOperator::Add => "fadd",
                BinaryOperator::Subtract => "fsub",
                BinaryOperator::Multiply => "fmul",
                BinaryOperator::Divide => "fdiv",
                BinaryOperator::Remainder => "frem",
                _ => return Err(CodegenError::new("invalid floating-point operator")),
            }
        } else {
            let signed = ty.integer_info().is_some_and(|info| info.signed);
            match operator {
                BinaryOperator::Add => "add",
                BinaryOperator::Subtract => "sub",
                BinaryOperator::Multiply => "mul",
                BinaryOperator::Divide if signed => "sdiv",
                BinaryOperator::Divide => "udiv",
                BinaryOperator::Remainder if signed => "srem",
                BinaryOperator::Remainder => "urem",
                BinaryOperator::BitwiseAnd => "and",
                BinaryOperator::BitwiseOr => "or",
                BinaryOperator::BitwiseXor => "xor",
                _ => return Err(CodegenError::new("invalid integer operator")),
            }
        };
        self.emit(format!(
            "{result} = {opcode} {} {}, {}",
            llvm_type(&ty)?,
            left.repr,
            right.repr
        ));
        Ok(Value { repr: result, ty })
    }

    fn gen_pointer_arithmetic(
        &mut self,
        operator: BinaryOperator,
        left: Value,
        right: Value,
    ) -> Result<Value, CodegenError> {
        let (pointer, offset, subtract) = if matches!(&left.ty, Type::Pointer(_)) {
            (left, right, operator == BinaryOperator::Subtract)
        } else if operator == BinaryOperator::Add && matches!(&right.ty, Type::Pointer(_)) {
            (right, left, false)
        } else {
            return Err(CodegenError::new("invalid pointer arithmetic operands"));
        };
        let Type::Pointer(pointee) = pointer.ty.clone() else {
            return Err(CodegenError::new(
                "pointer arithmetic result is not a pointer",
            ));
        };
        if pointee.as_ref() == &Type::Void {
            return Err(CodegenError::new(
                "pointer arithmetic on `void*` is not defined",
            ));
        }
        let offset = self.index_to_i64(offset)?;
        let offset = if subtract {
            let negative = self.temp();
            self.emit(format!("{negative} = sub i64 0, {}", offset.repr));
            negative
        } else {
            offset.repr
        };
        let result = self.temp();
        self.emit(format!(
            "{result} = getelementptr inbounds {}, ptr {}, i64 {offset}",
            llvm_type(&pointee)?,
            pointer.repr
        ));
        Ok(Value {
            repr: result,
            ty: pointer.ty,
        })
    }

    fn gen_pointer_difference(&mut self, left: Value, right: Value) -> Result<Value, CodegenError> {
        let Type::Pointer(pointee) = &left.ty else {
            return Err(CodegenError::new(
                "pointer subtraction requires pointer operands",
            ));
        };
        if pointee.as_ref() == &Type::Void {
            return Err(CodegenError::new(
                "pointer subtraction on `void*` is not defined",
            ));
        }
        let (element_size, _) = type_layout(pointee, self.structures)?;
        if element_size == 0 {
            return Err(CodegenError::new(
                "pointer subtraction on a zero-sized formation is not defined",
            ));
        }
        let left_address = self.temp();
        let right_address = self.temp();
        let byte_difference = self.temp();
        self.emit(format!(
            "{left_address} = ptrtoint ptr {} to i64",
            left.repr
        ));
        self.emit(format!(
            "{right_address} = ptrtoint ptr {} to i64",
            right.repr
        ));
        self.emit(format!(
            "{byte_difference} = sub i64 {left_address}, {right_address}"
        ));
        let elements = if element_size == 1 {
            byte_difference
        } else {
            let elements = self.temp();
            self.emit(format!(
                "{elements} = sdiv i64 {byte_difference}, {element_size}"
            ));
            elements
        };
        Ok(Value {
            repr: elements,
            ty: Type::I64,
        })
    }

    fn gen_assignment(
        &mut self,
        operator: AssignmentOperator,
        target: &Expression,
        value: &Expression,
        result_type: Type,
    ) -> Result<Value, CodegenError> {
        let (pointer, target_type) = self.gen_lvalue(target)?;
        let value = self.gen_expression(value)?;
        let assigned = if operator == AssignmentOperator::Assign {
            self.coerce(value, &target_type)?
        } else {
            let old = self.temp();
            self.emit(format!(
                "{old} = load {}, ptr {pointer}, align {}",
                llvm_type(&target_type)?,
                memory_alignment(&target_type)
            ));
            let left = Value {
                repr: old,
                ty: target_type.clone(),
            };
            let binary = assignment_binary(operator);
            if binary == BinaryOperator::Add
                && target_type == Type::String
                && value.ty == Type::String
            {
                let result = self.temp();
                self.emit(format!(
                    "{result} = call ptr @wpp_concat(ptr {}, ptr {})",
                    left.repr, value.repr
                ));
                Value {
                    repr: result,
                    ty: target_type.clone(),
                }
            } else {
                let value = if matches!(&target_type, Type::Pointer(_))
                    && matches!(binary, BinaryOperator::Add | BinaryOperator::Subtract)
                {
                    self.gen_pointer_arithmetic(binary, left, value)?
                } else {
                    let common = common_type(&left.ty, &value.ty)
                        .ok_or_else(|| CodegenError::new("no common compound assignment type"))?;
                    let left = self.coerce(left, &common)?;
                    let value = self.coerce(value, &common)?;
                    self.emit_binary_values(binary, left, value, common)?
                };
                self.coerce(value, &target_type)?
            }
        };
        self.emit(format!(
            "store {} {}, ptr {pointer}, align {}",
            llvm_type(&target_type)?,
            assigned.repr,
            memory_alignment(&target_type)
        ));
        Ok(Value {
            repr: assigned.repr,
            ty: result_type,
        })
    }

    fn gen_conditional(
        &mut self,
        condition: &Expression,
        then_expression: &Expression,
        else_expression: &Expression,
        result_type: Type,
    ) -> Result<Value, CodegenError> {
        let condition = self.gen_expression(condition)?;
        let then_label = self.label("cond.then");
        let else_label = self.label("cond.else");
        let end_label = self.label("cond.end");
        self.conditional_branch(&condition.repr, &then_label, &else_label);
        self.emit_label(&then_label);
        let then_value = self.gen_expression(then_expression)?;
        let then_value = self.coerce(then_value, &result_type)?;
        let then_end = self.current_block.clone();
        self.branch(&end_label);
        self.emit_label(&else_label);
        let else_value = self.gen_expression(else_expression)?;
        let else_value = self.coerce(else_value, &result_type)?;
        let else_end = self.current_block.clone();
        self.branch(&end_label);
        self.emit_label(&end_label);
        let result = self.temp();
        self.emit(format!(
            "{result} = phi {} [ {}, %{then_end} ], [ {}, %{else_end} ]",
            llvm_type(&result_type)?,
            then_value.repr,
            else_value.repr
        ));
        Ok(Value {
            repr: result,
            ty: result_type,
        })
    }

    fn gen_call(
        &mut self,
        call_span: Span,
        callee: &Expression,
        arguments: &[Expression],
        return_type: Type,
    ) -> Result<Value, CodegenError> {
        if let ExpressionKind::Identifier(name) = &callee.kind {
            if name == "claim" {
                return self.gen_claim(arguments);
            }
            if name == "release" {
                return self.gen_release(arguments);
            }
            let console_imported = self
                .semantic
                .symbols
                .imported_modules
                .contains_key(&ImportPath::Module(vec!["wagner".into(), "console".into()]));
            if name == "broadcast" && console_imported {
                return self.gen_broadcast(arguments);
            }
            if name == "receive" && console_imported {
                return self.gen_receive(arguments);
            }
            if let Some(structure) = resolve_structure_name(name, &self.namespace, self.structures)
            {
                if !arguments.is_empty() {
                    return Err(CodegenError::new(format!(
                        "formation `{name}` constructors with arguments are not implemented"
                    )));
                }
                if needs_default_initialization(
                    &Type::Structure(structure.clone()),
                    self.structures,
                ) {
                    let result = self.temp();
                    self.emit(format!(
                        "{result} = call {} @{}()",
                        llvm_type(&return_type)?,
                        structure_default_function(&structure)
                    ));
                    return Ok(Value {
                        repr: result,
                        ty: return_type,
                    });
                }
                return Ok(Value {
                    repr: "zeroinitializer".to_owned(),
                    ty: return_type,
                });
            }
        }

        let selected = self
            .semantic
            .resolved_calls_by_source
            .get(&self.filename)
            .and_then(|calls| calls.get(&call_span))
            .cloned()
            .ok_or_else(|| {
                CodegenError::new(format!(
                    "missing overload resolution at {}:{}",
                    call_span.start.line, call_span.start.column
                ))
            })?;
        let owner = match &callee.kind {
            ExpressionKind::MemberAccess { object, .. } => {
                match self.expression_type(object.span)? {
                    Type::Structure(name) => Some(name),
                    Type::Pointer(inner) => match *inner {
                        Type::Structure(name) => Some(name),
                        _ => None,
                    },
                    _ => None,
                }
            }
            ExpressionKind::Identifier(name) => self.owner.as_ref().and_then(|owner| {
                self.structures.get(owner).and_then(|structure| {
                    structure.declaration.members.iter().any(|member| {
                        matches!(member, FormationMember::Method(method) if method.name == *name)
                    }).then(|| owner.clone())
                })
            }),
            _ => None,
        };
        let mut args = Vec::new();
        if owner.is_some() {
            let receiver = if let ExpressionKind::MemberAccess { object, .. } = &callee.kind {
                match self.expression_type(object.span)? {
                    Type::Structure(_) => self.gen_lvalue(object)?.0,
                    Type::Pointer(_) => self.gen_expression(object)?.repr,
                    _ => return Err(CodegenError::new("invalid method receiver")),
                }
            } else {
                self.this_pointer
                    .clone()
                    .ok_or_else(|| CodegenError::new("implicit method call without `this`"))?
            };
            args.push(format!("ptr {receiver}"));
        }
        if selected.parameter_types.len() != arguments.len() {
            return Err(CodegenError::new("resolved call argument count mismatch"));
        }
        for (argument, parameter_type) in arguments.iter().zip(&selected.parameter_types) {
            let value = self.gen_expression(argument)?;
            let value = self.coerce(value, parameter_type)?;
            args.push(format!("{} {}", llvm_type(parameter_type)?, value.repr));
        }
        let name = function_name(&selected, owner.as_deref());
        if selected.return_type == Type::Void {
            self.emit(format!("call void {name}({})", args.join(", ")));
            Ok(Value {
                repr: String::new(),
                ty: Type::Void,
            })
        } else {
            let result = self.temp();
            self.emit(format!(
                "{result} = call {} {name}({})",
                llvm_type(&selected.return_type)?,
                args.join(", ")
            ));
            Ok(Value {
                repr: result,
                ty: selected.return_type,
            })
        }
    }

    fn gen_claim(&mut self, arguments: &[Expression]) -> Result<Value, CodegenError> {
        if arguments.len() != 1 {
            return Err(CodegenError::new(
                "validated `claim` call has the wrong argument count",
            ));
        }
        let size = self.gen_expression(&arguments[0])?;
        let info = size
            .ty
            .integer_info()
            .ok_or_else(|| CodegenError::new("validated `claim` size is not an integer"))?;
        let size = if llvm_type(&size.ty)? == "i64" {
            size.repr
        } else {
            let extended = self.temp();
            self.emit(format!(
                "{extended} = {} {} {} to i64",
                if info.signed { "sext" } else { "zext" },
                llvm_type(&size.ty)?,
                size.repr
            ));
            extended
        };
        let result = self.temp();
        self.emit(format!("{result} = call ptr @wpp_claim(i64 {size})"));
        Ok(Value {
            repr: result,
            ty: Type::Pointer(Box::new(Type::Void)),
        })
    }

    fn gen_release(&mut self, arguments: &[Expression]) -> Result<Value, CodegenError> {
        if arguments.len() != 1 {
            return Err(CodegenError::new(
                "validated `release` call has the wrong argument count",
            ));
        }
        let pointer = self.gen_expression(&arguments[0])?;
        let pointer = self.coerce(pointer, &Type::Pointer(Box::new(Type::Void)))?;
        self.emit(format!("call void @wpp_release(ptr {})", pointer.repr));
        Ok(Value {
            repr: String::new(),
            ty: Type::Void,
        })
    }

    fn gen_broadcast(&mut self, arguments: &[Expression]) -> Result<Value, CodegenError> {
        for argument in arguments {
            let value = self.gen_expression(argument)?;
            match &value.ty {
                Type::String => self.emit_printf("%s", "ptr", &value.repr),
                Type::Bool => {
                    let yes = self.strings.pointer("true");
                    let no = self.strings.pointer("false");
                    let text = self.temp();
                    self.emit(format!(
                        "{text} = select i1 {}, ptr {yes}, ptr {no}",
                        value.repr
                    ));
                    self.emit_printf("%s", "ptr", &text);
                }
                Type::Char => {
                    self.emit("call void @wpp_print_char(i32 ".to_owned() + &value.repr + ")")
                }
                Type::Float => {
                    let promoted = self.temp();
                    self.emit(format!("{promoted} = fpext float {} to double", value.repr));
                    self.emit_printf("%g", "double", &promoted);
                }
                Type::Double => self.emit_printf("%g", "double", &value.repr),
                Type::Pointer(_) => self.emit_printf("%p", "ptr", &value.repr),
                Type::Enum(_) => self.emit_printf("%d", "i32", &value.repr),
                integer if integer.is_integer() => {
                    let info = integer.integer_info().expect("integer type info");
                    let llvm = llvm_type(integer)?;
                    let promoted = if info.bits < 32 {
                        let extended = self.temp();
                        self.emit(format!(
                            "{extended} = {} {} {} to i32",
                            if info.signed { "sext" } else { "zext" },
                            llvm,
                            value.repr
                        ));
                        extended
                    } else {
                        value.repr.clone()
                    };
                    let format = if info.bits > 32 {
                        if info.signed {
                            "%lld"
                        } else {
                            "%llu"
                        }
                    } else if info.signed {
                        "%d"
                    } else {
                        "%u"
                    };
                    self.emit_printf(
                        format,
                        if info.bits > 32 { "i64" } else { "i32" },
                        &promoted,
                    );
                }
                _ => {
                    return Err(CodegenError::new(format!(
                        "cannot broadcast `{}`",
                        value.ty
                    )))
                }
            }
        }
        Ok(Value {
            repr: String::new(),
            ty: Type::Void,
        })
    }

    fn emit_printf(&mut self, format: &str, argument_type: &str, value: &str) {
        let format_pointer = self.strings.pointer(format);
        self.emit(format!(
            "call i32 (ptr, ...) @printf(ptr {format_pointer}, {argument_type} {value})"
        ));
    }

    fn gen_receive(&mut self, arguments: &[Expression]) -> Result<Value, CodegenError> {
        if arguments.len() != 1 {
            return Err(CodegenError::new(
                "validated `receive` call has the wrong argument count",
            ));
        }
        let (pointer, ty) = self.gen_lvalue(&arguments[0])?;
        match ty {
            Type::String => self.emit(format!("call void @wpp_receive_string(ptr {pointer})")),
            Type::Bool => {
                let temporary = self.allocate(&Type::Int, "input.bool");
                self.scan_value("%d", &temporary)?;
                let value = self.temp();
                self.emit(format!("{value} = load i32, ptr {temporary}, align 4"));
                let valid = self.temp();
                self.emit(format!("{valid} = icmp ule i32 {value}, 1"));
                self.guard_input(&valid)?;
                let boolean = self.temp();
                self.emit(format!("{boolean} = trunc i32 {value} to i1"));
                self.emit(format!("store i1 {boolean}, ptr {pointer}, align 1"));
            }
            Type::Char => {
                let locale = self.strings.pointer("");
                self.emit(format!("call ptr @setlocale(i32 0, ptr {locale})"));
                let temporary = self.allocate(&Type::Int, "input.char");
                self.scan_value(" %lc", &temporary)?;
                let value = self.temp();
                self.emit(format!("{value} = load i32, ptr {temporary}, align 4"));
                let max = self.temp();
                self.emit(format!("{max} = icmp ule i32 {value}, 1114111"));
                self.guard_input(&max)?;
                let below_surrogates = self.temp();
                self.emit(format!("{below_surrogates} = icmp ult i32 {value}, 55296"));
                let above_surrogates = self.temp();
                self.emit(format!("{above_surrogates} = icmp ugt i32 {value}, 57343"));
                let valid = self.temp();
                self.emit(format!(
                    "{valid} = or i1 {below_surrogates}, {above_surrogates}"
                ));
                self.guard_input(&valid)?;
                self.emit(format!("store i32 {value}, ptr {pointer}, align 4"));
            }
            other if other.is_integer() || other.is_float() => {
                self.scan_value(scan_format(&other)?, &pointer)?;
            }
            other => return Err(CodegenError::new(format!("cannot receive `{other}`"))),
        }
        Ok(Value {
            repr: String::new(),
            ty: Type::Void,
        })
    }

    fn scan_value(&mut self, format: &str, pointer: &str) -> Result<(), CodegenError> {
        let format_pointer = self.strings.pointer(format);
        let count = self.temp();
        self.emit(format!(
            "{count} = call i32 (ptr, ...) @scanf(ptr {format_pointer}, ptr {pointer})"
        ));
        let success = self.temp();
        self.emit(format!("{success} = icmp eq i32 {count}, 1"));
        self.guard_input(&success)
    }

    fn guard_input(&mut self, success: &str) -> Result<(), CodegenError> {
        let ok = self.label("input.ok");
        let failed = self.label("input.fail");
        self.conditional_branch(success, &ok, &failed);
        self.emit_label(&failed);
        self.emit("call void @wpp_input_error()".to_owned());
        self.emit("unreachable".to_owned());
        self.terminated = true;
        self.emit_label(&ok);
        Ok(())
    }

    fn guard_array_index(&mut self, index: &str, length: usize) -> Result<(), CodegenError> {
        let in_bounds = self.temp();
        self.emit(format!("{in_bounds} = icmp ult i64 {index}, {length}"));
        let valid = self.label("array.index.valid");
        let invalid = self.label("array.index.invalid");
        self.conditional_branch(&in_bounds, &valid, &invalid);
        self.emit_label(&invalid);
        self.emit("call void @wpp_bounds_error()".to_owned());
        self.emit("unreachable".to_owned());
        self.terminated = true;
        self.emit_label(&valid);
        Ok(())
    }

    fn coerce(&mut self, value: Value, target: &Type) -> Result<Value, CodegenError> {
        if &value.ty == target {
            return Ok(value);
        }
        match (&value.ty, target) {
            (Type::Null, Type::Pointer(_)) => {
                return Ok(Value {
                    repr: "null".to_owned(),
                    ty: target.clone(),
                });
            }
            (Type::Pointer(_), Type::Pointer(_)) => {
                return Ok(Value {
                    repr: value.repr,
                    ty: target.clone(),
                });
            }
            (Type::Array(_, Some(_)), Type::Array(_, None))
            | (Type::Array(_, _), Type::Pointer(_)) => {
                return Ok(Value {
                    repr: value.repr,
                    ty: target.clone(),
                });
            }
            (source, destination) if source.is_integer() && destination.is_integer() => {
                let source_info = source.integer_info().expect("integer type");
                let destination_info = destination.integer_info().expect("integer type");
                let from = llvm_type(source)?;
                let to = llvm_type(destination)?;
                if from == to {
                    return Ok(Value {
                        repr: value.repr,
                        ty: target.clone(),
                    });
                }
                let result = self.temp();
                let operation = if source_info.bits < destination_info.bits {
                    if source_info.signed {
                        "sext"
                    } else {
                        "zext"
                    }
                } else {
                    "trunc"
                };
                self.emit(format!(
                    "{result} = {operation} {from} {} to {to}",
                    value.repr
                ));
                return Ok(Value {
                    repr: result,
                    ty: target.clone(),
                });
            }
            (source, destination) if source.is_integer() && destination.is_float() => {
                let operation = if source.integer_info().is_some_and(|info| info.signed) {
                    "sitofp"
                } else {
                    "uitofp"
                };
                let result = self.temp();
                self.emit(format!(
                    "{result} = {operation} {} {} to {}",
                    llvm_type(source)?,
                    value.repr,
                    llvm_type(destination)?
                ));
                return Ok(Value {
                    repr: result,
                    ty: target.clone(),
                });
            }
            (Type::Float, Type::Double) => {
                let result = self.temp();
                self.emit(format!("{result} = fpext float {} to double", value.repr));
                return Ok(Value {
                    repr: result,
                    ty: Type::Double,
                });
            }
            _ => {}
        }
        Err(CodegenError::new(format!(
            "cannot lower conversion from `{}` to `{target}`",
            value.ty
        )))
    }

    fn index_to_i64(&mut self, value: Value) -> Result<Value, CodegenError> {
        self.coerce(value, &Type::Usize)
    }

    fn decay_array(&mut self, pointer: String, ty: &Type) -> Result<Value, CodegenError> {
        let Type::Array(_, Some(_)) = ty else {
            return Ok(Value {
                repr: pointer,
                ty: ty.clone(),
            });
        };
        let result = self.temp();
        self.emit(format!(
            "{result} = getelementptr inbounds {}, ptr {pointer}, i32 0, i32 0",
            llvm_type(ty)?
        ));
        Ok(Value {
            repr: result,
            ty: ty.clone(),
        })
    }

    fn emit_default_to_pointer(&mut self, pointer: &str, ty: &Type) -> Result<(), CodegenError> {
        match ty {
            Type::String => {
                let empty = self.strings.pointer("");
                self.emit(format!("store ptr {empty}, ptr {pointer}, align 8"));
            }
            Type::Structure(name) if needs_default_initialization(ty, self.structures) => {
                let result = self.temp();
                self.emit(format!(
                    "{result} = call {} @{}()",
                    llvm_type(ty)?,
                    structure_default_function(name)
                ));
                self.emit(format!(
                    "store {} {result}, ptr {pointer}, align {}",
                    llvm_type(ty)?,
                    memory_alignment(ty)
                ));
            }
            Type::Array(element, Some(size)) => {
                self.emit(format!(
                    "store {} zeroinitializer, ptr {pointer}, align {}",
                    llvm_type(ty)?,
                    memory_alignment(ty)
                ));
                if needs_default_initialization(element, self.structures) {
                    if *size > 4096 {
                        return Err(CodegenError::new("default initialization of arrays larger than 4096 elements is not implemented"));
                    }
                    for index in 0..*size {
                        let element_pointer = self.temp();
                        self.emit(format!("{element_pointer} = getelementptr inbounds {}, ptr {pointer}, i32 0, i64 {index}", llvm_type(ty)?));
                        self.emit_default_to_pointer(&element_pointer, element)?;
                    }
                }
            }
            _ => self.emit(format!(
                "store {} zeroinitializer, ptr {pointer}, align {}",
                llvm_type(ty)?,
                memory_alignment(ty)
            )),
        }
        Ok(())
    }
}

fn resolve_type_ref(
    reference: &TypeRef,
    namespace: &[String],
    semantic: &SemanticModel,
) -> Result<Type, CodegenError> {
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
            let full = resolve_semantic_decl_name(name, namespace, semantic)?;
            if semantic.symbols.structures.contains_key(&full) {
                Type::Structure(full)
            } else if semantic.symbols.enums.contains_key(&full) {
                Type::Enum(full)
            } else {
                return Err(CodegenError::new(format!(
                    "unknown native value type `{name}`"
                )));
            }
        }
    };
    for _ in 0..reference.pointer_depth {
        ty = Type::Pointer(Box::new(ty));
    }
    for dimension in reference.array_dimensions.iter().rev() {
        let length = match dimension {
            None => None,
            Some(expression) => {
                let value = match &expression.kind {
                    ExpressionKind::Literal(Literal::Integer(value)) => parse_integer(value)?,
                    _ => {
                        return Err(CodegenError::new(
                            "native arrays require literal dimensions",
                        ))
                    }
                };
                if value == 0 || value > i64::MAX as u128 {
                    return Err(CodegenError::new(
                        "fixed array length must be between 1 and isize::MAX",
                    ));
                }
                Some(
                    usize::try_from(value)
                        .map_err(|_| CodegenError::new("array dimension is too large"))?,
                )
            }
        };
        ty = Type::Array(Box::new(ty), length);
    }
    Ok(ty)
}

fn resolve_semantic_decl_name(
    name: &str,
    namespace: &[String],
    semantic: &SemanticModel,
) -> Result<String, CodegenError> {
    if name.contains("::") {
        return Ok(name.to_owned());
    }
    for length in (0..=namespace.len()).rev() {
        let candidate = qualify(&namespace[..length], name);
        if semantic.symbols.structures.contains_key(&candidate)
            || semantic.symbols.enums.contains_key(&candidate)
            || semantic.symbols.interfaces.contains_key(&candidate)
        {
            return Ok(candidate);
        }
    }
    Err(CodegenError::new(format!(
        "unknown type `{name}` during code generation"
    )))
}

fn resolve_decl_name<T>(
    name: &str,
    namespace: &[String],
    declarations: &HashMap<String, T>,
) -> Option<String> {
    if name.contains("::") {
        return declarations.contains_key(name).then(|| name.to_owned());
    }
    for length in (0..=namespace.len()).rev() {
        let candidate = qualify(&namespace[..length], name);
        if declarations.contains_key(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn resolve_structure_name(
    name: &str,
    namespace: &[String],
    structures: &HashMap<String, StructureInfo>,
) -> Option<String> {
    resolve_decl_name(name, namespace, structures)
}

fn llvm_type(ty: &Type) -> Result<String, CodegenError> {
    Ok(match ty {
        Type::Void => "void".to_owned(),
        Type::Null => return Err(CodegenError::new("`nullptr` requires a pointer context")),
        Type::Bool => "i1".to_owned(),
        Type::Char | Type::Int | Type::I32 | Type::U32 => "i32".to_owned(),
        Type::Byte | Type::I8 | Type::U8 => "i8".to_owned(),
        Type::I16 | Type::U16 => "i16".to_owned(),
        Type::I64 | Type::U64 | Type::Usize => "i64".to_owned(),
        Type::Float => "float".to_owned(),
        Type::Double => "double".to_owned(),
        Type::String | Type::Pointer(_) => "ptr".to_owned(),
        Type::Array(element, Some(length)) => format!("[{length} x {}]", llvm_type(element)?),
        Type::Array(_, None) => "ptr".to_owned(),
        Type::Structure(name) => structure_type_name(name),
        Type::Enum(_) => "i32".to_owned(),
        Type::Interface(name) => {
            return Err(CodegenError::new(format!(
                "interface `{name}` has no native value representation"
            )))
        }
    })
}

fn zero_value(ty: &Type) -> Result<&'static str, CodegenError> {
    Ok(match ty {
        Type::Void => return Err(CodegenError::new("cannot initialize a global `void` value")),
        Type::Pointer(_) | Type::String => "null",
        Type::Float | Type::Double => "0.0",
        Type::Array(_, _) | Type::Structure(_) => "zeroinitializer",
        _ => "0",
    })
}

fn alignment(ty: &Type) -> usize {
    match ty {
        Type::Bool | Type::I8 | Type::U8 | Type::Byte => 1,
        Type::I16 | Type::U16 => 2,
        Type::Float => 4,
        Type::I64 | Type::U64 | Type::Usize | Type::Double | Type::String | Type::Pointer(_) => 8,
        Type::Array(element, Some(_)) => alignment(element),
        Type::Array(_, None) => 8,
        Type::Structure(_) => 8,
        _ => 4,
    }
}

fn type_layout(
    ty: &Type,
    structures: &HashMap<String, StructureInfo>,
) -> Result<(usize, usize), CodegenError> {
    let scalar = match ty {
        Type::Bool | Type::Byte | Type::I8 | Type::U8 => Some((1, 1)),
        Type::I16 | Type::U16 => Some((2, 2)),
        Type::Char | Type::Int | Type::I32 | Type::U32 | Type::Float | Type::Enum(_) => {
            Some((4, 4))
        }
        Type::I64 | Type::U64 | Type::Usize | Type::Double | Type::String | Type::Pointer(_) => {
            Some((8, 8))
        }
        Type::Array(_, None) => Some((8, 8)),
        _ => None,
    };
    if let Some(layout) = scalar {
        return Ok(layout);
    }
    match ty {
        Type::Array(element, Some(length)) => {
            let (element_size, element_alignment) = type_layout(element, structures)?;
            let stride = align_to(element_size, element_alignment)?;
            let size = stride.checked_mul(*length).ok_or_else(|| {
                CodegenError::new("array size overflows the target address space")
            })?;
            Ok((size, element_alignment))
        }
        Type::Structure(name) => {
            let structure = structures
                .get(name)
                .ok_or_else(|| CodegenError::new(format!("missing formation layout `{name}`")))?;
            let mut offset = 0usize;
            let mut structure_alignment = 1usize;
            for (_, field_type, _, _) in &structure.fields {
                let (field_size, field_alignment) = type_layout(field_type, structures)?;
                offset = align_to(offset, field_alignment)?;
                offset = offset.checked_add(field_size).ok_or_else(|| {
                    CodegenError::new("formation size overflows the target address space")
                })?;
                structure_alignment = structure_alignment.max(field_alignment);
            }
            Ok((align_to(offset, structure_alignment)?, structure_alignment))
        }
        Type::Void | Type::Null => Err(CodegenError::new(format!(
            "type `{ty}` does not have object storage"
        ))),
        Type::Interface(name) => Err(CodegenError::new(format!(
            "interface `{name}` has no object layout"
        ))),
        _ => unreachable!("scalar types were handled above"),
    }
}

fn align_to(value: usize, alignment: usize) -> Result<usize, CodegenError> {
    value
        .checked_add(alignment - 1)
        .map(|value| value / alignment * alignment)
        .ok_or_else(|| CodegenError::new("object layout overflows the target address space"))
}

/// Use conservative alignments for aggregate accesses because a nested structure can have a
/// smaller ABI alignment than its enclosing structure. Allocations still use `alignment`.
fn memory_alignment(ty: &Type) -> usize {
    match ty {
        Type::Structure(_) | Type::Array(_, Some(_)) => 1,
        Type::Array(_, None) => 8,
        _ => alignment(ty),
    }
}

fn common_type(left: &Type, right: &Type) -> Option<Type> {
    if left == right {
        return Some(left.clone());
    }
    if left.conversion_cost_to(right).is_some() {
        Some(right.clone())
    } else if right.conversion_cost_to(left).is_some() {
        Some(left.clone())
    } else {
        None
    }
}

fn comparison_predicate(operator: BinaryOperator, ty: &Type) -> Result<&'static str, CodegenError> {
    let signed = ty.integer_info().is_some_and(|info| info.signed);
    Ok(match operator {
        BinaryOperator::Equal => {
            if ty.is_float() {
                "oeq"
            } else {
                "eq"
            }
        }
        BinaryOperator::NotEqual => {
            if ty.is_float() {
                "one"
            } else {
                "ne"
            }
        }
        BinaryOperator::Less if ty.is_float() => "olt",
        BinaryOperator::Less if signed => "slt",
        BinaryOperator::Less => "ult",
        BinaryOperator::LessEqual if ty.is_float() => "ole",
        BinaryOperator::LessEqual if signed => "sle",
        BinaryOperator::LessEqual => "ule",
        BinaryOperator::Greater if ty.is_float() => "ogt",
        BinaryOperator::Greater if signed => "sgt",
        BinaryOperator::Greater => "ugt",
        BinaryOperator::GreaterEqual if ty.is_float() => "oge",
        BinaryOperator::GreaterEqual if signed => "sge",
        BinaryOperator::GreaterEqual => "uge",
        _ => return Err(CodegenError::new("not a comparison operator")),
    })
}

fn assignment_binary(operator: AssignmentOperator) -> BinaryOperator {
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

fn parse_integer(value: &str) -> Result<u128, CodegenError> {
    let value = value.replace('_', "");
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        u128::from_str_radix(hex, 16).map_err(|_| CodegenError::new("integer literal is too large"))
    } else if let Some(binary) = value
        .strip_prefix("0b")
        .or_else(|| value.strip_prefix("0B"))
    {
        u128::from_str_radix(binary, 2)
            .map_err(|_| CodegenError::new("integer literal is too large"))
    } else {
        value
            .parse::<u128>()
            .map_err(|_| CodegenError::new("integer literal is too large"))
    }
}

fn scan_format(ty: &Type) -> Result<&'static str, CodegenError> {
    Ok(match ty {
        Type::Byte | Type::U8 => "%hhu",
        Type::I8 => "%hhd",
        Type::I16 => "%hd",
        Type::U16 => "%hu",
        Type::Int | Type::I32 => "%d",
        Type::U32 => "%u",
        Type::I64 => "%lld",
        Type::U64 => "%llu",
        Type::Usize => "%lu",
        Type::Float => "%f",
        Type::Double => "%lf",
        _ => return Err(CodegenError::new(format!("no input parser for `{ty}`"))),
    })
}

fn structure_type_name(name: &str) -> String {
    format!("%wpp.struct.{}", encode_name(name))
}

fn structure_default_function(name: &str) -> String {
    format!("_wpp_default.{}", encode_name(name))
}

fn global_name(name: &str) -> String {
    format!("_wpp_global.{}", encode_name(name))
}

fn function_name(function: &FunctionSymbol, owner: Option<&str>) -> String {
    if owner.is_none() && function.name == "main" && function.parameter_types.is_empty() {
        return "@main".to_owned();
    }
    let full_name = owner.map_or_else(
        || function.name.clone(),
        |owner| format!("{owner}::{}", function.name),
    );
    let parameters = if function.parameter_types.is_empty() {
        "void".to_owned()
    } else {
        function
            .parameter_types
            .iter()
            .map(type_mangle)
            .collect::<Vec<_>>()
            .join("_")
    };
    format!("@_wpp_fn.{}.{}", encode_name(&full_name), parameters)
}

fn type_mangle(ty: &Type) -> String {
    match ty {
        Type::Void => "v".to_owned(),
        Type::Null => "null".to_owned(),
        Type::Bool => "b".to_owned(),
        Type::Char => "c".to_owned(),
        Type::Byte => "by".to_owned(),
        Type::Int => "i".to_owned(),
        Type::I8 => "i8".to_owned(),
        Type::I16 => "i16".to_owned(),
        Type::I32 => "i32".to_owned(),
        Type::I64 => "i64".to_owned(),
        Type::U8 => "u8".to_owned(),
        Type::U16 => "u16".to_owned(),
        Type::U32 => "u32".to_owned(),
        Type::U64 => "u64".to_owned(),
        Type::Usize => "uz".to_owned(),
        Type::Float => "f".to_owned(),
        Type::Double => "d".to_owned(),
        Type::String => "str".to_owned(),
        Type::Pointer(inner) => format!("p{}", type_mangle(inner)),
        Type::Array(inner, size) => format!(
            "a{}_{}",
            size.map_or_else(|| "n".to_owned(), |n| n.to_string()),
            type_mangle(inner)
        ),
        Type::Structure(name) => format!("s{}", encode_name(name)),
        Type::Enum(name) => format!("e{}", encode_name(name)),
        Type::Interface(name) => format!("c{}", encode_name(name)),
    }
}

fn encode_name(name: &str) -> String {
    name.as_bytes()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect()
}

fn qualify(namespace: &[String], name: &str) -> String {
    if namespace.is_empty() {
        name.to_owned()
    } else {
        format!("{}::{name}", namespace.join("::"))
    }
}

fn llvm_bytes(bytes: &[u8]) -> String {
    let mut output = String::new();
    for byte in bytes {
        if (0x20..=0x7e).contains(byte) && *byte != b'"' && *byte != b'\\' {
            output.push(*byte as char);
        } else {
            output.push_str(&format!("\\{byte:02X}"));
        }
    }
    output
}

fn needs_default_initialization(ty: &Type, structures: &HashMap<String, StructureInfo>) -> bool {
    match ty {
        Type::String => true,
        Type::Array(element, Some(length)) => {
            *length > 0 && needs_default_initialization(element, structures)
        }
        Type::Structure(name) => structures.get(name).is_some_and(|structure| {
            structure
                .fields
                .iter()
                .any(|(_, field_type, _, initializer)| {
                    initializer.is_some() || needs_default_initialization(field_type, structures)
                })
        }),
        _ => false,
    }
}

fn runtime_ir() -> RuntimeIr {
    RuntimeIr {
        declarations: r#"@stdin = external global ptr
declare i32 @printf(ptr, ...)
declare i32 @scanf(ptr, ...)
declare i32 @putchar(i32)
declare i32 @puts(ptr)
declare i64 @strlen(ptr)
declare ptr @malloc(i64)
declare void @free(ptr)
declare ptr @memcpy(ptr, ptr, i64)
declare i32 @strcmp(ptr, ptr)
declare i64 @getline(ptr, ptr, ptr)
declare ptr @setlocale(i32, ptr)
declare void @exit(i32) noreturn

@.wpp.runtime.error = private unnamed_addr constant [17 x i8] c"wpp: input error\00", align 1
@.wpp.runtime.allocation.error = private unnamed_addr constant [22 x i8] c"wpp: allocation error\00", align 1
@.wpp.runtime.bounds.error = private unnamed_addr constant [31 x i8] c"wpp: array index out of bounds\00", align 1
"#
        .to_owned(),
        functions: r#"define internal void @wpp_input_error() noreturn {
entry:
  %message = getelementptr inbounds [17 x i8], ptr @.wpp.runtime.error, i64 0, i64 0
  call i32 @puts(ptr %message)
  call void @exit(i32 1)
  unreachable
}

define internal void @wpp_allocation_error() noreturn {
entry:
  %message = getelementptr inbounds [22 x i8], ptr @.wpp.runtime.allocation.error, i64 0, i64 0
  call i32 @puts(ptr %message)
  call void @exit(i32 1)
  unreachable
}

define internal void @wpp_bounds_error() noreturn {
entry:
  %message = getelementptr inbounds [31 x i8], ptr @.wpp.runtime.bounds.error, i64 0, i64 0
  call i32 @puts(ptr %message)
  call void @exit(i32 1)
  unreachable
}

define internal ptr @wpp_claim(i64 %size) {
entry:
  %is.zero = icmp eq i64 %size, 0
  %too.large = icmp ugt i64 %size, 9223372036854775807
  %invalid.size = or i1 %is.zero, %too.large
  br i1 %invalid.size, label %allocation.fail, label %allocation.try
allocation.try:
  %memory = call ptr @malloc(i64 %size)
  %failed = icmp eq ptr %memory, null
  br i1 %failed, label %allocation.fail, label %allocation.success
allocation.fail:
  call void @wpp_allocation_error()
  unreachable
allocation.success:
  ret ptr %memory
}

define internal void @wpp_release(ptr %memory) {
entry:
  call void @free(ptr %memory)
  ret void
}

define internal ptr @wpp_concat(ptr %left, ptr %right) {
entry:
  %left.length = call i64 @strlen(ptr %left)
  %right.length = call i64 @strlen(ptr %right)
  %total.without.zero = add i64 %left.length, %right.length
  %total = add i64 %total.without.zero, 1
  %buffer = call ptr @malloc(i64 %total)
  %left.copy = call ptr @memcpy(ptr %buffer, ptr %left, i64 %left.length)
  %right.pointer = getelementptr inbounds i8, ptr %buffer, i64 %left.length
  %right.copy = call ptr @memcpy(ptr %right.pointer, ptr %right, i64 %right.length)
  %terminator.pointer = getelementptr inbounds i8, ptr %buffer, i64 %total.without.zero
  store i8 0, ptr %terminator.pointer, align 1
  ret ptr %buffer
}

define internal void @wpp_receive_string(ptr %destination) {
entry:
  %line.pointer = alloca ptr, align 8
  %capacity = alloca i64, align 8
  store ptr null, ptr %line.pointer, align 8
  store i64 0, ptr %capacity, align 8
  %input = load ptr, ptr @stdin, align 8
  %length = call i64 @getline(ptr %line.pointer, ptr %capacity, ptr %input)
  %failed = icmp slt i64 %length, 0
  br i1 %failed, label %input.fail, label %input.read
input.fail:
  call void @wpp_input_error()
  unreachable
input.read:
  %line = load ptr, ptr %line.pointer, align 8
  %has.character = icmp sgt i64 %length, 0
  br i1 %has.character, label %input.check.newline, label %input.assign
input.check.newline:
  %last.index = sub i64 %length, 1
  %last.pointer = getelementptr inbounds i8, ptr %line, i64 %last.index
  %last.byte = load i8, ptr %last.pointer, align 1
  %is.newline = icmp eq i8 %last.byte, 10
  br i1 %is.newline, label %input.strip.newline, label %input.assign
input.strip.newline:
  store i8 0, ptr %last.pointer, align 1
  br label %input.assign
input.assign:
  store ptr %line, ptr %destination, align 8
  ret void
}

define internal void @wpp_print_char(i32 %scalar) {
entry:
  %is.one = icmp ule i32 %scalar, 127
  br i1 %is.one, label %char.one, label %char.check.two
char.one:
  %one.printed = call i32 @putchar(i32 %scalar)
  ret void
char.check.two:
  %is.two = icmp ule i32 %scalar, 2047
  br i1 %is.two, label %char.two, label %char.check.three
char.two:
  %two.high.shift = lshr i32 %scalar, 6
  %two.first = or i32 %two.high.shift, 192
  %two.low.mask = and i32 %scalar, 63
  %two.second = or i32 %two.low.mask, 128
  %two.print.first = call i32 @putchar(i32 %two.first)
  %two.print.second = call i32 @putchar(i32 %two.second)
  ret void
char.check.three:
  %is.three = icmp ule i32 %scalar, 65535
  br i1 %is.three, label %char.three, label %char.four
char.three:
  %three.high.shift = lshr i32 %scalar, 12
  %three.first = or i32 %three.high.shift, 224
  %three.middle.shift = lshr i32 %scalar, 6
  %three.middle.mask = and i32 %three.middle.shift, 63
  %three.second = or i32 %three.middle.mask, 128
  %three.low.mask = and i32 %scalar, 63
  %three.third = or i32 %three.low.mask, 128
  %three.print.first = call i32 @putchar(i32 %three.first)
  %three.print.second = call i32 @putchar(i32 %three.second)
  %three.print.third = call i32 @putchar(i32 %three.third)
  ret void
char.four:
  %four.high.shift = lshr i32 %scalar, 18
  %four.first = or i32 %four.high.shift, 240
  %four.second.shift = lshr i32 %scalar, 12
  %four.second.mask = and i32 %four.second.shift, 63
  %four.second = or i32 %four.second.mask, 128
  %four.third.shift = lshr i32 %scalar, 6
  %four.third.mask = and i32 %four.third.shift, 63
  %four.third = or i32 %four.third.mask, 128
  %four.low.mask = and i32 %scalar, 63
  %four.fourth = or i32 %four.low.mask, 128
  %four.print.first = call i32 @putchar(i32 %four.first)
  %four.print.second = call i32 @putchar(i32 %four.second)
  %four.print.third = call i32 @putchar(i32 %four.third)
  %four.print.fourth = call i32 @putchar(i32 %four.fourth)
  ret void
}
"#
        .to_owned(),
    }
}

struct RuntimeIr {
    declarations: String,
    functions: String,
}
