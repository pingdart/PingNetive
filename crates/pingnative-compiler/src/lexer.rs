//! Lexer for TypeScript + TSX component files with exact source byte spans.

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Number(f64, bool),
    StringLit(String),
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LAngle,
    RAngle,
    LtEq,
    GtEq,
    Slash,
    Percent,
    Equal,
    EqEq,
    NotEq,
    Arrow,
    AndAnd,
    OrOr,
    QuestionQuestion,
    QuestionDot,
    Question,
    Plus,
    Minus,
    Star,
    Bang,
    Comma,
    Colon,
    Semicolon,
    DotDotDot,
    Dot,
    Symbol(char),
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub struct CompileError {
    pub code: String,
    pub file: Option<String>,
    pub message: String,
    pub line: usize,
    pub col: usize,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(file) = &self.file {
            write!(
                f,
                "{}: {}\n\nFile: {}:{}:{}",
                self.code, self.message, file, self.line, self.col
            )
        } else {
            write!(
                f,
                "{}: {} ({}:{})",
                self.code, self.message, self.line, self.col
            )
        }
    }
}

impl std::error::Error for CompileError {}

pub fn tokenize(src: &str) -> Result<Vec<Token>, CompileError> {
    let mut tokens = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut line = 1usize;
    let mut col = 1usize;

    while i < bytes.len() {
        let ch = src[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();

        if ch == '\n' {
            i += ch_len;
            line += 1;
            col = 1;
            continue;
        }
        if ch.is_whitespace() {
            i += ch_len;
            col += 1;
            continue;
        }

        // Line comments
        if src[i..].starts_with("//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // Block comments
        if src[i..].starts_with("/*") {
            i += 2;
            col += 2;
            while i < bytes.len() && !src[i..].starts_with("*/") {
                let c = src[i..].chars().next().unwrap();
                if c == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                i += c.len_utf8();
            }
            i = (i + 2).min(bytes.len());
            continue;
        }

        let start = i;
        let start_col = col;

        // Strings & template literals (`...` supporting ${...} interpolations)
        if ch == '"' || ch == '\'' || ch == '`' {
            let quote = ch;
            i += 1;
            col += 1;
            let mut val = String::new();
            while i < bytes.len() {
                let c = src[i..].chars().next().unwrap();
                if c == quote {
                    break;
                }
                if quote == '`' && c == '$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                    i += 2;
                    col += 2;
                    let mut expr_depth = 1usize;
                    let mut expr_quote: Option<u8> = None;
                    while i < bytes.len() && expr_depth > 0 {
                        let ec = src[i..].chars().next().unwrap();
                        if let Some(eq) = expr_quote {
                            if ec == '\\' && i + 1 < bytes.len() {
                                i += 2;
                                col += 2;
                                continue;
                            }
                            if ec as u32 == eq as u32 {
                                expr_quote = None;
                            }
                        } else {
                            match ec {
                                '"' | '\'' | '`' => expr_quote = Some(ec as u8),
                                '{' => expr_depth += 1,
                                '}' => expr_depth -= 1,
                                _ => {}
                            }
                        }
                        if ec == '\n' {
                            line += 1;
                            col = 1;
                        } else {
                            col += 1;
                        }
                        i += ec.len_utf8();
                    }
                    if !val.ends_with(' ') && !val.is_empty() {
                        val.push(' ');
                    }
                    continue;
                }
                if c == '\\' && i + 1 < bytes.len() {
                    let next = src[i + 1..].chars().next().unwrap();
                    match next {
                        'n' => val.push('\n'),
                        't' => val.push('\t'),
                        'r' => val.push('\r'),
                        other => val.push(other),
                    }
                    i += 1 + next.len_utf8();
                    col += 2;
                } else {
                    if c == '\n' {
                        line += 1;
                        col = 1;
                    } else {
                        col += 1;
                    }
                    val.push(c);
                    i += c.len_utf8();
                }
            }
            if i >= bytes.len() {
                return Err(CompileError {
                    code: "PING-E0001".into(),
                    file: None,
                    message: "Unterminated string literal".into(),
                    line,
                    col: start_col,
                });
            }
            i += 1;
            col += 1;
            let final_val = if quote == '`' {
                val.trim().to_string()
            } else {
                val
            };
            tokens.push(Token {
                kind: TokenKind::StringLit(final_val),
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }

        // Numbers
        if ch.is_ascii_digit() {
            let mut is_float = false;
            while i < bytes.len() {
                let b = bytes[i];
                if b.is_ascii_digit() {
                    i += 1;
                    col += 1;
                } else if b == b'.' && !is_float {
                    is_float = true;
                    i += 1;
                    col += 1;
                } else {
                    break;
                }
            }
            let raw = &src[start..i];
            let num: f64 = raw.parse().map_err(|_| CompileError {
                code: "PING-E0002".into(),
                file: None,
                message: format!("Invalid number literal `{raw}`"),
                line,
                col: start_col,
            })?;
            tokens.push(Token {
                kind: TokenKind::Number(num, is_float),
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }

        // Identifiers / keywords
        if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' {
            while i < bytes.len() {
                let b = bytes[i];
                if b.is_ascii_alphanumeric() || b == b'_' || b == b'$' {
                    i += 1;
                    col += 1;
                } else {
                    break;
                }
            }
            let ident = src[start..i].to_string();
            tokens.push(Token {
                kind: TokenKind::Ident(ident),
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }

        if src[i..].starts_with("=>") {
            i += 2;
            col += 2;
            tokens.push(Token {
                kind: TokenKind::Arrow,
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }
        if src[i..].starts_with("...") {
            i += 3;
            col += 3;
            tokens.push(Token {
                kind: TokenKind::DotDotDot,
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }
        if src[i..].starts_with("===") || src[i..].starts_with("!==") {
            let kind = if src[i..].starts_with("===") {
                TokenKind::EqEq
            } else {
                TokenKind::NotEq
            };
            i += 3;
            col += 3;
            tokens.push(Token {
                kind,
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }
        if src[i..].starts_with("==") || src[i..].starts_with("!=") {
            let kind = if src[i..].starts_with("==") {
                TokenKind::EqEq
            } else {
                TokenKind::NotEq
            };
            i += 2;
            col += 2;
            tokens.push(Token {
                kind,
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }
        if src[i..].starts_with("<=") || src[i..].starts_with(">=") {
            let kind = if src[i..].starts_with("<=") {
                TokenKind::LtEq
            } else {
                TokenKind::GtEq
            };
            i += 2;
            col += 2;
            tokens.push(Token {
                kind,
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }
        if src[i..].starts_with("?.")
            && !src
                .as_bytes()
                .get(i + 2)
                .is_some_and(|b| b.is_ascii_digit())
        {
            i += 2;
            col += 2;
            tokens.push(Token {
                kind: TokenKind::QuestionDot,
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }
        if src[i..].starts_with("??") {
            i += 2;
            col += 2;
            tokens.push(Token {
                kind: TokenKind::QuestionQuestion,
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }
        if src[i..].starts_with("&&") || src[i..].starts_with("||") {
            let kind = if src[i..].starts_with("&&") {
                TokenKind::AndAnd
            } else {
                TokenKind::OrOr
            };
            i += 2;
            col += 2;
            tokens.push(Token {
                kind,
                start,
                end: i,
                line,
                col: start_col,
            });
            continue;
        }

        let kind = match ch {
            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            '{' => TokenKind::LBrace,
            '}' => TokenKind::RBrace,
            '[' => TokenKind::LBracket,
            ']' => TokenKind::RBracket,
            '<' => TokenKind::LAngle,
            '>' => TokenKind::RAngle,
            '/' => TokenKind::Slash,
            '%' => TokenKind::Percent,
            '=' => TokenKind::Equal,
            '?' => TokenKind::Question,
            '+' => TokenKind::Plus,
            '-' => TokenKind::Minus,
            '*' => TokenKind::Star,
            '!' => TokenKind::Bang,
            ',' => TokenKind::Comma,
            ':' => TokenKind::Colon,
            ';' => TokenKind::Semicolon,
            '.' => TokenKind::Dot,
            other => TokenKind::Symbol(other),
        };
        i += ch_len;
        col += 1;
        tokens.push(Token {
            kind,
            start,
            end: i,
            line,
            col: start_col,
        });
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        start: bytes.len(),
        end: bytes.len(),
        line,
        col,
    });
    Ok(tokens)
}
