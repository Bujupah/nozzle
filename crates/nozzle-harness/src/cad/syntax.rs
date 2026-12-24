use std::ops::Range;

use super::CadError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Undef,
    Bool(bool),
    Num(f64),
    Str(String),
    Var(String),
    List(Vec<Item>),
    Range(Box<Expr>, Option<Box<Expr>>, Box<Expr>),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Choose(Box<Expr>, Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Member(Box<Expr>, String),
    Call(String, Vec<Arg>),
    Let(Vec<Arg>, Box<Expr>),
}

/// One entry of a list literal, including list comprehensions.
#[derive(Debug, Clone)]
pub enum Item {
    One(Expr),
    Each(Box<Item>),
    For(Vec<Arg>, Box<Item>),
    If(Expr, Box<Item>, Option<Box<Item>>),
    Let(Vec<Arg>, Box<Item>),
}

#[derive(Debug, Clone)]
pub struct Arg {
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct ParamDef {
    pub name: String,
    pub default: Option<Expr>,
}

#[derive(Debug, Clone)]
pub struct Module {
    pub params: Vec<ParamDef>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub struct Function {
    pub params: Vec<ParamDef>,
    pub body: Expr,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Assign {
        name: String,
        value: Expr,
        /// Where the value sits in the source, so it can be edited in place.
        span: Range<usize>,
        line: usize,
    },
    Module(String, Module),
    Function(String, Function),
    Call {
        name: String,
        args: Vec<Arg>,
        children: Vec<Stmt>,
        line: usize,
    },
    If {
        test: Expr,
        yes: Vec<Stmt>,
        no: Vec<Stmt>,
        line: usize,
    },
    Block(Vec<Stmt>),
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Word(String),
    Sign(&'static str),
    End,
}

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    line: usize,
    span: Range<usize>,
}

const SIGNS: [&str; 28] = [
    "<=", ">=", "==", "!=", "&&", "||", "(", ")", "[", "]", "{", "}", ",", ";", ":", "?", "=", "+",
    "-", "*", "/", "%", "^", "<", ">", "!", "#", ".",
];
const MAX_NESTING: usize = 200;

pub fn parse(source: &str) -> Result<Vec<Stmt>, CadError> {
    let mut parser = Parser {
        tokens: tokenize(source)?,
        at: 0,
        depth: 0,
    };
    let mut stmts = Vec::new();
    while parser.peek() != &Tok::End {
        parser.statement(&mut stmts)?;
    }
    Ok(stmts)
}

fn tokenize(source: &str) -> Result<Vec<Token>, CadError> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let (mut i, mut line) = (0, 1);
    while i < bytes.len() {
        let rest = &source[i..];
        let c = rest.chars().next().unwrap_or(' ');
        let start = i;
        let tok = if c.is_whitespace() || c == '\u{feff}' {
            line += usize::from(c == '\n');
            i += c.len_utf8();
            continue;
        } else if rest.starts_with("//") {
            i += rest.find('\n').unwrap_or(rest.len());
            continue;
        } else if rest.starts_with("/*") {
            let len = rest
                .find("*/")
                .ok_or_else(|| CadError::parse(line, "this comment is never closed"))?;
            line += rest[..len].matches('\n').count();
            i += len + 2;
            continue;
        } else if c.is_ascii_digit()
            || (c == '.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            i = number_end(bytes, i);
            let text = &source[start..i];
            Tok::Num(
                text.parse()
                    .map_err(|_| CadError::parse(line, format!("“{text}” is not a number")))?,
            )
        } else if c.is_ascii_alphabetic() || c == '_' || c == '$' {
            i += 1;
            while bytes.get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_') {
                i += 1;
            }
            Tok::Word(source[start..i].to_string())
        } else if c == '"' {
            let (text, len) =
                string(rest).ok_or_else(|| CadError::parse(line, "this text is never closed"))?;
            i += len;
            Tok::Str(text)
        } else if let Some(sign) = SIGNS.iter().find(|s| rest.starts_with(**s)) {
            i += sign.len();
            Tok::Sign(sign)
        } else {
            return Err(CadError::parse(line, format!("unexpected character “{c}”")));
        };
        tokens.push(Token {
            tok,
            line,
            span: start..i,
        });
    }
    tokens.push(Token {
        tok: Tok::End,
        line,
        span: source.len()..source.len(),
    });
    Ok(tokens)
}

fn number_end(bytes: &[u8], mut i: usize) -> usize {
    while bytes.get(i).is_some_and(|b| b.is_ascii_digit() || *b == b'.') {
        i += 1;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        let digits = i + 1 + usize::from(matches!(bytes.get(i + 1), Some(b'+' | b'-')));
        if bytes.get(digits).is_some_and(u8::is_ascii_digit) {
            i = digits;
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
    }
    i
}

fn string(rest: &str) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut chars = rest.char_indices().skip(1);
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((out, at + 1)),
            '\\' => out.push(match chars.next()?.1 {
                'n' => '\n',
                't' => '\t',
                other => other,
            }),
            other => out.push(other),
        }
    }
    None
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.tokens[self.at].tok
    }

    fn line(&self) -> usize {
        self.tokens[self.at].line
    }

    fn next(&mut self) -> Tok {
        let tok = self.tokens[self.at].tok.clone();
        if self.at + 1 < self.tokens.len() {
            self.at += 1;
        }
        tok
    }

    fn is(&self, sign: &str) -> bool {
        matches!(self.peek(), Tok::Sign(s) if *s == sign)
    }

    fn eat(&mut self, sign: &str) -> bool {
        let found = self.is(sign);
        if found {
            self.next();
        }
        found
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.peek(), Tok::Word(w) if w == word)
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let found = self.is_word(word);
        if found {
            self.next();
        }
        found
    }

    fn need(&mut self, sign: &str) -> Result<(), CadError> {
        if self.eat(sign) {
            Ok(())
        } else {
            Err(self.unexpected(&format!("“{sign}”")))
        }
    }

    fn unexpected(&self, wanted: &str) -> CadError {
        let found = match self.peek() {
            Tok::Num(n) => n.to_string(),
            Tok::Str(s) => format!("\"{s}\""),
            Tok::Word(w) => format!("“{w}”"),
            Tok::Sign(s) => format!("“{s}”"),
            Tok::End => "the end of the file".into(),
        };
        CadError::parse(self.line(), format!("expected {wanted}, found {found}"))
    }

    fn name(&mut self) -> Result<String, CadError> {
        match self.peek() {
            Tok::Word(_) => match self.next() {
                Tok::Word(word) => Ok(word),
                _ => unreachable!("peeked a word"),
            },
            _ => Err(self.unexpected("a name")),
        }
    }

    fn nested<T>(
        &mut self,
        parse: impl FnOnce(&mut Self) -> Result<T, CadError>,
    ) -> Result<T, CadError> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return Err(CadError::parse(self.line(), "this is nested too deeply"));
        }
        let out = parse(self);
        self.depth -= 1;
        out
    }

    fn statement(&mut self, out: &mut Vec<Stmt>) -> Result<(), CadError> {
        self.nested(|p| p.statement_inner(out))
    }

    fn statement_inner(&mut self, out: &mut Vec<Stmt>) -> Result<(), CadError> {
        if self.eat(";") {
            return Ok(());
        }
        // `*` and `%` leave a part out of the result; `#` and `!` only affect previews.
        if self.eat("*") || self.eat("%") {
            return self.statement(&mut Vec::new());
        }
        if self.eat("#") || self.eat("!") {
            return self.statement(out);
        }
        if self.is("{") {
            out.push(Stmt::Block(self.block()?));
            return Ok(());
        }
        let line = self.line();
        let name = self.name()?;
        match name.as_str() {
            "include" | "use" => Err(CadError::parse(
                line,
                "other files are not available, so write everything in this one",
            )),
            "module" => {
                let name = self.name()?;
                let params = self.params()?;
                let body = self.body()?;
                out.push(Stmt::Module(name, Module { params, body }));
                Ok(())
            }
            "function" => {
                let name = self.name()?;
                let params = self.params()?;
                self.need("=")?;
                let body = self.expr()?;
                self.need(";")?;
                out.push(Stmt::Function(name, Function { params, body }));
                Ok(())
            }
            "if" => {
                self.need("(")?;
                let test = self.expr()?;
                self.need(")")?;
                let yes = self.body()?;
                let no = if self.eat_word("else") { self.body()? } else { Vec::new() };
                out.push(Stmt::If { test, yes, no, line });
                Ok(())
            }
            _ if self.eat("=") => {
                let start = self.tokens[self.at].span.start;
                let value = self.expr()?;
                let span = start..self.tokens[self.at - 1].span.end;
                self.need(";")?;
                out.push(Stmt::Assign {
                    name,
                    value,
                    span,
                    line,
                });
                Ok(())
            }
            _ => {
                let args = self.args()?;
                let children = if self.eat(";") { Vec::new() } else { self.body()? };
                out.push(Stmt::Call {
                    name,
                    args,
                    children,
                    line,
                });
                Ok(())
            }
        }
    }

    fn body(&mut self) -> Result<Vec<Stmt>, CadError> {
        if self.is("{") {
            return self.block();
        }
        let mut out = Vec::new();
        self.statement(&mut out)?;
        Ok(out)
    }

    fn block(&mut self) -> Result<Vec<Stmt>, CadError> {
        let line = self.line();
        self.need("{")?;
        let mut out = Vec::new();
        while !self.eat("}") {
            if self.peek() == &Tok::End {
                return Err(CadError::parse(line, "this block is never closed"));
            }
            self.statement(&mut out)?;
        }
        Ok(out)
    }

    fn params(&mut self) -> Result<Vec<ParamDef>, CadError> {
        self.need("(")?;
        let mut out = Vec::new();
        while !self.eat(")") {
            let name = self.name()?;
            let default = if self.eat("=") { Some(self.expr()?) } else { None };
            out.push(ParamDef { name, default });
            if !self.is(")") {
                self.need(",")?;
            }
        }
        Ok(out)
    }

    fn args(&mut self) -> Result<Vec<Arg>, CadError> {
        self.need("(")?;
        let mut out = Vec::new();
        while !self.eat(")") {
            let named = matches!(self.peek(), Tok::Word(_))
                && matches!(self.tokens.get(self.at + 1), Some(t) if t.tok == Tok::Sign("="));
            let name = if named { Some(self.name()?) } else { None };
            if named {
                self.need("=")?;
            }
            out.push(Arg {
                name,
                value: self.expr()?,
            });
            if !self.is(")") {
                self.need(",")?;
            }
        }
        Ok(out)
    }

    fn expr(&mut self) -> Result<Expr, CadError> {
        self.nested(Self::expr_inner)
    }

    fn expr_inner(&mut self) -> Result<Expr, CadError> {
        if self.eat_word("let") {
            let assigns = self.args()?;
            return Ok(Expr::Let(assigns, Box::new(self.expr()?)));
        }
        let test = self.binary(0)?;
        if !self.eat("?") {
            return Ok(test);
        }
        let yes = self.expr()?;
        self.need(":")?;
        let no = self.expr()?;
        Ok(Expr::Choose(Box::new(test), Box::new(yes), Box::new(no)))
    }

    fn binary(&mut self, level: usize) -> Result<Expr, CadError> {
        const LEVELS: [&[(&str, Op)]; 6] = [
            &[("||", Op::Or)],
            &[("&&", Op::And)],
            &[("==", Op::Eq), ("!=", Op::Ne)],
            &[("<=", Op::Le), (">=", Op::Ge), ("<", Op::Lt), (">", Op::Gt)],
            &[("+", Op::Add), ("-", Op::Sub)],
            &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Rem)],
        ];
        let Some(ops) = LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.binary(level + 1)?;
        while let Some((_, op)) = ops.iter().find(|(sign, _)| self.is(sign)) {
            self.next();
            let right = self.binary(level + 1)?;
            left = Expr::Binary(*op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, CadError> {
        if self.eat("-") {
            return Ok(match self.nested(Self::unary)? {
                Expr::Num(n) => Expr::Num(-n),
                other => Expr::Neg(Box::new(other)),
            });
        }
        if self.eat("+") {
            return self.nested(Self::unary);
        }
        if self.eat("!") {
            return Ok(Expr::Not(Box::new(self.nested(Self::unary)?)));
        }
        let base = self.postfix()?;
        if self.eat("^") {
            let power = self.nested(Self::unary)?;
            return Ok(Expr::Binary(Op::Pow, Box::new(base), Box::new(power)));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<Expr, CadError> {
        let mut out = self.atom()?;
        loop {
            if self.eat("[") {
                let index = self.expr()?;
                self.need("]")?;
                out = Expr::Index(Box::new(out), Box::new(index));
            } else if self.eat(".") {
                out = Expr::Member(Box::new(out), self.name()?);
            } else {
                return Ok(out);
            }
        }
    }

    fn atom(&mut self) -> Result<Expr, CadError> {
        match self.peek().clone() {
            Tok::Num(n) => {
                self.next();
                Ok(Expr::Num(n))
            }
            Tok::Str(s) => {
                self.next();
                Ok(Expr::Str(s))
            }
            Tok::Word(word) => {
                self.next();
                Ok(match word.as_str() {
                    "true" => Expr::Bool(true),
                    "false" => Expr::Bool(false),
                    "undef" => Expr::Undef,
                    "PI" => Expr::Num(std::f64::consts::PI),
                    "function" => {
                        return Err(CadError::parse(
                            self.line(),
                            "functions cannot be stored in variables here, so name them instead",
                        ))
                    }
                    _ if self.is("(") => Expr::Call(word, self.args()?),
                    _ => Expr::Var(word),
                })
            }
            Tok::Sign("(") => {
                self.next();
                let inner = self.expr()?;
                self.need(")")?;
                Ok(inner)
            }
            Tok::Sign("[") => {
                self.next();
                self.list()
            }
            Tok::Sign(_) | Tok::End => Err(self.unexpected("a value")),
        }
    }

    fn list(&mut self) -> Result<Expr, CadError> {
        let mut items = Vec::new();
        while !self.eat("]") {
            let item = self.item()?;
            if items.is_empty() && self.eat(":") {
                let Item::One(first) = item else {
                    return Err(self.unexpected("a number"));
                };
                let second = self.expr()?;
                let (step, end) = if self.eat(":") {
                    (Some(Box::new(second)), self.expr()?)
                } else {
                    (None, second)
                };
                self.need("]")?;
                return Ok(Expr::Range(Box::new(first), step, Box::new(end)));
            }
            items.push(item);
            if !self.is("]") {
                self.need(",")?;
            }
        }
        Ok(Expr::List(items))
    }

    fn item(&mut self) -> Result<Item, CadError> {
        self.nested(Self::item_inner)
    }

    fn item_inner(&mut self) -> Result<Item, CadError> {
        if self.eat_word("each") {
            return Ok(Item::Each(Box::new(self.item()?)));
        }
        if self.eat_word("for") {
            let assigns = self.args()?;
            return Ok(Item::For(assigns, Box::new(self.item()?)));
        }
        if self.eat_word("let") {
            let assigns = self.args()?;
            return Ok(Item::Let(assigns, Box::new(self.item()?)));
        }
        if self.eat_word("if") {
            self.need("(")?;
            let test = self.expr()?;
            self.need(")")?;
            let yes = self.item()?;
            let no = if self.eat_word("else") { Some(Box::new(self.item()?)) } else { None };
            return Ok(Item::If(test, Box::new(yes), no));
        }
        if self.is("(") && self.wraps_comprehension() {
            self.next();
            let inner = self.item()?;
            self.need(")")?;
            return Ok(inner);
        }
        Ok(Item::One(self.expr()?))
    }

    fn wraps_comprehension(&self) -> bool {
        matches!(
            self.tokens.get(self.at + 1).map(|t| &t.tok),
            Some(Tok::Word(w)) if matches!(w.as_str(), "for" | "each" | "if")
        )
    }
}
