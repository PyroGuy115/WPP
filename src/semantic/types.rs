use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    Void,
    Null,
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
    Pointer(Box<Type>),
    Array(Box<Type>, Option<usize>),
    Structure(String),
    Enum(String),
    Interface(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntegerInfo {
    pub bits: u16,
    pub signed: bool,
}

impl Type {
    pub fn integer_info(&self) -> Option<IntegerInfo> {
        Some(match self {
            Self::Char => IntegerInfo {
                bits: 21,
                signed: false,
            },
            Self::Byte | Self::U8 => IntegerInfo {
                bits: 8,
                signed: false,
            },
            Self::Int | Self::I32 => IntegerInfo {
                bits: 32,
                signed: true,
            },
            Self::I8 => IntegerInfo {
                bits: 8,
                signed: true,
            },
            Self::I16 => IntegerInfo {
                bits: 16,
                signed: true,
            },
            Self::I64 => IntegerInfo {
                bits: 64,
                signed: true,
            },
            Self::U16 => IntegerInfo {
                bits: 16,
                signed: false,
            },
            Self::U32 => IntegerInfo {
                bits: 32,
                signed: false,
            },
            Self::U64 | Self::Usize => IntegerInfo {
                bits: 64,
                signed: false,
            },
            _ => return None,
        })
    }

    pub fn is_integer(&self) -> bool {
        self.integer_info().is_some()
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Self::Float | Self::Double)
    }

    pub fn is_numeric(&self) -> bool {
        self.is_integer() || self.is_float()
    }

    pub fn is_scalar(&self) -> bool {
        matches!(
            self,
            Self::Bool
                | Self::Char
                | Self::Byte
                | Self::Int
                | Self::I8
                | Self::I16
                | Self::I32
                | Self::I64
                | Self::U8
                | Self::U16
                | Self::U32
                | Self::U64
                | Self::Usize
                | Self::Float
                | Self::Double
                | Self::Pointer(_)
        )
    }

    /// Return a non-narrowing implicit-conversion cost, if the conversion is safe.
    pub fn conversion_cost_to(&self, target: &Self) -> Option<u16> {
        if self == target {
            return Some(0);
        }
        match (self.integer_info(), target.integer_info()) {
            (Some(source), Some(destination))
                if destination.bits >= source.bits
                    && (source.signed == destination.signed
                        || (!source.signed
                            && destination.signed
                            && destination.bits > source.bits)) =>
            {
                return Some(1 + destination.bits - source.bits);
            }
            _ => {}
        }

        let float_precision = |ty: &Self| match ty {
            Self::Float => Some(24),
            Self::Double => Some(53),
            _ => None,
        };
        if let (Some(source), Some(destination)) = (float_precision(self), float_precision(target))
        {
            if destination >= source {
                return Some(1);
            }
        }
        if let (Some(integer), Some(precision)) = (self.integer_info(), float_precision(target)) {
            // This makes the conversion exact for every value in the source type.
            if integer.bits <= precision {
                return Some(2);
            }
        }
        match (self, target) {
            (Self::Null, Self::Pointer(_)) => Some(1),
            (Self::Pointer(source), Self::Pointer(destination))
                if source == destination
                    || **source == Self::Void
                    || **destination == Self::Void =>
            {
                Some(1)
            }
            (Self::Array(element, _), Self::Pointer(pointer_element))
                if element == pointer_element || **pointer_element == Self::Void =>
            {
                Some(1)
            }
            (Self::Array(source_element, Some(_)), Self::Array(target_element, None))
                if source_element == target_element =>
            {
                Some(1)
            }
            _ => None,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Void => f.write_str("void"),
            Self::Null => f.write_str("nullptr"),
            Self::Bool => f.write_str("bool"),
            Self::Char => f.write_str("char"),
            Self::Byte => f.write_str("byte"),
            Self::Int => f.write_str("int"),
            Self::I8 => f.write_str("i8"),
            Self::I16 => f.write_str("i16"),
            Self::I32 => f.write_str("i32"),
            Self::I64 => f.write_str("i64"),
            Self::U8 => f.write_str("u8"),
            Self::U16 => f.write_str("u16"),
            Self::U32 => f.write_str("u32"),
            Self::U64 => f.write_str("u64"),
            Self::Usize => f.write_str("usize"),
            Self::Float => f.write_str("float"),
            Self::Double => f.write_str("double"),
            Self::String => f.write_str("string"),
            Self::Pointer(pointee) => write!(f, "{pointee}*"),
            Self::Array(element, Some(length)) => write!(f, "{element}[{length}]"),
            Self::Array(element, None) => write!(f, "{element}[]"),
            Self::Structure(name) | Self::Enum(name) | Self::Interface(name) => f.write_str(name),
        }
    }
}
