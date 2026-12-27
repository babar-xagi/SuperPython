//! The lexer already delimited the literal. Decode escapes once, before
//! lowering to read-only storage, with a byte position for each bad escape.
use super::*;
pub(super) fn text(token: Token<'_>) -> Checked<String> {
    let mut chars = token.text[1..token.text.len() - 1].char_indices();
    let mut out = String::new();
    while let Some((i, c)) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let err = || {
            Pos {
                column: token.at.column + 1 + i,
                ..token.at
            }
            .error("invalid string escape or Unicode scalar")
        };
        out.push(match chars.next().ok_or_else(err)?.1 {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            '0' => '\0',
            '"' => '"',
            '\\' => '\\',
            'u' => {
                if chars.next().ok_or_else(err)?.1 != '{' {
                    return Err(err());
                }
                let mut n = 0;
                let mut digits = 0;
                loop {
                    let ch = chars.next().ok_or_else(err)?.1;
                    if ch == '}' && digits > 0 {
                        break;
                    }
                    if digits == 6 {
                        return Err(err());
                    }
                    n = n * 16 + ch.to_digit(16).ok_or_else(err)?;
                    digits += 1;
                }
                char::from_u32(n).ok_or_else(err)?
            }
            _ => return Err(err()),
        });
    }
    if out.len() > i32::MAX as usize {
        return Err(token.at.error("string length exceeds i32"));
    }
    Ok(out)
}
