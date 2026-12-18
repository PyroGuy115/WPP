use std::fmt;

use crate::ast::{
    AccessModifier, AccordDecl, AssignmentOperator, BinaryOperator, Block, ClassDecl, Declaration,
    Expression, ExpressionKind, ForInitializer, FormationMember, FunctionDecl, FunctionSignature,
    ImportDecl, ImportPath, Literal, Parameter, Program, Statement, StatementKind, TypeKind,
    TypeRef, UnaryOperator, VariableDecl,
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
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}:{}: error: {}",
            self.filename, self.span.start.line, self.span.start.column, self.message
        )?;
        if let (Some(line), Some(caret)) = (&self.source_line, &self.caret_prefix) {
            write!(formatter, "\n  {line}\n  {caret}^")?;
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
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lex(error) => error.fmt(formatter),
            Self::Parse(error) => error.fmt(formatter),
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

/// Parse in-memory Wagner++ source, reporting `<memory>` as its filename.
pub fn parse(source: &str) -> Result<Program, FrontendError> {
    parse_named("<memory>", source)
}

/// Lex and parse source while retaining the supplied filename in diagnostics.
pub fn parse_named(filename: &str, source: &str) -> Result<Program, FrontendError> {
    let LexedSource { tokens, .. } = lex_named(filename, source).map_err(FrontendError::Lex)?;
    parse_tokens_inner(filename, Some(source), tokens).map_err(FrontendError::Parse)
}

/// Parse a pre-tokenized source stream.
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
    let offset = offset.min(source.len());
    let prefix = &source[..offset];
    let line_start = prefix
        .char_indices()
        .filter(|(_, character)| matches!(*character, '\n' | '\r'))
        .map(|(index, character)| index + character.len_utf8())
        .last()
        .unwrap_or(0);
    let suffix = &source[offset..];
    let line_end = suffix
        .char_indices()
        .find(|(_, character)| matches!(*character, '\n' | '\r'))
        .map_or(source.len(), |(index, _)| offset + index);
    let line = source[line_start..line_end].to_owned();
    let caret = source[line_start..offset]
        .chars()
        .map(|character| if character == '\t' { '\t' } else { ' ' })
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

        let end = self.current_span().end;
        Ok(Program {
            imports,
            declarations,
            span: Span { start, end },
        })
    }

    fn parse_import(&mut self) -> Result<ImportDecl, ParseError> {
        let start = self.expect_keyword(Keyword::Muster)?.start;
        let path = if let Some(Token {
            kind: TokenKind::StringLiteral(_),
            ..
        }) = self.peek()
        {
            match self.advance().expect("peeked token exists").kind {
                TokenKind::StringLiteral(path) => ImportPath::File(path),
                _ => unreachable!(),
            }
        } else {
            self.expect_operator(Operator::Less, "before a module path")?;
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
        if self.check_keyword(Keyword::Command) {
            return self.parse_function(false).map(Declaration::Function);
        }
        if self.check_keyword(Keyword::Formation) {
            return self.parse_formation().map(Declaration::Formation);
        }
        if self.check_keyword(Keyword::Accord) {
            return self.parse_accord().map(Declaration::Accord);
        }
        if self.is_variable_declaration_start() {
            return self
                .parse_variable_declaration(true, false)
                .map(Declaration::Variable);
        }
        Err(self.error_here("expected a function, formation, accord, or variable declaration"))
    }

    fn parse_function(&mut self, is_method: bool) -> Result<FunctionDecl, ParseError> {
        let start = self.expect_keyword(Keyword::Command)?.start;
        let return_type = self.parse_type(true, false)?;
        let name = self.expect_identifier("as function name")?;
        let parameters = self.parse_parameters()?;

        let body = if self.check_operator(Operator::LeftBrace) {
            Some(self.parse_block()?)
        } else if is_method {
            return Err(
                self.error_here("expected a method body; methods are defined in formations")
            );
        } else {
            self.expect_operator(Operator::Semicolon, "after function prototype")?;
            None
        };
        let end = body
            .as_ref()
            .map_or_else(|| self.previous_span().end, |block| block.span.end);
        Ok(FunctionDecl {
            name,
            return_type,
            parameters,
            body,
            span: Span { start, end },
        })
    }

    fn parse_function_signature(&mut self) -> Result<FunctionSignature, ParseError> {
        let start = self.expect_keyword(Keyword::Command)?.start;
        let return_type = self.parse_type(true, false)?;
        let name = self.expect_identifier("as method name")?;
        let parameters = self.parse_parameters()?;
        let end = self
            .expect_operator(Operator::Semicolon, "after accord method signature")?
            .end;
        Ok(FunctionSignature {
            name,
            return_type,
            parameters,
            span: Span { start, end },
        })
    }

    fn parse_parameters(&mut self) -> Result<Vec<Parameter>, ParseError> {
        self.expect_operator(Operator::LeftParen, "before parameter list")?;
        let mut parameters = Vec::new();
        if !self.check_operator(Operator::RightParen) {
            loop {
                let start = self.current_span().start;
                let ty = self.parse_type(false, false)?;
                let name = self.expect_identifier("as parameter name")?;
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

    fn parse_formation(&mut self) -> Result<ClassDecl, ParseError> {
        let start = self.expect_keyword(Keyword::Formation)?.start;
        let name = self.expect_identifier("as formation name")?;
        let mut implements = Vec::new();
        if self.take_operator(Operator::Colon).is_some() {
            implements.push(self.expect_identifier("after `:`")?);
            while self.take_operator(Operator::Comma).is_some() {
                implements.push(self.expect_identifier("after `,` in accord list")?);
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
            } else if self.check_keyword(Keyword::Command) {
                members.push(FormationMember::Method(self.parse_function(true)?));
            } else if self.is_variable_declaration_start() {
                members.push(FormationMember::Field(
                    self.parse_variable_declaration(true, true)?,
                ));
            } else {
                return Err(
                    self.error_here("expected an access label, field, or method in formation")
                );
            }
        }

        self.expect_operator(Operator::RightBrace, "after formation members")?;
        let end = self
            .expect_operator(Operator::Semicolon, "after formation declaration")?
            .end;
        Ok(ClassDecl {
            name,
            implements,
            members,
            span: Span { start, end },
        })
    }

    fn parse_access_label(&mut self) -> Result<Option<FormationMember>, ParseError> {
        let access = match self.peek().map(|token| &token.kind) {
            Some(TokenKind::Keyword(Keyword::Public))
                if self.peek_n_is_operator(1, Operator::Colon) =>
            {
                Some(AccessModifier::Public)
            }
            Some(TokenKind::Keyword(Keyword::Private))
                if self.peek_n_is_operator(1, Operator::Colon) =>
            {
                Some(AccessModifier::Private)
            }
            _ => None,
        };
        let Some(access) = access else {
            return Ok(None);
        };
        let start = self
            .advance()
            .expect("peeked access token exists")
            .span
            .start;
        let end = self
            .expect_operator(Operator::Colon, "after access label")?
            .end;
        Ok(Some(FormationMember::AccessLabel(
            access,
            Span { start, end },
        )))
    }

    fn parse_accord(&mut self) -> Result<AccordDecl, ParseError> {
        let start = self.expect_keyword(Keyword::Accord)?.start;
        let name = self.expect_identifier("as accord name")?;
        self.expect_operator(Operator::LeftBrace, "before accord signatures")?;
        let mut signatures = Vec::new();
        while !self.check_operator(Operator::RightBrace) {
            if self.at_end() {
                return Err(self.error_here("expected `}` to close accord"));
            }
            if !self.check_keyword(Keyword::Command) {
                return Err(self.error_here("expected a `command` signature in accord"));
            }
            signatures.push(self.parse_function_signature()?);
        }
        self.expect_operator(Operator::RightBrace, "after accord signatures")?;
        let end = self
            .expect_operator(Operator::Semicolon, "after accord declaration")?
            .end;
        Ok(AccordDecl {
            name,
            signatures,
            span: Span { start, end },
        })
    }

    fn parse_type(&mut self, allow_void: bool, allow_auto: bool) -> Result<TypeRef, ParseError> {
        let token = self.peek().ok_or_else(|| self.expected_error("a type"))?;
        let start = token.span.start;
        let kind = match &token.kind {
            TokenKind::Identifier(_) => {
                let TokenKind::Identifier(name) = self.advance().expect("peeked token exists").kind
                else {
                    unreachable!()
                };
                TypeKind::Named(name)
            }
            TokenKind::Keyword(keyword) => {
                let kind = match keyword {
                    Keyword::Void if allow_void => TypeKind::Void,
                    Keyword::Void => {
                        return Err(
                            self.error_here("`void` is only valid as a function return type")
                        )
                    }
                    Keyword::Bool => TypeKind::Bool,
                    Keyword::Char => TypeKind::Char,
                    Keyword::Int => TypeKind::Int,
                    Keyword::Float => TypeKind::Float,
                    Keyword::Double => TypeKind::Double,
                    Keyword::String => TypeKind::String,
                    Keyword::Auto if allow_auto => TypeKind::Auto,
                    Keyword::Auto => {
                        return Err(self.error_here("`auto` is not valid in this type position"))
                    }
                    Keyword::Long | Keyword::Short | Keyword::Signed | Keyword::Unsigned => {
                        return Err(self.error_here(format!(
                            "type `{}` is reserved but not supported",
                            keyword.spelling()
                        )))
                    }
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
        let end = self.previous_span().end;
        Ok(TypeRef {
            kind,
            span: Span { start, end },
        })
    }

    fn parse_variable_declaration(
        &mut self,
        require_semicolon: bool,
        is_field: bool,
    ) -> Result<VariableDecl, ParseError> {
        let start = self.current_span().start;
        let is_const = self.take_keyword(Keyword::Const).is_some();
        let ty = self.parse_type(false, !is_field)?;
        if is_field && ty.kind == TypeKind::Auto {
            return Err(self.error_here("`auto` is not valid for formation fields"));
        }
        let name = self.expect_identifier("as variable name")?;
        let initializer = if self.take_operator(Operator::Equal).is_some() {
            // A C++-style initializer clause is an assignment-expression, so
            // the declaration's comma cannot accidentally become a second declarator.
            Some(self.parse_expression(2)?)
        } else {
            None
        };
        if initializer.is_none() && (is_const || ty.kind == TypeKind::Auto) {
            return Err(self.error_here(format!(
                "{} `{name}` requires an initializer",
                if is_const {
                    "const variable"
                } else {
                    "auto variable"
                }
            )));
        }
        let end = if require_semicolon {
            self.expect_operator(Operator::Semicolon, "after variable declaration")?
                .end
        } else {
            self.previous_span().end
        };
        Ok(VariableDecl {
            name,
            ty,
            is_const,
            initializer,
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
        if self.check_keyword(Keyword::Withdraw) {
            return self.parse_return_statement();
        }
        if self.check_keyword(Keyword::Rally) {
            return self.parse_loop_control(true);
        }
        if self.check_keyword(Keyword::Advance) {
            return self.parse_loop_control(false);
        }
        if self.check_keyword(Keyword::Mutiny) {
            return self.parse_throw_statement();
        }
        if self.check_keyword(Keyword::Parley) {
            return self.parse_try_catch_statement();
        }
        if self.check_keyword(Keyword::Ceasefire) {
            let start = self.advance().expect("keyword exists").span.start;
            let end = self
                .expect_operator(Operator::Semicolon, "after `ceasefire`")?
                .end;
            return Ok(Statement {
                kind: StatementKind::Ceasefire,
                span: Span { start, end },
            });
        }
        if self.is_variable_declaration_start() {
            let declaration = self.parse_variable_declaration(true, false)?;
            return Ok(Statement {
                span: declaration.span,
                kind: StatementKind::Variable(declaration),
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
        } else if self.is_variable_declaration_start() {
            Some(ForInitializer::Variable(
                self.parse_variable_declaration(false, false)?,
            ))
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

    fn parse_return_statement(&mut self) -> Result<Statement, ParseError> {
        let start = self.expect_keyword(Keyword::Withdraw)?.start;
        let value = if self.check_operator(Operator::Semicolon) {
            None
        } else {
            Some(self.parse_expression(0)?)
        };
        let end = self
            .expect_operator(Operator::Semicolon, "after `withdraw`")?
            .end;
        Ok(Statement {
            kind: StatementKind::Return(value),
            span: Span { start, end },
        })
    }

    fn parse_loop_control(&mut self, is_break: bool) -> Result<Statement, ParseError> {
        let keyword = if is_break {
            Keyword::Rally
        } else {
            Keyword::Advance
        };
        let start = self.expect_keyword(keyword)?.start;
        let end = self
            .expect_operator(
                Operator::Semicolon,
                if is_break {
                    "after `rally`"
                } else {
                    "after `advance`"
                },
            )?
            .end;
        Ok(Statement {
            kind: if is_break {
                StatementKind::Break
            } else {
                StatementKind::Continue
            },
            span: Span { start, end },
        })
    }

    fn parse_throw_statement(&mut self) -> Result<Statement, ParseError> {
        let start = self.expect_keyword(Keyword::Mutiny)?.start;
        let value = self.parse_expression(0)?;
        let end = self
            .expect_operator(Operator::Semicolon, "after `mutiny` expression")?
            .end;
        Ok(Statement {
            kind: StatementKind::Throw(value),
            span: Span { start, end },
        })
    }

    fn parse_try_catch_statement(&mut self) -> Result<Statement, ParseError> {
        let start = self.expect_keyword(Keyword::Parley)?.start;
        let body = self.parse_block()?;
        self.expect_keyword(Keyword::Resolve)?;
        self.expect_operator(Operator::LeftParen, "after `resolve`")?;
        self.expect_keyword(Keyword::String)?;
        let exception_name = self.expect_identifier("as exception name")?;
        self.expect_operator(Operator::RightParen, "after exception declaration")?;
        let handler = self.parse_block()?;
        Ok(Statement {
            span: Span {
                start,
                end: handler.span.end,
            },
            kind: StatementKind::TryCatch {
                body,
                exception_name,
                handler,
            },
        })
    }

    fn parse_expression(&mut self, minimum_binding_power: u8) -> Result<Expression, ParseError> {
        let mut left = self.parse_prefix_expression()?;

        loop {
            // Postfix operators bind more tightly than every infix operator.
            if self.check_operator(Operator::LeftParen) {
                if 15 < minimum_binding_power {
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
            if self.check_operator(Operator::Dot) {
                if 15 < minimum_binding_power {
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
            if let Some(operator) = self.peek_operator() {
                let unary = match operator {
                    Operator::PlusPlus => Some(UnaryOperator::Increment),
                    Operator::MinusMinus => Some(UnaryOperator::Decrement),
                    _ => None,
                };
                if let Some(unary) = unary {
                    if 15 < minimum_binding_power {
                        break;
                    }
                    let end = self.advance().expect("peeked operator exists").span.end;
                    let start = left.span.start;
                    left = Expression {
                        kind: ExpressionKind::Unary {
                            operator: unary,
                            operand: Box::new(left),
                            is_postfix: true,
                        },
                        span: Span { start, end },
                    };
                    continue;
                }
            }

            if self.check_operator(Operator::Question) {
                const CONDITIONAL_BP: u8 = 3;
                if CONDITIONAL_BP < minimum_binding_power {
                    break;
                }
                self.advance();
                let then_value = self.parse_expression(0)?;
                self.expect_operator(Operator::Colon, "in conditional expression")?;
                // The third operand is an assignment-expression in C++.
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
            let Some((left_bp, right_bp, infix)) = infix_binding_power(operator) else {
                break;
            };
            if left_bp < minimum_binding_power {
                break;
            }
            self.advance();
            let right = self.parse_expression(right_bp)?;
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
                Operator::PlusPlus => Some(UnaryOperator::Increment),
                Operator::MinusMinus => Some(UnaryOperator::Decrement),
                _ => None,
            };
            if let Some(operator) = unary {
                let start = self.advance().expect("peeked operator exists").span.start;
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
                let TokenKind::Identifier(name) = self.advance().expect("peeked token exists").kind
                else {
                    unreachable!()
                };
                ExpressionKind::Identifier(name)
            }
            TokenKind::IntegerLiteral(_) => {
                let TokenKind::IntegerLiteral(value) =
                    self.advance().expect("peeked token exists").kind
                else {
                    unreachable!()
                };
                ExpressionKind::Literal(Literal::Integer(value))
            }
            TokenKind::FloatingLiteral(_) => {
                let TokenKind::FloatingLiteral(value) =
                    self.advance().expect("peeked token exists").kind
                else {
                    unreachable!()
                };
                ExpressionKind::Literal(Literal::Floating(value))
            }
            TokenKind::BooleanLiteral(value) => {
                let value = *value;
                self.advance();
                ExpressionKind::Literal(Literal::Boolean(value))
            }
            TokenKind::StringLiteral(_) => {
                let TokenKind::StringLiteral(value) =
                    self.advance().expect("peeked token exists").kind
                else {
                    unreachable!()
                };
                ExpressionKind::Literal(Literal::String(value))
            }
            TokenKind::CharacterLiteral(value) => {
                let value = *value;
                self.advance();
                ExpressionKind::Literal(Literal::Character(value))
            }
            TokenKind::Keyword(Keyword::This) => {
                self.advance();
                ExpressionKind::This
            }
            TokenKind::Keyword(Keyword::Signal) => {
                self.advance();
                ExpressionKind::Signal
            }
            TokenKind::Keyword(Keyword::Listen) => {
                self.advance();
                ExpressionKind::Listen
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
            TokenKind::Operator(Operator::Arrow) => {
                return Err(
                    self.error_here("`->` member access is reserved but not supported; use `.`")
                )
            }
            TokenKind::Operator(Operator::Scope) => {
                return Err(self.error_here("scope resolution `::` is reserved but not supported"))
            }
            TokenKind::Operator(Operator::LeftBracket) => {
                return Err(self.error_here("array expressions are not supported yet"))
            }
            other => return Err(self.error_here(format!("expected an expression, found {other}"))),
        };
        Ok(Expression {
            kind,
            span: Span { start, end },
        })
    }

    fn is_variable_declaration_start(&self) -> bool {
        let Some(first) = self.peek() else {
            return false;
        };
        if matches!(first.kind, TokenKind::Keyword(Keyword::Const)) {
            return self.peek_n().is_some_and(|token| {
                is_type_keyword(&token.kind)
                    || (matches!(token.kind, TokenKind::Identifier(_))
                        && self
                            .peek_at(2)
                            .is_some_and(|next| matches!(next.kind, TokenKind::Identifier(_))))
            });
        }
        if is_type_keyword(&first.kind) {
            return true;
        }
        matches!(first.kind, TokenKind::Identifier(_))
            && self
                .peek_n()
                .is_some_and(|token| matches!(token.kind, TokenKind::Identifier(_)))
    }

    fn expect_identifier(&mut self, context: &str) -> Result<String, ParseError> {
        match self.advance() {
            Some(Token {
                kind: TokenKind::Identifier(name),
                ..
            }) => Ok(name),
            Some(token) => Err(self.error_at(
                token.span,
                format!("expected an identifier {context}, found {}", token.kind),
            )),
            None => Err(self.expected_error(&format!("an identifier {context}"))),
        }
    }

    fn expect_keyword(&mut self, keyword: Keyword) -> Result<Span, ParseError> {
        if let Some(span) = self.take_keyword(keyword) {
            Ok(span)
        } else {
            Err(self.expected_error(&format!("`{}`", keyword.spelling())))
        }
    }

    fn expect_operator(&mut self, operator: Operator, context: &str) -> Result<Span, ParseError> {
        if let Some(span) = self.take_operator(operator) {
            Ok(span)
        } else {
            let found = self
                .peek()
                .map_or_else(|| "end of file".to_owned(), |token| token.kind.to_string());
            Err(self.error_here(format!(
                "expected `{}` {context}, found {found}",
                operator.spelling()
            )))
        }
    }

    fn check_keyword(&self, keyword: Keyword) -> bool {
        matches!(self.peek().map(|token| &token.kind), Some(TokenKind::Keyword(found)) if *found == keyword)
    }

    fn take_keyword(&mut self, keyword: Keyword) -> Option<Span> {
        if self.check_keyword(keyword) {
            self.advance().map(|token| token.span)
        } else {
            None
        }
    }

    fn check_operator(&self, operator: Operator) -> bool {
        self.peek_operator() == Some(operator)
    }

    fn peek_operator(&self) -> Option<Operator> {
        match self.peek().map(|token| &token.kind) {
            Some(TokenKind::Operator(operator)) => Some(*operator),
            _ => None,
        }
    }

    fn take_operator(&mut self, operator: Operator) -> Option<Span> {
        if self.check_operator(operator) {
            self.advance().map(|token| token.span)
        } else {
            None
        }
    }

    fn peek_n(&self) -> Option<&Token> {
        self.peek_at(1)
    }

    fn peek_at(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.cursor + offset)
    }

    fn peek_n_is_operator(&self, n: usize, operator: Operator) -> bool {
        matches!(self.tokens.get(self.cursor + n).map(|token| &token.kind), Some(TokenKind::Operator(found)) if *found == operator)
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
        self.last_span = Some(token.span);
        self.cursor += 1;
        Some(token)
    }

    fn at_end(&self) -> bool {
        self.peek()
            .is_none_or(|token| matches!(token.kind, TokenKind::EndOfFile))
    }

    fn current_span(&self) -> Span {
        self.peek()
            .map(|token| token.span)
            .unwrap_or_else(|| self.previous_span())
    }

    fn previous_span(&self) -> Span {
        self.last_span
            .or_else(|| self.tokens.first().map(|token| token.span))
            .unwrap_or_else(|| Span {
                start: Position {
                    offset: 0,
                    line: 1,
                    column: 1,
                },
                end: Position {
                    offset: 0,
                    line: 1,
                    column: 1,
                },
            })
    }

    fn error_here(&self, message: impl Into<String>) -> ParseError {
        self.error_at(self.current_span(), message)
    }

    fn expected_error(&self, expected: &str) -> ParseError {
        let found = self
            .peek()
            .map_or("end of file".to_owned(), |token| token.kind.to_string());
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

fn is_type_keyword(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Keyword(
            Keyword::Void
                | Keyword::Bool
                | Keyword::Char
                | Keyword::Int
                | Keyword::Long
                | Keyword::Short
                | Keyword::Float
                | Keyword::Double
                | Keyword::String
                | Keyword::Auto
                | Keyword::Signed
                | Keyword::Unsigned
        )
    )
}

fn infix_binding_power(operator: Operator) -> Option<(u8, u8, Infix)> {
    use AssignmentOperator as A;
    use BinaryOperator as B;
    use Infix::{Assignment, Binary};
    let (precedence, right_associative, infix) = match operator {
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
        Operator::ShiftLeftEqual => (2, true, Assignment(A::ShiftLeft)),
        Operator::ShiftRightEqual => (2, true, Assignment(A::ShiftRight)),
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
        Operator::ShiftLeft => (11, false, Binary(B::ShiftLeft)),
        Operator::ShiftRight => (11, false, Binary(B::ShiftRight)),
        Operator::Plus => (12, false, Binary(B::Add)),
        Operator::Minus => (12, false, Binary(B::Subtract)),
        Operator::Star => (13, false, Binary(B::Multiply)),
        Operator::Slash => (13, false, Binary(B::Divide)),
        Operator::Percent => (13, false, Binary(B::Remainder)),
        _ => return None,
    };
    let left_bp = precedence;
    let right_bp = if right_associative {
        precedence
    } else {
        precedence + 1
    };
    Some((left_bp, right_bp, infix))
}
