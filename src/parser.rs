//! Recursive descent for suites, precedence climbing for scalar expressions.
use crate::lexer::{DEDENT, END, INDENT, NL, Token, lex};
use crate::syntax::*;

pub fn parse(source: &str) -> Checked<Vec<Function>> {
    let mut parser = Parser {
        tokens: lex(source)?,
        index: 0,
    };
    let mut functions = Vec::new();
    while parser.current().text != END {
        functions.push(parser.function()?);
    }
    Ok(functions)
}

struct Parser<'s> {
    tokens: Vec<Token<'s>>,
    index: usize,
}

impl<'s> Parser<'s> {
    fn current(&self) -> Token<'s> {
        self.tokens[self.index]
    }
    fn take(&mut self, text: &str) -> bool {
        if self.current().text == text {
            self.index += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, text: &str) -> Checked<()> {
        if self.take(text) {
            Ok(())
        } else {
            let token = self.current();
            Err(token
                .at
                .error(format!("expected '{text}', found '{}'", token.text)))
        }
    }
    fn name(&mut self) -> Checked<String> {
        let tok = self.current();
        let name = tok.text;
        if !matches!(name.as_bytes()[0], b'a'..=b'z' | b'A'..=b'Z' | b'_')
            || matches!(
                name,
                "def"
                    | "if"
                    | "else"
                    | "return"
                    | "True"
                    | "False"
                    | "requires"
                    | "ensures"
                    | "bool"
                    | "i32"
                    | "and"
                    | "or"
                    | "not"
                    | "import"
                    | "class"
                    | "async"
                    | "await"
                    | "lambda"
                    | "nonlocal"
                    | "global"
                    | "del"
                    | "assert"
                    | "is"
                    | "with"
                    | "yield"
                    | "finally"
                    | "raise"
                    | "except"
                    | "for"
                    | "in"
                    | "while"
                    | "elif"
                    | "None"
                    | "pass"
                    | "try"
                    | "break"
                    | "continue"
                    | "as"
                    | "from"
                    | "match"
                    | "case"
                    | "let"
                    | "var"
                    | "move"
                    | "pub"
                    | "unsafe"
                    | "extern"
                    | "const"
                    | "struct"
                    | "enum"
                    | "kernel"
                    | "defer"
                    | "_"
            )
            || name.starts_with("__")
        {
            return Err(tok.at.error("expected an identifier"));
        }
        self.index += 1;
        Ok(name.into())
    }
    fn binding_name(&mut self) -> Checked<String> {
        if self.current().text == "result" {
            return Err(self.current().at.error("reserved name: result"));
        }
        self.name()
    }
    fn ty(&mut self) -> Checked<Type> {
        if self.take("i32") {
            Ok(Type::I32)
        } else if self.take("bool") {
            Ok(Type::Bool)
        } else {
            Err(self.current().at.error("expected i32 or bool annotation"))
        }
    }
    fn suite(&mut self) -> Checked<()> {
        self.expect(":")?;
        self.expect(NL)?;
        self.expect(INDENT)
    }
    fn function(&mut self) -> Checked<Function> {
        let at = self.current().at;
        if !self.take("def") {
            return Err(at.error("only function definitions allowed at module level"));
        }
        let name = self.binding_name()?;
        self.expect("(")?;
        let mut params = Vec::new();
        while self.current().text != ")" {
            let p = self.current().at;
            if params.len() == 6 {
                return Err(p.error("expected at most six parameters"));
            }
            let arg = self.binding_name()?;
            if params.iter().any(|(n, _)| n == &arg) {
                return Err(p.error("duplicate parameter"));
            }
            self.expect(":")?;
            params.push((arg, self.ty()?));
            if !self.take(",") {
                break;
            }
        }
        self.expect(")")?;
        self.expect("->")?;
        let result = self.ty()?;
        self.suite()?;
        let mut contracts = Vec::new();
        while matches!(self.current().text, "requires" | "ensures") {
            let at = self.current().at;
            let post = self.take("ensures");
            if !post {
                self.expect("requires")?;
            }
            self.expect("(")?;
            let condition = self.expr(1, 0)?;
            self.expect(")")?;
            self.expect(NL)?;
            contracts.push(Contract {
                at,
                post,
                condition,
            });
        }
        Ok(Function {
            at,
            name,
            params,
            result,
            contracts,
            body: self.block(0)?,
        })
    }

    // Each P0 suite ends in a return or two returning branches. No fallthrough.
    fn block(&mut self, depth: usize) -> Checked<Block> {
        if depth > 64 {
            return Err(self.current().at.error("branch nesting limit exceeded"));
        }
        let mut bindings = Vec::new();
        let exit = loop {
            let at = self.current().at;
            if self.take("return") {
                let value = self.expr(1, 0)?;
                self.expect(NL)?;
                break Exit::Return(at, value);
            }
            if self.take("if") {
                let cond = self.expr(1, 0)?;
                self.suite()?;
                let yes = self.block(depth + 1)?;
                self.expect("else")?;
                self.suite()?;
                let no = self.block(depth + 1)?;
                break Exit::Branch(cond, Box::new(yes), Box::new(no));
            }
            if self.current().text == DEDENT {
                return Err(at.error("function must return on every path"));
            }
            let name = self.binding_name()?;
            self.expect(":")?;
            let ty = self.ty()?;
            self.expect("=")?;
            let value = self.expr(1, 0)?;
            self.expect(NL)?;
            bindings.push(Binding {
                at,
                name,
                ty,
                value,
            });
        };
        self.expect(DEDENT)?;
        Ok(Block { bindings, exit })
    }

    fn expr(&mut self, min_prec: u8, depth: usize) -> Checked<Expr> {
        let at = self.current().at;
        if depth > 64 {
            return Err(at.error("expression nesting limit exceeded"));
        }
        let first = self.index;
        let mut left = self.primary(depth)?;
        let mut compared = false;
        loop {
            let op = match self.current().text {
                "+" => Op::Add,
                "-" => Op::Sub,
                "*" => Op::Mul,
                "<" => Op::Lt,
                "<=" => Op::Le,
                ">" => Op::Gt,
                ">=" => Op::Ge,
                "==" => Op::Eq,
                "!=" => Op::Ne,
                _ => break,
            };
            if op.precedence() < min_prec {
                break;
            }
            if op.precedence() == 1 {
                if compared {
                    return Err(self.current().at.error("chained comparison unsupported"));
                }
                compared = true;
            }
            // Nested parentheses can hide a long left spine. Count tokens
            // across all subexpressions before extending the tree again.
            if self.index - first > 256 {
                return Err(at.error("expression chain limit exceeded"));
            }
            self.index += 1;
            let right = self.expr(op.precedence() + 1, depth + 1)?;
            left = Expr {
                at,
                kind: ExprKind::Binary(op, Box::new(left), Box::new(right)),
            };
        }
        Ok(left)
    }

    fn primary(&mut self, depth: usize) -> Checked<Expr> {
        let at = self.current().at;
        let kind = if self.take("(") {
            let e = self.expr(1, depth + 1)?;
            self.expect(")")?;
            return Ok(e);
        } else if self.take("True") {
            ExprKind::Bool(true)
        } else if self.take("False") {
            ExprKind::Bool(false)
        } else if self.current().text == "-" || self.current().text.as_bytes()[0].is_ascii_digit() {
            let neg = self.take("-");
            let text = self.current().text;
            if !text.as_bytes()[0].is_ascii_digit() {
                return Err(at.error("expected integer literal"));
            }
            self.index += 1;
            ExprKind::Int(integer(text, neg, at)?)
        } else {
            let name = self.name()?;
            if self.take("(") {
                let mut args = Vec::new();
                while self.current().text != ")" {
                    args.push(self.expr(1, depth + 1)?);
                    if !self.take(",") {
                        break;
                    }
                }
                self.expect(")")?;
                ExprKind::Call(name, args)
            } else {
                ExprKind::Name(name)
            }
        };
        Ok(Expr { at, kind })
    }
}

fn integer(text: &str, negative: bool, at: Pos) -> Checked<i32> {
    let (radix, digits) = if let Some(s) = text.strip_prefix("0x") {
        (16, s)
    } else if let Some(s) = text.strip_prefix("0b") {
        (2, s)
    } else {
        (10, text)
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
        || (radix == 10 && text.starts_with('0') && text.len() > 1)
        || !digits.chars().all(|c| c == '_' || c.is_digit(radix))
    {
        return Err(at.error("invalid integer literal"));
    }
    // Parse the magnitude in i64 so -2147483648 is legal.
    let magnitude = i64::from_str_radix(&digits.replace('_', ""), radix)
        .map_err(|_| at.error("literal outside i32"))?;
    i32::try_from(if negative { -magnitude } else { magnitude })
        .map_err(|_| at.error("literal outside i32"))
}
