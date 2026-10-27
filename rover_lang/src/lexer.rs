use std::{num, range::Range};

use logos::Logos;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Default, Clone, Debug, Error, PartialEq)]
pub enum LexerError {
    #[error("Invalid integer literal")]
    ParseIntError(#[from] num::ParseIntError),
    #[error("Invalid float literal")]
    ParseFloatError(#[from] num::ParseFloatError),
    #[default]
    #[error("Invalid token")]
    InvalidToken,
    #[error("Invalid whitespace")]
    WhitespaceError,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpannedLexerError {
    #[serde(skip)]
    error: LexerError,
    #[serde(with = "crate::util::range_serde")]
    span: Range<usize>,
}

#[derive(Clone, Debug, Logos, PartialEq, Serialize, Deserialize)]
#[logos(error = LexerError)]
#[logos(skip r"#[^\n]*")]
pub enum Token {
    //#[regex(r"#([^\n]*)", |lex| lex.slice().to_owned())]
    //Comment(String),
    #[regex("\n( *)", |lex| lex.slice().as_bytes().len()-1)]
    NewlineIndent(usize),
    #[regex(r" +")]
    Whitespace,

    Newline,
    OpenBlock,
    CloseBlock,

    #[token("func")]
    Func,
    #[token("proc")]
    Proc,
    #[token("var")]
    Var,
    #[token("val")]
    Val,
    #[token("ret")]
    Ret,
    #[token("pass")]
    Pass,
    #[token("in")]
    In,
    #[token("for")]
    For,
    #[token("while")]
    While,
    #[token("if")]
    If,
    #[token("else")]
    Else,

    #[token("(")]
    OpenParen,
    #[token(")")]
    CloseParen,
    #[token("[")]
    OpenBrace,
    #[token("]")]
    CloseBrace,

    #[token("!")]
    Not,
    #[token(">")]
    GreaterThan,
    #[token("<")]
    LessThan,
    #[token("==")]
    Equals,

    #[token(":")]
    Colon,
    #[token(",")]
    Comma,
    #[token(".")]
    Period,
    #[token("..")]
    DoublePeriod,
    #[token("->")]
    Returns,

    #[token("+")]
    Add,
    #[token("-")]
    Subtract,
    #[token("*")]
    Multiply,
    #[token("/")]
    Divide,

    #[token("=")]
    Assign,
    #[token("+=")]
    AddAssign,
    #[token("*=")]
    MulAssign,

    #[regex(r#""[^"]+""#, |lex| lex.slice().to_owned())]
    StringLiteral(String),
    #[regex(r"\d+", |lex| lex.slice().parse())]
    IntLiteral(i64),
    #[regex(r"\d+\.\d+", |lex| lex.slice().parse())]
    FloatLiteral(f64),
    #[regex(r"(true|false)", |lex| match lex.slice() { "true" => true, "false" => false, _ => unreachable!() })]
    BoolLiteral(bool),

    #[regex(r"[a-zA-Z_][a-zA-Z0-9_]*", |lex| lex.slice().to_owned())]
    Ident(String),
}

pub type Spanned<Tok, Loc, Error> = Result<(Loc, Tok, Loc), Error>;

fn in_span(res: Result<Token, LexerError>, span: Range<usize>) -> Spanned<Token, usize, SpannedLexerError> {
    match res {
        Ok(tok) => Ok((span.start, tok, span.end)),
        Err(error) => Err(SpannedLexerError { error, span }),
    }
}

pub struct Lexer<'a> {
    first: bool,
    indent_stack: Vec<usize>,
    peeked: Vec<(Token, Range<usize>)>,
    logos: logos::Lexer<'a, Token>,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str) -> Self {
        Self {
            first: true,
            indent_stack: vec![],
            peeked: vec![],
            logos: Token::lexer(input),
        }
    }

    fn span(&self) -> Range<usize> {
        self.logos.span().into()
    }

    fn current_indent(&self) -> usize {
        self.indent_stack.last().cloned().unwrap_or(0)
    }

    fn handle_newline(&mut self, mut amt: usize) -> Spanned<Token, usize, SpannedLexerError> {
        // Skip empty lines
        let mut whitespace_span = self.span();
        loop {
            match self.logos.next() {
                Some(Ok(Token::NewlineIndent(new_amt))) => {
                    amt = new_amt;
                    whitespace_span = self.span();
                },
                Some(Ok(other_tok)) => {
                    self.peeked.push((other_tok, self.span()));
                    break;
                }
                None => break,
                Some(Err(e)) => return in_span(Err(e), self.span()),
            }
        }

        let mut closed = false;
        while let Some(st_amt) = self.indent_stack.pop() {
            if st_amt > amt {
                closed = true;
                // TODO: Indicies
                self.peeked.push((Token::CloseBlock, whitespace_span));
            } else {
                self.indent_stack.push(st_amt);
                break;
            }
        }

        if self.current_indent() < amt && !closed {
            self.peeked.push((Token::OpenBlock, whitespace_span));
            self.indent_stack.push(amt);
        }

        let res = if self.current_indent() != amt {
            // TODO: Recover to next reasonable whitespace
            Err(LexerError::WhitespaceError)
        } else {
            Ok(Token::Newline)
        };
        in_span(res, whitespace_span)
    }
}

impl<'a> Iterator for Lexer<'a> {
    type Item = Spanned<Token, usize, SpannedLexerError>;

    fn next(&mut self) -> Option<Self::Item> {
        // Return pending tokens
        if let Some((tok, span)) = self.peeked.pop() {
            return Some(in_span(Ok(tok), span));
        }

        // Skip whitespace
        let next = loop {
            match self.logos.next()? {
                Ok(Token::Whitespace) if self.first => break Err(LexerError::WhitespaceError),
                Ok(Token::Whitespace) => {},
                other => break other,
            }
        };
        self.first = false;

        // If it is a newline indent, update the whitespace stack and return a
        // normal newline token.
        if let Ok(Token::NewlineIndent(amt)) = next {
            Some(self.handle_newline(amt))
        } else {
            Some(in_span(next, self.span()))
        }

    }
}

#[cfg(test)]
mod tests {
    use crate::{Lexer, lexer::Token, test_lexer, test_simple};

    fn lexer_test(file_name: &str, file_contents: &str) {
        let test_name = format!("lexer-{}", file_name.replace("/", "-"));
        let test_desc = format!("lexer test for {}", file_name);

        let tokens = Lexer::new(file_contents);

        let actual_data = tokens
            .into_iter()
            .map(|res| res.map(|(_s, tok, _e)| tok))
            .collect::<Vec<_>>();

        if let Ok(clean) = actual_data.iter().cloned().collect::<Result<Vec<_>, _>>() {
            insta::assert_yaml_snapshot!(test_name, clean, &test_desc);
        } else {
            insta::assert_yaml_snapshot!(test_name, actual_data, &test_desc);
        }
    }

    test_simple!(lexer_test);

    // TODO: should render compiler errors for these ones
    test_lexer!(lexer_test);
}
