use std::num;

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

pub struct Lexer<'a> {
    first: bool,
    indent_stack: Vec<usize>,
    peeked: Vec<Token>,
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

    fn current_indent(&self) -> usize {
        self.indent_stack.last().cloned().unwrap_or(0)
    }

    fn handle_newline(&mut self, mut amt: usize) -> Result<(), LexerError> {
        // Skip empty lines
        loop {
            match self.logos.next() {
                Some(Ok(Token::NewlineIndent(new_amt))) => amt = new_amt,
                Some(Ok(other_tok)) => {
                    self.peeked.push(other_tok);
                    break;
                }
                Some(Err(err)) => return Err(err),
                None => break,
            }
        }

        let mut closed = false;
        while let Some(st_amt) = self.indent_stack.last().cloned() {
            if st_amt > amt {
                closed = true;
                self.indent_stack.pop().unwrap();
                // TODO: Indicies
                self.peeked.push(Token::CloseBlock);
            } else {
                break;
            }
        }

        if self.current_indent() < amt && !closed {
            self.peeked.push(Token::OpenBlock);
            self.indent_stack.push(amt);
        }

        if self.current_indent() != amt {
            // TODO: Recover to next reasonable whitespace
            Err(LexerError::WhitespaceError)
        } else {
            Ok(())
        }
    }
}

impl<'a> Iterator for Lexer<'a> {
    type Item = Spanned<Token, usize, LexerError>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(peeked) = self.peeked.pop() {
            let span = self.logos.span();
            return Some(Ok((span.start, peeked, span.end)));
        }

        let res = self
            .logos
            .next()
            .and_then(|tok| match tok {
                Ok(Token::Whitespace) if self.first => Some(Err(LexerError::WhitespaceError)),
                Ok(Token::Whitespace) => self.logos.next(),
                Ok(Token::NewlineIndent(amt)) => {
                    Some(self.handle_newline(amt).map(|_unit| Token::Newline))
                }
                other => Some(other),
            })?
            .map(|tok| {
                let span = self.logos.span();
                (span.start, tok, span.end)
            });
        self.first = false;
        return Some(res);
    }
}

#[cfg(test)]
mod tests {
    use crate::{Lexer, test_foreach};

    fn lexer_test(file_name: &str, file_contents: &str) {
        let test_name = format!("lexer-{}", file_name.replace("/", "-"));
        let test_desc = format!("lexer test for {}", file_name);

        let tokens = Lexer::new(file_contents);

        let actual_data = tokens
            .into_iter()
            .map(|res| res.map(|(_, tok, _)| tok))
            .collect::<Result<Vec<_>, _>>()
            .unwrap();

        insta::assert_yaml_snapshot!(test_name, actual_data, &test_desc);
    }
    test_foreach!(lexer_test);

    mod logos {
        use logos::Logos;

        use crate::{lexer::Token, test_foreach};

        fn logos_test(file_name: &str, file_contents: &str) {
            let test_name = format!("logos-{}", file_name.replace("/", "-"));
            let test_desc = format!("Logos test for {}", file_name);

            let tokens = Token::lexer(file_contents);

            let actual_data = tokens.into_iter().collect::<Result<Vec<_>, _>>().unwrap();

            insta::assert_yaml_snapshot!(test_name, actual_data, &test_desc);
        }

        test_foreach!(logos_test);
    }
}
