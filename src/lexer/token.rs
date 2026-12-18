use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Position {
    /// UTF-8 byte offset from the start of the source file.
    pub offset: usize,
    /// One-based line number.
    pub line: usize,
    /// One-based Unicode scalar column.
    pub column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: Position,
    pub end: Position,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// A token stream and the source filename it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexedSource {
    pub filename: String,
    pub tokens: Vec<Token>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Identifier(String),
    IntegerLiteral(String),
    FloatingLiteral(String),
    BooleanLiteral(bool),
    StringLiteral(String),
    CharacterLiteral(char),
    Keyword(Keyword),
    Operator(Operator),
    EndOfFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keyword {
    Formation,
    Front,
    Otherwise,
    Hold,
    March,
    Rally,
    Advance,
    Muster,
    Return,
    Constant,
    Expose,
    Conceal,
    Namespace,
    Enum,
    Interface,
    Unsafe,
    Nullptr,
    Void,
    Bool,
    Char,
    Byte,
    Int,
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Usize,
    Float,
    Double,
    String,
    This,
}

impl Keyword {
    pub fn from_identifier(identifier: &str) -> Option<Self> {
        Some(match identifier {
            "formation" => Self::Formation,
            "front" => Self::Front,
            "otherwise" => Self::Otherwise,
            "hold" => Self::Hold,
            "march" => Self::March,
            "rally" => Self::Rally,
            "advance" => Self::Advance,
            "muster" => Self::Muster,
            "return" => Self::Return,
            "constant" => Self::Constant,
            "expose" => Self::Expose,
            "conceal" => Self::Conceal,
            "namespace" => Self::Namespace,
            "enum" => Self::Enum,
            "interface" => Self::Interface,
            "unsafe" => Self::Unsafe,
            "nullptr" => Self::Nullptr,
            "void" => Self::Void,
            "bool" => Self::Bool,
            "char" => Self::Char,
            "byte" => Self::Byte,
            "int" => Self::Int,
            "i8" => Self::I8,
            "i16" => Self::I16,
            "i32" => Self::I32,
            "i64" => Self::I64,
            "u8" => Self::U8,
            "u16" => Self::U16,
            "u32" => Self::U32,
            "u64" => Self::U64,
            "usize" => Self::Usize,
            "float" => Self::Float,
            "double" => Self::Double,
            "string" => Self::String,
            "this" => Self::This,
            _ => return None,
        })
    }

    pub fn spelling(self) -> &'static str {
        match self {
            Self::Formation => "formation",
            Self::Front => "front",
            Self::Otherwise => "otherwise",
            Self::Hold => "hold",
            Self::March => "march",
            Self::Rally => "rally",
            Self::Advance => "advance",
            Self::Muster => "muster",
            Self::Return => "return",
            Self::Constant => "constant",
            Self::Expose => "expose",
            Self::Conceal => "conceal",
            Self::Namespace => "namespace",
            Self::Enum => "enum",
            Self::Interface => "interface",
            Self::Unsafe => "unsafe",
            Self::Nullptr => "nullptr",
            Self::Void => "void",
            Self::Bool => "bool",
            Self::Char => "char",
            Self::Byte => "byte",
            Self::Int => "int",
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::Usize => "usize",
            Self::Float => "float",
            Self::Double => "double",
            Self::String => "string",
            Self::This => "this",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    LeftBracket,
    RightBracket,
    Semicolon,
    Comma,
    Dot,
    Ellipsis,
    Colon,
    Scope,
    Question,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusPlus,
    MinusMinus,
    Equal,
    EqualEqual,
    Bang,
    BangEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Ampersand,
    Pipe,
    Caret,
    Tilde,
    AmpersandAmpersand,
    PipePipe,
    ShiftLeft,
    ShiftRight,
    PlusEqual,
    MinusEqual,
    StarEqual,
    SlashEqual,
    PercentEqual,
    AmpersandEqual,
    PipeEqual,
    CaretEqual,
    ShiftLeftEqual,
    ShiftRightEqual,
    Arrow,
}

impl Operator {
    pub fn spelling(self) -> &'static str {
        match self {
            Self::LeftParen => "(",
            Self::RightParen => ")",
            Self::LeftBrace => "{",
            Self::RightBrace => "}",
            Self::LeftBracket => "[",
            Self::RightBracket => "]",
            Self::Semicolon => ";",
            Self::Comma => ",",
            Self::Dot => ".",
            Self::Ellipsis => "...",
            Self::Colon => ":",
            Self::Scope => "::",
            Self::Question => "?",
            Self::Plus => "+",
            Self::Minus => "-",
            Self::Star => "*",
            Self::Slash => "/",
            Self::Percent => "%",
            Self::PlusPlus => "++",
            Self::MinusMinus => "--",
            Self::Equal => "=",
            Self::EqualEqual => "==",
            Self::Bang => "!",
            Self::BangEqual => "!=",
            Self::Less => "<",
            Self::LessEqual => "<=",
            Self::Greater => ">",
            Self::GreaterEqual => ">=",
            Self::Ampersand => "&",
            Self::Pipe => "|",
            Self::Caret => "^",
            Self::Tilde => "~",
            Self::AmpersandAmpersand => "&&",
            Self::PipePipe => "||",
            Self::ShiftLeft => "<<",
            Self::ShiftRight => ">>",
            Self::PlusEqual => "+=",
            Self::MinusEqual => "-=",
            Self::StarEqual => "*=",
            Self::SlashEqual => "/=",
            Self::PercentEqual => "%=",
            Self::AmpersandEqual => "&=",
            Self::PipeEqual => "|=",
            Self::CaretEqual => "^=",
            Self::ShiftLeftEqual => "<<=",
            Self::ShiftRightEqual => ">>=",
            Self::Arrow => "->",
        }
    }
}

impl fmt::Display for TokenKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Identifier(value) => write!(formatter, "identifier `{value}`"),
            Self::IntegerLiteral(value) => write!(formatter, "integer `{value}`"),
            Self::FloatingLiteral(value) => write!(formatter, "float `{value}`"),
            Self::BooleanLiteral(value) => write!(formatter, "boolean `{value}`"),
            Self::StringLiteral(value) => write!(formatter, "string {value:?}"),
            Self::CharacterLiteral(value) => write!(formatter, "character {value:?}"),
            Self::Keyword(value) => write!(formatter, "keyword `{}`", value.spelling()),
            Self::Operator(value) => write!(formatter, "`{}`", value.spelling()),
            Self::EndOfFile => formatter.write_str("end of file"),
        }
    }
}
