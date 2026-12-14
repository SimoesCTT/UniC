use crate::error::{CompileError, Result};

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    // keywords
    Fn,
    Struct,
    Enum,
    Match,
    Import,
    Pub,
    Let,
    Mut,
    If,
    Else,
    While,
    For,
    In,
    Return,
    Break,
    Continue,
    Print,
    True,
    False,
    // punctuation / operators
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Dot,
    Comma,
    Semicolon,
    Colon,
    ColonColon,
    FatArrow,
    Arrow,    // ->
    DotDot,   // ..
    Assign,   // =
    EqEq,     // ==
    NotEq,    // !=
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    AndAnd,
    OrOr,
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
    pub col: usize,
}

pub fn lex(source: &str) -> Result<Vec<Token>> {
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut tokens = Vec::new();

    let peek = |chars: &Vec<char>, i: usize| -> char {
        if i < chars.len() {
            chars[i]
        } else {
            '\0'
        }
    };

    while i < chars.len() {
        let c = chars[i];
        let start_line = line;
        let start_col = col;

        // whitespace
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            col += 1;
            continue;
        }
        if c == '\n' {
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        // comments
        if c == '/' && peek(&chars, i + 1) == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
                col += 1;
            }
            continue;
        }
        if c == '/' && peek(&chars, i + 1) == '*' {
            i += 2;
            col += 2;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '*' && peek(&chars, i + 1) == '/' {
                    i += 2;
                    col += 2;
                    closed = true;
                    break;
                }
                if chars[i] == '\n' {
                    line += 1;
                    col = 1;
                    i += 1;
                } else {
                    i += 1;
                    col += 1;
                }
            }
            if !closed {
                return Err(CompileError::at(start_line, start_col, "unterminated block comment"));
            }
            continue;
        }
        // identifiers / keywords
        if c.is_ascii_alphabetic() || c == '_' {
            let mut s = String::new();
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                s.push(chars[i]);
                i += 1;
                col += 1;
            }
            let kind = match s.as_str() {
                "fn" => TokenKind::Fn,
                "struct" => TokenKind::Struct,
                "enum" => TokenKind::Enum,
                "match" => TokenKind::Match,
                "import" => TokenKind::Import,
                "pub" => TokenKind::Pub,
                "let" => TokenKind::Let,
                "mut" => TokenKind::Mut,
                "if" => TokenKind::If,
                "else" => TokenKind::Else,
                "while" => TokenKind::While,
                "for" => TokenKind::For,
                "in" => TokenKind::In,
                "return" => TokenKind::Return,
                "break" => TokenKind::Break,
                "continue" => TokenKind::Continue,
                "print" => TokenKind::Print,
                "true" => TokenKind::True,
                "false" => TokenKind::False,
                _ => TokenKind::Ident(s),
            };
            tokens.push(Token { kind, line: start_line, col: start_col });
            continue;
        }
        // numbers
        if c.is_ascii_digit() {
            let mut s = String::new();
            let mut is_float = false;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '_') {
                if chars[i] != '_' {
                    s.push(chars[i]);
                }
                i += 1;
                col += 1;
            }
            // fractional part, but not the `..` range operator
            if peek(&chars, i) == '.' && peek(&chars, i + 1).is_ascii_digit() {
                is_float = true;
                s.push('.');
                i += 1;
                col += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    s.push(chars[i]);
                    i += 1;
                    col += 1;
                }
            }
            if peek(&chars, i) == 'e' || peek(&chars, i) == 'E' {
                // exponent only if followed by digit or sign+digit
                let n1 = peek(&chars, i + 1);
                let n2 = peek(&chars, i + 2);
                if n1.is_ascii_digit() || ((n1 == '+' || n1 == '-') && n2.is_ascii_digit()) {
                    is_float = true;
                    s.push('e');
                    i += 1;
                    col += 1;
                    if peek(&chars, i) == '+' || peek(&chars, i) == '-' {
                        s.push(chars[i]);
                        i += 1;
                        col += 1;
                    }
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        s.push(chars[i]);
                        i += 1;
                        col += 1;
                    }
                }
            }
            if is_float {
                let v: f64 = s.parse().map_err(|_| {
                    CompileError::at(start_line, start_col, format!("invalid float literal `{s}`"))
                })?;
                tokens.push(Token { kind: TokenKind::Float(v), line: start_line, col: start_col });
            } else {
                let v: i64 = s.parse().map_err(|_| {
                    CompileError::at(
                        start_line,
                        start_col,
                        format!("integer literal `{s}` is out of range for int (i64)"),
                    )
                })?;
                tokens.push(Token { kind: TokenKind::Int(v), line: start_line, col: start_col });
            }
            continue;
        }
        // strings
        if c == '"' {
            i += 1;
            col += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '"' {
                    i += 1;
                    col += 1;
                    closed = true;
                    break;
                }
                if ch == '\n' {
                    return Err(CompileError::at(start_line, start_col, "unterminated string literal"));
                }
                if ch == '\\' {
                    let esc = peek(&chars, i + 1);
                    let decoded = match esc {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '0' => '\0',
                        '\\' => '\\',
                        '"' => '"',
                        '\'' => '\'',
                        _ => {
                            return Err(CompileError::at(
                                line,
                                col,
                                format!("unknown escape sequence `\\{esc}`"),
                            ))
                        }
                    };
                    s.push(decoded);
                    i += 2;
                    col += 2;
                } else {
                    s.push(ch);
                    i += 1;
                    col += 1;
                }
            }
            if !closed {
                return Err(CompileError::at(start_line, start_col, "unterminated string literal"));
            }
            tokens.push(Token { kind: TokenKind::Str(s), line: start_line, col: start_col });
            continue;
        }
        // punctuation, two-char operators first
        let two = (c, peek(&chars, i + 1));
        let (kind, len): (TokenKind, usize) = match two {
            ('-', '>') => (TokenKind::Arrow, 2),
            ('.', '.') => (TokenKind::DotDot, 2),
            ('=', '=') => (TokenKind::EqEq, 2),
            ('=', '>') => (TokenKind::FatArrow, 2),
            (':', ':') => (TokenKind::ColonColon, 2),
            ('!', '=') => (TokenKind::NotEq, 2),
            ('<', '=') => (TokenKind::Le, 2),
            ('>', '=') => (TokenKind::Ge, 2),
            ('&', '&') => (TokenKind::AndAnd, 2),
            ('|', '|') => (TokenKind::OrOr, 2),
            _ => match c {
                '(' => (TokenKind::LParen, 1),
                ')' => (TokenKind::RParen, 1),
                '{' => (TokenKind::LBrace, 1),
                '}' => (TokenKind::RBrace, 1),
                '[' => (TokenKind::LBracket, 1),
                ']' => (TokenKind::RBracket, 1),
                '.' => (TokenKind::Dot, 1),
                ',' => (TokenKind::Comma, 1),
                ';' => (TokenKind::Semicolon, 1),
                ':' => (TokenKind::Colon, 1),
                '=' => (TokenKind::Assign, 1),
                '<' => (TokenKind::Lt, 1),
                '>' => (TokenKind::Gt, 1),
                '+' => (TokenKind::Plus, 1),
                '-' => (TokenKind::Minus, 1),
                '*' => (TokenKind::Star, 1),
                '/' => (TokenKind::Slash, 1),
                '%' => (TokenKind::Percent, 1),
                '!' => (TokenKind::Bang, 1),
                _ => {
                    return Err(CompileError::at(
                        start_line,
                        start_col,
                        format!("unexpected character `{c}`"),
                    ))
                }
            },
        };
        tokens.push(Token { kind, line: start_line, col: start_col });
        i += len;
        col += len;
    }
    tokens.push(Token { kind: TokenKind::Eof, line, col });
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_range_without_eating_float() {
        let toks = lex("for i in 0..10 { let x = 1.5; }").unwrap();
        assert!(toks.iter().any(|t| t.kind == TokenKind::DotDot));
        assert!(toks.iter().any(|t| t.kind == TokenKind::Float(1.5)));
    }

    #[test]
    fn lexes_string_escapes() {
        let toks = lex(r#""a\nb\"c""#).unwrap();
        assert_eq!(toks[0].kind, TokenKind::Str("a\nb\"c".to_string()));
    }
}
