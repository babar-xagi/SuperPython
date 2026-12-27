//! Supplemental scalar types use a single 64-bit transport word. Bounds
//! describe source values, including unsigned values above i64::MAX.
use crate::syntax::{Checked, Pos};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Number {
    I8,
    I16,
    I64,
    U8,
    U16,
    U32,
    U64,
    Isize,
    Usize,
    F32,
    F64,
}
impl Number {
    pub fn named(name: &str) -> Option<Self> {
        use Number::*;
        Some(match name {
            "i8" => I8,
            "i16" => I16,
            "i64" => I64,
            "u8" => U8,
            "u16" => U16,
            "u32" => U32,
            "u64" => U64,
            "isize" => Isize,
            "usize" => Usize,
            "f32" => F32,
            "f64" => F64,
            _ => return None,
        })
    }
    /// The success field of a standard tagged result is one 32-bit cell.
    pub fn fits_cell(self) -> bool {
        matches!(
            self,
            Self::I8 | Self::I16 | Self::U8 | Self::U16 | Self::U32
        )
    }
    pub fn float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }
    pub fn signed(self) -> bool {
        matches!(self, Self::I8 | Self::I16 | Self::I64 | Self::Isize)
    }
    pub fn limits(self) -> (i128, i128) {
        use Number::*;
        let bits = match self {
            I8 | U8 => 8,
            I16 | U16 => 16,
            U32 => 32,
            F32 | F64 => return (0, 0),
            _ => 64,
        };
        if self.signed() {
            (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
        } else {
            (0, (1i128 << bits) - 1)
        }
    }
    pub fn decimal(self, raw: &str, at: Pos) -> Checked<u64> {
        let err = || at.error(format!("invalid or out-of-range {self:?} literal"));
        match self {
            Self::F32 => raw
                .parse::<f32>()
                .ok()
                .filter(|x| x.is_finite())
                .map(|x| u64::from(x.to_bits()))
                .ok_or_else(err),
            Self::F64 => raw
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .map(f64::to_bits)
                .ok_or_else(err),
            _ => Err(at.error("decimal literal requires f32 or f64")),
        }
    }
}
