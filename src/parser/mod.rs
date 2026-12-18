use std::fmt;

use crate::ast::{
    AccessModifier, AssignmentOperator, BinaryOperator, Block, Declaration, EnumDecl, EnumVariant,
    Expression, ExpressionKind, ForInitializer, FormationDecl, FormationMember, FunctionDecl,
    ImportDecl, ImportPath, InterfaceDecl, Literal, NamespaceDecl, Parameter, Program, Statement,
    StatementKind, TypeKind, TypeRef, UnaryOperator, VariableDecl,
};
use crate::lexer::token::{Keyword, LexedSource, Operator, Position, Span, Token, TokenKind};
use crate::lexer::{lex_named, LexError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub filename: String,
    pub message: String,
    pub span: Span,
    pub source_line: Option<String>,
    caret_prefix: Option<String>,
}

impl ParseError {
    fn new(filename: &str, source: Option<&str>, span: Span, message: impl Into<String>) -> Self {
        let (source_line, caret_prefix) = source
            .map(|source| diagnostic_excerpt(source, span.start.offset))
            .map_or((None, None), |(line, caret)| (Some(line), Some(caret)));
        Self {
            filename: filename.to_owned(),
            message: message.into(),
            span,
            source_line,
            caret_prefix,
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: error: {}",
            self.filename, self.span.start.line, self.span.start.column, self.message
        )?;
        if let (Some(line), Some(caret)) = (&self.source_line, &self.caret_prefix) {
            write!(f, "\n  {line}\n  {caret}^")?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug)]
pub enum FrontendError {
    Lex(LexError),
    Parse(ParseError),
}

impl fmt::Display for FrontendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lex(error) => error.fmt(f),
            Self::Parse(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for FrontendError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Lex(error) => Some(error),
            Self::Parse(error) => Some(error),
        }
    }
}

pub fn parse(source: &str) -> Result<Program, FrontendError> {
    parse_named("<memory>", source)
}

pub fn parse_named(filename: &str, source: &str) -> Result<Program, FrontendError> {
    let LexedSource { tokens, .. } = lex_named(filename, source).map_err(FrontendError::Lex)?;
    parse_tokens_inner(filename, Some(source), tokens).map_err(FrontendError::Parse)
}

pub fn parse_tokens(filename: &str, tokens: Vec<Token>) -> Result<Program, ParseError> {
    parse_tokens_inner(filename, None, tokens)
}

fn parse_tokens_inner(
    filename: &str,
    source: Option<&str>,
    tokens: Vec<Token>,
) -> Result<Program, ParseError> {
    Parser::new(filename, source, tokens).parse_program()
}

fn diagnostic_excerpt(source: &str, offset: usize) -> (String, String) {
    let mut offset = offset.min(source.len());
    while !source.is_char_boundary(offset) {
        offset -= 1;
    }
    let prefix = &source[..offset];
    let line_start = prefix
        .char_indices()
        .filter(|(_, ch)| matches!(*ch, '\n' | '\r'))
        .map(|(i, ch)| i + ch.len_utf8())
        .last()
        .unwrap_or(0);
    let suffix = &source[offset..];
    let line_end = suffix
        .char_indices()
        .find(|(_, ch)| matches!(*ch, '\n' | '\r'))
        .map_or(source.len(), |(i, _)| offset + i);
    let line = source[line_start..line_end].to_owned();
    let caret = source[line_start..offset]
        .chars()
        .map(|ch| if ch == '\t' { '\t' } else { ' ' })
        .collect();
    (line, caret)
}

struct Parser {
    filename: String,
    source: Option<String>,
    tokens: Vec<Token>,
    cursor: usize,
    last_span: Option<Span>,
}

impl Parser {
    fn new(filename: &str, source: Option<&str>, tokens: Vec<Token>) -> Self {
        Self {
            filename: filename.to_owned(),
            source: source.map(str::to_owned),
            tokens,
            cursor: 0,
            last_span: None,
        }
    }

    fn parse_program(mut self) -> Result<Program, ParseError> {
        let start = self.current_span().start;
        let mut imports = Vec::new();
        while self.check_keyword(Keyword::Muster) {
            imports.push(self.parse_import()?);
        }
        let mut declarations = Vec::new();
        while !self.at_end() {
            if self.check_keyword(Keyword::Muster) {
                return Err(self.error_here("imports must appear before declarations"));
            }
            declarations.push(self.parse_declaration()?);
        }
        Ok(Program {
            imports,
            declarations,
            span: Span {
                start,
                end: self.current_span().end,
            },
        })
    }

    fn parse_import(&mut self) -> Result<ImportDecl, ParseError> {
        let start = self.expect_keyword(Keyword::Muster)?.start;
        let path = if matches!(
            self.peek().map(|t| &t.kind),
            Some(TokenKind::StringLiteral(_))
        ) {
            match self.advance().expect("peeked string exists").kind {
                TokenKind::StringLiteral(path) => ImportPath::File(path),
                _ => unreachable!(),
            }
        } else {
            self.expect_operator(Operator::Less, "before module path")?;
            let mut segments = vec![self.expect_identifier("in module path")?];
            while self.take_operator(Operator::Slash).is_some() {
                segments.push(self.expect_identifier("after `/` in module path")?);
            }
            self.expect_operator(Operator::Greater, "after module path")?;
            ImportPath::Module(segments)
        };
        let end = self
            .expect_operator(Operator::Semicolon, "after import")?
            .end;
        Ok(ImportDecl {
            path,
            span: Span { start, end },
        })
    }

    fn parse_declaration(&mut self) -> Result<Declaration, ParseError> {
        if self.check_keyword(Keyword::Formation) {
            return self.parse_formation().map(Declaration::Formation);
        }
        if self.check_keyword(Keyword::Interface) {
            return self.parse_interface().map(Declaration::Interface);
        }
        if self.check_keyword(Keyword::Enum) {
            return self.parse_enum().map(Declaration::Enum);
        }
        if self.check_keyword(Keyword::Namespace) {
            return self.parse_namespace().map(Declaration::Namespace);
        }
        self.parse_typed_declaration(true, true, true)
    }

    fn parse_typed_declaration(
        &mut self,
        allow_variable: bool,
        allow_prototype: bool,
        require_semicolon: bool,
    ) -> Result<Declaration, ParseError> {
        let start = self.current_span().start;
        let is_constant = self.take_keyword(Keyword::Constant).is_some();
        let ty = self.parse_type(true)?;
        let name = self.expect_identifier("as declaration name")?;
        if self.check_operator(Operator::LeftParen) {
            if is_constant {
                return Err(self.error_here("`constant` can only qualify a variable"));
            }
            let parameters = self.parse_parameters()?;
            let body = if self.check_operator(Operator::LeftBrace) {
                Some(self.parse_block()?)
            } else if allow_prototype {
                self.expect_operator(Operator::Semicolon, "after function prototype")?;
                None
            } else {
                return Err(self.error_here("expected a function body"));
            };
            let end = body
                .as_ref()
                .map_or_else(|| self.previous_span().end, |b| b.span.end);
            return Ok(Declaration::Function(FunctionDecl {
                name,
                return_type: ty,
                parameters,
                body,
                span: Span { start, end },
            }));
        }
        if !allow_variable {
            return Err(self.error_here("expected an interface method declaration"));
        }
        if ty.kind == TypeKind::Void && ty.pointer_depth == 0 {
            return Err(self.error_at(ty.span, "variables cannot have type `void`"));
        }
        let dimensions = self.parse_array_dimensions(false)?;
        let mut ty = ty;
        ty.array_dimensions = dimensions;
        if ty.array_dimensions.len() > 0 {
            ty.span.end = self.previous_span().end;
        }
        let initializer = if self.take_operator(Operator::Equal).is_some() {
            Some(self.parse_expression(2)?)
        } else {
            None
        };
        if is_constant && initializer.is_none() {
            return Err(self.error_here(format!("constant `{name}` requires an initializer")));
        }
        let end = if require_semicolon {
            self.expect_operator(Operator::Semicolon, "after variable declaration")?
                .end
        } else {
            self.previous_span().end
        };
        Ok(Declaration::Variable(VariableDecl {
            name,
            ty,
            is_constant,
            initializer,
            span: Span { start, end },
        }))
    }

    fn parse_parameters(&mut self) -> Result<Vec<Parameter>, ParseError> {
        self.expect_operator(Operator::LeftParen, "before parameter list")?;
        let mut parameters = Vec::new();
        if !self.check_operator(Operator::RightParen) {
            loop {
                let start = self.current_span().start;
                let mut ty = self.parse_type(false)?;
                if ty.kind == TypeKind::Void && ty.pointer_depth == 0 {
                    return Err(self.error_at(ty.span, "parameters cannot have type `void`"));
                }
                let name = self.expect_identifier("as parameter name")?;
                ty.array_dimensions = self.parse_array_dimensions(true)?;
                let end = self.previous_span().end;
                parameters.push(Parameter {
                    name,
                    ty,
                    span: Span { start, end },
                });
                if self.take_operator(Operator::Comma).is_none() {
                    break;
                }
                if self.check_operator(Operator::RightParen) {
                    return Err(self.error_here("expected a parameter after `,`"));
                }
            }
        }
        self.expect_operator(Operator::RightParen, "after parameter list")?;
        Ok(parameters)
    }

    fn parse_type(&mut self, allow_void: bool) -> Result<TypeRef, ParseError> {
        let token = self.peek().ok_or_else(|| self.expected_error("a type"))?;
        let start = token.span.start;
        let kind = match &token.kind {
            TokenKind::Identifier(_) => TypeKind::Named(self.parse_qualified_identifier()?),
            TokenKind::Keyword(keyword) => {
                let kind = match keyword {
                    Keyword::Void if allow_void => TypeKind::Void,
                    Keyword::Void => {
                        return Err(self.error_here("`void` is only valid as a return type"))
                    }
                    Keyword::Bool => TypeKind::Bool,
                    Keyword::Char => TypeKind::Char,
                    Keyword::Byte => TypeKind::Byte,
                    Keyword::Int => TypeKind::Int,
                    Keyword::I8 => TypeKind::I8,
                    Keyword::I16 => TypeKind::I16,
                    Keyword::I32 => TypeKind::I32,
                    Keyword::I64 => TypeKind::I64,
                    Keyword::U8 => TypeKind::U8,
                    Keyword::U16 => TypeKind::U16,
                    Keyword::U32 => TypeKind::U32,
                    Keyword::U64 => TypeKind::U64,
                    Keyword::Usize => TypeKind::Usize,
                    Keyword::Float => TypeKind::Float,
                    Keyword::Double => TypeKind::Double,
                    Keyword::String => TypeKind::String,
                    other => {
                        return Err(self.error_here(format!(
                            "expected a type, found keyword `{}`",
                            other.spelling()
                        )))
                    }
                };
                self.advance();
                kind
            }
            other => return Err(self.error_here(format!("expected a type, found {other}"))),
        };
        let mut pointer_depth = 0u8;
        while self.take_operator(Operator::Star).is_some() {
            pointer_depth = pointer_depth
                .checked_add(1)
                .ok_or_else(|| self.error_here("pointer type is too deeply nested"))?;
        }
        let end = self.previous_span().end;
        Ok(TypeRef {
            kind,
            pointer_depth,
            array_dimensions: Vec::new(),
            span: Span { start, end },
        })
    }

    fn parse_array_dimensions(
        &mut self,
        allow_unsized: bool,
    ) -> Result<Vec<Option<Expression>>, ParseError> {
        let mut dimensions = Vec::new();
        while self.take_operator(Operator::LeftBracket).is_some() {
            if self.check_operator(Operator::RightBracket) {
                if !allow_unsized {
                    return Err(self.error_here("array declarations require a size"));
                }
                dimensions.push(None);
            } else {
                dimensions.push(Some(self.parse_expression(0)?));
            }
            self.expect_operator(Operator::RightBracket, "after array dimension")?;
        }
        Ok(dimensions)
    }

    fn parse_formation(&mut self) -> Result<FormationDecl, ParseError> {
        let start = self.expect_keyword(Keyword::Formation)?.start;
        let name = self.expect_identifier("as formation name")?;
        let mut implements = Vec::new();
        if self.take_operator(Operator::Colon).is_some() {
            implements.push(self.parse_qualified_identifier()?);
            while self.take_operator(Operator::Comma).is_some() {
                implements.push(self.parse_qualified_identifier()?);
            }
        }
        self.expect_operator(Operator::LeftBrace, "before formation members")?;
        let mut members = Vec::new();
        while !self.check_operator(Operator::RightBrace) {
            if self.at_end() {
                return Err(self.error_here("expected `}` to close formation"));
            }
            if let Some(access) = self.parse_access_label()? {
                members.push(access);
            } else if self.check_keyword(Keyword::Formation)
                || self.check_keyword(Keyword::Namespace)
            {
                return Err(
                    self.error_here("nested formations and namespaces are not allowed here")
                );
            } else {
                let declaration = self.parse_typed_declaration(true, true, true)?;
                match declaration {
                    Declaration::Function(method) => members.push(FormationMember::Method(method)),
                    Declaration::Variable(field) => members.push(FormationMember::Field(field)),
                    _ => return Err(self.error_here("expected a field or method in formation")),
                }
            }
        }
        self.expect_operator(Operator::RightBrace, "after formation members")?;
        let end = self
            .expect_operator(Operator::Semicolon, "after formation declaration")?
            .end;
        Ok(FormationDecl {
            name,
            implements,
            members,
            span: Span { start, end },
        })
    }

    fn parse_access_label(&mut self) -> Result<Option<FormationMember>, ParseError> {
        let access = match self.peek().map(|t| &t.kind) {
            Some(TokenKind::Keyword(Keyword::Expose))
                if self.peek_n_is_operator(Operator::Colon) =>
            {
                Some(AccessModifier::Expose)
            }
            Some(TokenKind::Keyword(Keyword::Conceal))
                if self.peek_n_is_operator(Operator::Colon) =>
            {
                Some(AccessModifier::Conceal)
            }
            _ => None,
        };
        let Some(access) = access else {
            return Ok(None);
        };
        let start = self.advance().expect("access keyword exists").span.start;
        let end = self
            .expect_operator(Operator::Colon, "after access label")?
            .end;
        Ok(Some(FormationMember::AccessLabel(
            access,
            Span { start, end },
        )))
    }

    fn parse_interface(&mut self) -> Result<InterfaceDecl, ParseError> {
        let start = self.expect_keyword(Keyword::Interface)?.start;
        let name = self.expect_identifier("as interface name")?;
        self.expect_operator(Operator::LeftBrace, "before interface methods")?;
        let mut methods = Vec::new();
        while !self.check_operator(Operator::RightBrace) {
            if self.at_end() {
                return Err(self.error_here("expected `}` to close interface"));
            }
            let declaration = self.parse_typed_declaration(false, true, true)?;
            let Declaration::Function(method) = declaration else {
                return Err(self.error_here("interfaces can only declare methods"));
            };
            if method.body.is_some() {
                return Err(self.error_at(method.span, "interface methods must be prototypes"));
            }
            methods.push(method);
        }
        self.expect_operator(Operator::RightBrace, "after interface methods")?;
        let end = self
            .expect_operator(Operator::Semicolon, "after interface declaration")?
            .end;
        Ok(InterfaceDecl {
            name,
            methods,
            span: Span { start, end },
        })
    }

    fn parse_enum(&mut self) -> Result<EnumDecl, ParseError> {
        let start = self.expect_keyword(Keyword::Enum)?.start;
        let name = self.expect_identifier("as enum name")?;
        self.expect_operator(Operator::LeftBrace, "before enum variants")?;
        let mut variants = Vec::new();
        if !self.check_operator(Operator::RightBrace) {
            loop {
                let token = self
                    .peek()
                    .ok_or_else(|| self.expected_error("an enum variant"))?;
                let span_start = token.span.start;
                let variant = self.expect_identifier("as enum variant")?;
                let span = Span {
                    start: span_start,
                    end: self.previous_span().end,
                };
                variants.push(EnumVariant {
                    name: variant,
                    span,
                });
                if self.take_operator(Operator::Comma).is_none() {
                    break;
                }
                if self.check_operator(Operator::RightBrace) {
                    break;
                }
            }
        }
        self.expect_operator(Operator::RightBrace, "after enum variants")?;
        let end = self
            .expect_operator(Operator::Semicolon, "after enum declaration")?
            .end;
        Ok(EnumDecl {
            name,
            variants,
            span: Span { start, end },
        })
    }

    fn parse_namespace(&mut self) -> Result<NamespaceDecl, ParseError> {
        let start = self.expect_keyword(Keyword::Namespace)?.start;
        let name = self.expect_identifier("as namespace name")?;
        self.expect_operator(Operator::LeftBrace, "before namespace declarations")?;
        let mut declarations = Vec::new();
        while !self.check_operator(Operator::RightBrace) {
            if self.at_end() {
                return Err(self.error_here("expected `}` to close namespace"));
            }
            declarations.push(self.parse_declaration()?);
        }
        let end = self
            .expect_operator(Operator::RightBrace, "after namespace declarations")?
            .end;
        Ok(NamespaceDecl {
            name,
            declarations,
            span: Span { start, end },
        })
    }

    fn parse_block(&mut self) -> Result<Block, ParseError> {
        let start = self
            .expect_operator(Operator::LeftBrace, "to begin block")?
            .start;
        let mut statements = Vec::new();
        while !self.check_operator(Operator::RightBrace) {
            if self.at_end() {
                return Err(self.error_here("expected `}` before end of file to close block"));
            }
            statements.push(self.parse_statement()?);
        }
        let end = self
            .expect_operator(Operator::RightBrace, "after block statements")?
            .end;
        Ok(Block {
            statements,
            span: Span { start, end },
        })
    }

    fn parse_statement(&mut self) -> Result<Statement, ParseError> {
        if self.check_operator(Operator::LeftBrace) {
            let block = self.parse_block()?;
            return Ok(Statement {
                span: block.span,
                kind: StatementKind::Block(block),
            });
        }
        if let Some(span) = self.take_operator(Operator::Semicolon) {
            return Ok(Statement {
                kind: StatementKind::Empty,
                span,
            });
        }
        if self.check_keyword(Keyword::Front) {
            return self.parse_if_statement();
        }
        if self.check_keyword(Keyword::Hold) {
            return self.parse_while_statement();
        }
        if self.check_keyword(Keyword::March) {
            return self.parse_for_statement();
        }
        if let Some(start) = self.take_keyword(Keyword::Unsafe) {
            let block = self.parse_block()?;
            return Ok(Statement {
                span: Span {
                    start: start.start,
                    end: block.span.end,
                },
                kind: StatementKind::Unsafe(block),
            });
        }
        if self.check_keyword(Keyword::Return) {
            let start = self.advance().expect("return keyword exists").span.start;
            let value = if self.check_operator(Operator::Semicolon) {
                None
            } else {
                Some(self.parse_expression(0)?)
            };
            let end = self
                .expect_operator(Operator::Semicolon, "after `return`")?
                .end;
            return Ok(Statement {
                kind: StatementKind::Return(value),
                span: Span { start, end },
            });
        }
        if self.check_keyword(Keyword::Rally) || self.check_keyword(Keyword::Advance) {
            let is_break = self.check_keyword(Keyword::Rally);
            let start = self
                .advance()
                .expect("loop-control keyword exists")
                .span
                .start;
            let end = self
                .expect_operator(Operator::Semicolon, "after loop-control statement")?
                .end;
            return Ok(Statement {
                kind: if is_break {
                    StatementKind::Break
                } else {
                    StatementKind::Continue
                },
                span: Span { start, end },
            });
        }
        if self.is_declaration_start() {
            let declaration = self.parse_typed_declaration(true, false, true)?;
            let Declaration::Variable(variable) = declaration else {
                unreachable!("local declarations cannot define functions")
            };
            return Ok(Statement {
                span: variable.span,
                kind: StatementKind::Variable(variable),
            });
        }
        let start = self.current_span().start;
        let expression = self.parse_expression(0)?;
        let end = self
            .expect_operator(Operator::Semicolon, "after expression statement")?
            .end;
        Ok(Statement {
            kind: StatementKind::Expression(expression),
            span: Span { start, end },
        })
    }

    fn parse_if_statement(&mut self) -> Result<Statement, ParseError> {
        let start = self.expect_keyword(Keyword::Front)?.start;
        self.expect_operator(Operator::LeftParen, "after `front`")?;
        let condition = self.parse_expression(0)?;
        self.expect_operator(Operator::RightParen, "after `front` condition")?;
        let then_branch = Box::new(self.parse_statement()?);
        let else_branch = if self.take_keyword(Keyword::Otherwise).is_some() {
            Some(Box::new(self.parse_statement()?))
        } else {
            None
        };
        let end = else_branch
            .as_ref()
            .map_or(then_branch.span.end, |branch| branch.span.end);
        Ok(Statement {
            kind: StatementKind::If {
                condition,
                then_branch,
                else_branch,
            },
            span: Span { start, end },
        })
    }

    fn parse_while_statement(&mut self) -> Result<Statement, ParseError> {
        let start = self.expect_keyword(Keyword::Hold)?.start;
        self.expect_operator(Operator::LeftParen, "after `hold`")?;
        let condition = self.parse_expression(0)?;
        self.expect_operator(Operator::RightParen, "after `hold` condition")?;
        let body = Box::new(self.parse_statement()?);
        Ok(Statement {
            span: Span {
                start,
                end: body.span.end,
            },
            kind: StatementKind::While { condition, body },
        })
    }

    fn parse_for_statement(&mut self) -> Result<Statement, ParseError> {
        let start = self.expect_keyword(Keyword::March)?.start;
        self.expect_operator(Operator::LeftParen, "after `march`")?;
        let initializer = if self.check_operator(Operator::Semicolon) {
            None
        } else if self.is_declaration_start() {
            let declaration = self.parse_typed_declaration(true, false, false)?;
            let Declaration::Variable(variable) = declaration else {
                unreachable!()
            };
            Some(ForInitializer::Variable(variable))
        } else {
            Some(ForInitializer::Expression(self.parse_expression(0)?))
        };
        self.expect_operator(Operator::Semicolon, "after `march` initializer")?;
        let condition = if self.check_operator(Operator::Semicolon) {
            None
        } else {
            Some(self.parse_expression(0)?)
        };
        self.expect_operator(Operator::Semicolon, "after `march` condition")?;
        let update = if self.check_operator(Operator::RightParen) {
            None
        } else {
            Some(self.parse_expression(0)?)
        };
        self.expect_operator(Operator::RightParen, "after `march` clauses")?;
        let body = Box::new(self.parse_statement()?);
        Ok(Statement {
            span: Span {
                start,
                end: body.span.end,
            },
            kind: StatementKind::For {
                initializer,
                condition,
                update,
                body,
            },
        })
    }

    fn parse_expression(&mut self, min_bp: u8) -> Result<Expression, ParseError> {
        let mut left = self.parse_prefix_expression()?;
        loop {
            if self.check_operator(Operator::LeftParen) {
                if 15 < min_bp {
                    break;
                }
                let start = left.span.start;
                self.advance();
                let mut arguments = Vec::new();
                if !self.check_operator(Operator::RightParen) {
                    loop {
                        arguments.push(self.parse_expression(2)?);
                        if self.take_operator(Operator::Comma).is_none() {
                            break;
                        }
                        if self.check_operator(Operator::RightParen) {
                            return Err(self.error_here("expected an argument after `,`"));
                        }
                    }
                }
                let end = self
                    .expect_operator(Operator::RightParen, "after function arguments")?
                    .end;
                left = Expression {
                    kind: ExpressionKind::Call {
                        callee: Box::new(left),
                        arguments,
                    },
                    span: Span { start, end },
                };
                continue;
            }
            if self.check_operator(Operator::Dot) || self.check_operator(Operator::Arrow) {
                if 15 < min_bp {
                    break;
                }
                self.advance();
                let member = self.expect_identifier("after `.`")?;
                let end = self.previous_span().end;
                let start = left.span.start;
                left = Expression {
                    kind: ExpressionKind::MemberAccess {
                        object: Box::new(left),
                        member,
                    },
                    span: Span { start, end },
                };
                continue;
            }
            if self.check_operator(Operator::LeftBracket) {
                if 15 < min_bp {
                    break;
                }
                self.advance();
                let index = self.parse_expression(0)?;
                let end = self
                    .expect_operator(Operator::RightBracket, "after index expression")?
                    .end;
                let start = left.span.start;
                left = Expression {
                    kind: ExpressionKind::Index {
                        object: Box::new(left),
                        index: Box::new(index),
                    },
                    span: Span { start, end },
                };
                continue;
            }
            if let Some(op) = self.peek_operator() {
                let post = match op {
                    Operator::PlusPlus => Some(UnaryOperator::Increment),
                    Operator::MinusMinus => Some(UnaryOperator::Decrement),
                    _ => None,
                };
                if let Some(operator) = post {
                    if 15 < min_bp {
                        break;
                    }
                    let end = self.advance().expect("postfix exists").span.end;
                    let start = left.span.start;
                    left = Expression {
                        kind: ExpressionKind::Unary {
                            operator,
                            operand: Box::new(left),
                            is_postfix: true,
                        },
                        span: Span { start, end },
                    };
                    continue;
                }
            }
            if self.check_operator(Operator::Question) {
                if 3 < min_bp {
                    break;
                }
                self.advance();
                let then_value = self.parse_expression(0)?;
                self.expect_operator(Operator::Colon, "in conditional expression")?;
                let else_value = self.parse_expression(2)?;
                let start = left.span.start;
                let end = else_value.span.end;
                left = Expression {
                    kind: ExpressionKind::Conditional {
                        condition: Box::new(left),
                        then_value: Box::new(then_value),
                        else_value: Box::new(else_value),
                    },
                    span: Span { start, end },
                };
                continue;
            }
            let Some(operator) = self.peek_operator() else {
                break;
            };
            let Some((lbp, rbp, infix)) = infix_binding_power(operator) else {
                break;
            };
            if lbp < min_bp {
                break;
            }
            self.advance();
            let right = self.parse_expression(rbp)?;
            let start = left.span.start;
            let end = right.span.end;
            let kind = match infix {
                Infix::Binary(operator) => ExpressionKind::Binary {
                    operator,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                Infix::Assignment(operator) => ExpressionKind::Assignment {
                    operator,
                    target: Box::new(left),
                    value: Box::new(right),
                },
            };
            left = Expression {
                kind,
                span: Span { start, end },
            };
        }
        Ok(left)
    }

    fn parse_prefix_expression(&mut self) -> Result<Expression, ParseError> {
        if let Some(operator) = self.peek_operator() {
            let unary = match operator {
                Operator::Plus => Some(UnaryOperator::Positive),
                Operator::Minus => Some(UnaryOperator::Negate),
                Operator::Bang => Some(UnaryOperator::LogicalNot),
                Operator::Tilde => Some(UnaryOperator::BitwiseNot),
                Operator::Ampersand => Some(UnaryOperator::AddressOf),
                Operator::Star => Some(UnaryOperator::Dereference),
                Operator::PlusPlus => Some(UnaryOperator::Increment),
                Operator::MinusMinus => Some(UnaryOperator::Decrement),
                _ => None,
            };
            if let Some(operator) = unary {
                let start = self.advance().expect("prefix operator exists").span.start;
                let operand = self.parse_expression(14)?;
                let end = operand.span.end;
                return Ok(Expression {
                    kind: ExpressionKind::Unary {
                        operator,
                        operand: Box::new(operand),
                        is_postfix: false,
                    },
                    span: Span { start, end },
                });
            }
        }
        let token = self
            .peek()
            .ok_or_else(|| self.expected_error("an expression"))?;
        let start = token.span.start;
        let end = token.span.end;
        let kind = match &token.kind {
            TokenKind::Identifier(_) => {
                ExpressionKind::Identifier(self.parse_qualified_identifier()?)
            }
            TokenKind::IntegerLiteral(_) => match self.advance().expect("literal exists").kind {
                TokenKind::IntegerLiteral(v) => ExpressionKind::Literal(Literal::Integer(v)),
                _ => unreachable!(),
            },
            TokenKind::FloatingLiteral(_) => match self.advance().expect("literal exists").kind {
                TokenKind::FloatingLiteral(v) => ExpressionKind::Literal(Literal::Floating(v)),
                _ => unreachable!(),
            },
            TokenKind::BooleanLiteral(value) => {
                let value = *value;
                self.advance();
                ExpressionKind::Literal(Literal::Boolean(value))
            }
            TokenKind::StringLiteral(_) => match self.advance().expect("literal exists").kind {
                TokenKind::StringLiteral(v) => ExpressionKind::Literal(Literal::String(v)),
                _ => unreachable!(),
            },
            TokenKind::CharacterLiteral(value) => {
                let value = *value;
                self.advance();
                ExpressionKind::Literal(Literal::Character(value))
            }
            TokenKind::Keyword(Keyword::This) => {
                self.advance();
                ExpressionKind::This
            }
            TokenKind::Keyword(Keyword::Nullptr) => {
                self.advance();
                ExpressionKind::Literal(Literal::NullPointer)
            }
            TokenKind::Operator(Operator::LeftParen) => {
                self.advance();
                let mut expression = self.parse_expression(0)?;
                let close =
                    self.expect_operator(Operator::RightParen, "after parenthesized expression")?;
                expression.span = Span {
                    start,
                    end: close.end,
                };
                return Ok(expression);
            }
            other => return Err(self.error_here(format!("expected an expression, found {other}"))),
        };
        Ok(Expression {
            kind,
            span: Span { start, end },
        })
    }

    fn parse_qualified_identifier(&mut self) -> Result<String, ParseError> {
        let mut name = self.expect_identifier("as name")?;
        while self.take_operator(Operator::Scope).is_some() {
            name.push_str("::");
            name.push_str(&self.expect_identifier("after `::`")?);
        }
        Ok(name)
    }

    fn is_declaration_start(&self) -> bool {
        let offset = if self.peek_keyword(Keyword::Constant) {
            1
        } else {
            0
        };
        match self.tokens.get(self.cursor + offset).map(|t| &t.kind) {
            Some(TokenKind::Keyword(keyword)) => is_type_keyword(*keyword),
            Some(TokenKind::Identifier(_)) => {
                let mut index = self.cursor + offset + 1;
                while matches!(
                    self.tokens.get(index).map(|t| &t.kind),
                    Some(TokenKind::Operator(Operator::Scope))
                ) {
                    index += 2;
                }
                matches!(
                    self.tokens.get(index).map(|t| &t.kind),
                    Some(TokenKind::Identifier(_) | TokenKind::Operator(Operator::Star))
                ) || matches!(
                    self.tokens.get(index).map(|t| &t.kind),
                    Some(TokenKind::Operator(Operator::Scope))
                )
            }
            _ => false,
        }
    }

    fn expect_identifier(&mut self, context: &str) -> Result<String, ParseError> {
        match self.advance() {
            Some(Token {
                kind: TokenKind::Identifier(name),
                ..
            }) => Ok(name),
            Some(token) => Err(self.error_at(
                token.span,
                format!("expected identifier {context}, found {}", token.kind),
            )),
            None => Err(self.expected_error(&format!("identifier {context}"))),
        }
    }

    fn expect_keyword(&mut self, keyword: Keyword) -> Result<Span, ParseError> {
        self.take_keyword(keyword)
            .ok_or_else(|| self.expected_error(&format!("`{}`", keyword.spelling())))
    }

    fn expect_operator(&mut self, operator: Operator, context: &str) -> Result<Span, ParseError> {
        self.take_operator(operator).ok_or_else(|| {
            let found = self
                .peek()
                .map_or_else(|| "end of file".to_owned(), |t| t.kind.to_string());
            self.error_here(format!(
                "expected `{}` {context}, found {found}",
                operator.spelling()
            ))
        })
    }

    fn peek_keyword(&self, keyword: Keyword) -> bool {
        matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Keyword(found)) if *found == keyword)
    }
    fn check_keyword(&self, keyword: Keyword) -> bool {
        self.peek_keyword(keyword)
    }
    fn take_keyword(&mut self, keyword: Keyword) -> Option<Span> {
        if self.check_keyword(keyword) {
            self.advance().map(|t| t.span)
        } else {
            None
        }
    }
    fn peek_operator(&self) -> Option<Operator> {
        match self.peek().map(|t| &t.kind) {
            Some(TokenKind::Operator(op)) => Some(*op),
            _ => None,
        }
    }
    fn check_operator(&self, operator: Operator) -> bool {
        self.peek_operator() == Some(operator)
    }
    fn take_operator(&mut self, operator: Operator) -> Option<Span> {
        if self.check_operator(operator) {
            self.advance().map(|t| t.span)
        } else {
            None
        }
    }
    fn peek_n_is_operator(&self, operator: Operator) -> bool {
        matches!(self.tokens.get(self.cursor + 1).map(|t| &t.kind), Some(TokenKind::Operator(found)) if *found == operator)
    }
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.cursor)
    }

    fn advance(&mut self) -> Option<Token> {
        if self.at_end() {
            return None;
        }
        let stored = self.tokens.get_mut(self.cursor)?;
        let token = Token {
            kind: std::mem::replace(&mut stored.kind, TokenKind::EndOfFile),
            span: stored.span,
        };
        self.cursor += 1;
        self.last_span = Some(token.span);
        Some(token)
    }
    fn at_end(&self) -> bool {
        self.peek()
            .is_none_or(|token| matches!(token.kind, TokenKind::EndOfFile))
    }
    fn current_span(&self) -> Span {
        self.peek()
            .map(|t| t.span)
            .unwrap_or_else(|| self.previous_span())
    }
    fn previous_span(&self) -> Span {
        self.last_span
            .or_else(|| self.tokens.first().map(|t| t.span))
            .unwrap_or_else(|| {
                let p = Position {
                    offset: 0,
                    line: 1,
                    column: 1,
                };
                Span { start: p, end: p }
            })
    }
    fn error_here(&self, message: impl Into<String>) -> ParseError {
        self.error_at(self.current_span(), message)
    }
    fn expected_error(&self, expected: &str) -> ParseError {
        let found = self
            .peek()
            .map_or("end of file".to_owned(), |t| t.kind.to_string());
        self.error_here(format!("expected {expected}, found {found}"))
    }
    fn error_at(&self, span: Span, message: impl Into<String>) -> ParseError {
        ParseError::new(&self.filename, self.source.as_deref(), span, message)
    }
}

#[derive(Clone, Copy)]
enum Infix {
    Binary(BinaryOperator),
    Assignment(AssignmentOperator),
}

fn is_type_keyword(keyword: Keyword) -> bool {
    matches!(
        keyword,
        Keyword::Void
            | Keyword::Bool
            | Keyword::Char
            | Keyword::Byte
            | Keyword::Int
            | Keyword::I8
            | Keyword::I16
            | Keyword::I32
            | Keyword::I64
            | Keyword::U8
            | Keyword::U16
            | Keyword::U32
            | Keyword::U64
            | Keyword::Usize
            | Keyword::Float
            | Keyword::Double
            | Keyword::String
    )
}

fn infix_binding_power(operator: Operator) -> Option<(u8, u8, Infix)> {
    use AssignmentOperator as A;
    use BinaryOperator as B;
    use Infix::{Assignment, Binary};
    let (p, right, infix) = match operator {
        Operator::Comma => (1, false, Binary(B::Comma)),
        Operator::Equal => (2, true, Assignment(A::Assign)),
        Operator::PlusEqual => (2, true, Assignment(A::Add)),
        Operator::MinusEqual => (2, true, Assignment(A::Subtract)),
        Operator::StarEqual => (2, true, Assignment(A::Multiply)),
        Operator::SlashEqual => (2, true, Assignment(A::Divide)),
        Operator::PercentEqual => (2, true, Assignment(A::Remainder)),
        Operator::AmpersandEqual => (2, true, Assignment(A::BitwiseAnd)),
        Operator::PipeEqual => (2, true, Assignment(A::BitwiseOr)),
        Operator::CaretEqual => (2, true, Assignment(A::BitwiseXor)),
        Operator::PipePipe => (4, false, Binary(B::LogicalOr)),
        Operator::AmpersandAmpersand => (5, false, Binary(B::LogicalAnd)),
        Operator::Pipe => (6, false, Binary(B::BitwiseOr)),
        Operator::Caret => (7, false, Binary(B::BitwiseXor)),
        Operator::Ampersand => (8, false, Binary(B::BitwiseAnd)),
        Operator::EqualEqual => (9, false, Binary(B::Equal)),
        Operator::BangEqual => (9, false, Binary(B::NotEqual)),
        Operator::Less => (10, false, Binary(B::Less)),
        Operator::LessEqual => (10, false, Binary(B::LessEqual)),
        Operator::Greater => (10, false, Binary(B::Greater)),
        Operator::GreaterEqual => (10, false, Binary(B::GreaterEqual)),
        Operator::Plus => (12, false, Binary(B::Add)),
        Operator::Minus => (12, false, Binary(B::Subtract)),
        Operator::Star => (13, false, Binary(B::Multiply)),
        Operator::Slash => (13, false, Binary(B::Divide)),
        Operator::Percent => (13, false, Binary(B::Remainder)),
        _ => return None,
    };
    Some((p, if right { p } else { p + 1 }, infix))
}
