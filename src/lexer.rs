//! Indentation is structural only at the start of a nonempty logical line.
use crate::syntax::{Checked, Pos};

#[derive(Clone, Copy, Debug)]
pub struct Token<'s> {
    pub text: &'s str,
    pub at: Pos,
}

// These sentinel strings cannot occur as single tokens in the grammar.
pub const INDENT: &str = "<indent>";
pub const DEDENT: &str = "<dedent>";
pub const END: &str = "<end>";
pub const NL: &str = "<newline>";

pub fn lex(source: &str, file: usize) -> Checked<Vec<Token<'_>>> {
    let mut tokens = Vec::new();
    let mut indent = 0;
    let mut closers = Vec::new();
    let mut end = Pos {
        file,
        line: 1,
        column: 1,
    };
    for (number, raw) in source.split_inclusive('\n').enumerate() {
        let line = raw
            .strip_suffix("\r\n")
            .or_else(|| raw.strip_suffix('\n'))
            .unwrap_or(raw);
        let pos = |offset| Pos {
            file,
            line: number + 1,
            column: offset + 1,
        };
        end = pos(line.len());
        if let Some(i) = line.find(['\0', '\r']) {
            return Err(pos(i).error("invalid source character"));
        }
        let code = line;
        let bytes = code.as_bytes();
        let mut i = code.len() - code.trim_start_matches(' ').len();
        if i == bytes.len() || bytes[i] == b'#' {
            continue;
        }
        if closers.is_empty() {
            if !i.is_multiple_of(4) || i > indent + 4 {
                return Err(pos(i).error("indent each suite by four spaces"));
            }
            if i > indent {
                tokens.push(Token {
                    text: INDENT,
                    at: pos(i),
                });
            }
            while indent > i {
                tokens.push(Token {
                    text: DEDENT,
                    at: pos(i),
                });
                indent -= 4;
            }
            indent = i;
        }
        while i < bytes.len() {
            let start = i;
            let ch = bytes[i];
            i += 1;
            match ch {
                b' ' => continue,
                b'#' => break,
                b'"' => loop {
                    match bytes.get(i) {
                        None => return Err(pos(start).error("unterminated string literal")),
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(b'\\') => i += 2,
                        Some(_) => i += 1,
                    }
                },
                b'0'..=b'9' if !matches!(&bytes[start..], [b'0', b'x' | b'b', ..]) => {
                    while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                        i += 1;
                    }
                    if bytes.get(i) == Some(&b'.')
                        && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
                    {
                        i += 1;
                        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                            i += 1;
                        }
                        if matches!(bytes.get(i), Some(b'e' | b'E')) {
                            i += 1;
                            if matches!(bytes.get(i), Some(b'+' | b'-')) {
                                i += 1;
                            }
                            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                                i += 1;
                            }
                        }
                    }
                }
                b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'0'..=b'9' => {
                    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
                    {
                        i += 1
                    }
                }
                b'(' => closers.push(b')'),
                b'[' => closers.push(b']'),
                b')' | b']' => {
                    if closers.pop() != Some(ch) {
                        return Err(pos(start).error("mismatched closing delimiter"));
                    }
                }
                b'.' if bytes.get(i) == Some(&b'.') => i += 1,
                b'-' if bytes.get(i) == Some(&b'>') => i += 1,
                b'!' | b'=' | b'<' | b'>' if bytes.get(i) == Some(&b'=') => i += 1,
                b'/' | b'.' | b':' | b',' | b'+' | b'-' | b'*' | b'=' | b'<' | b'>' => {}
                b'\t' => return Err(pos(start).error("tabs are not allowed in source")),
                _ => return Err(pos(start).error("unsupported character in expression")),
            }
            tokens.push(Token {
                text: &code[start..i],
                at: pos(start),
            });
        }
        if closers.is_empty() {
            tokens.push(Token { text: NL, at: end });
        }
    }
    if !closers.is_empty() {
        return Err(end.error("unclosed delimiter"));
    }
    for _ in 0..indent / 4 {
        tokens.push(Token {
            text: DEDENT,
            at: end,
        });
    }
    tokens.push(Token { text: END, at: end });
    Ok(tokens)
}
