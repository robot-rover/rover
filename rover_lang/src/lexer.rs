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
}

#[derive(Debug, Logos, PartialEq, Serialize, Deserialize)]
#[logos(error = LexerError)]
pub enum Token {
    #[regex(r"#([^\n]*)", |lex| lex.slice().to_owned())]
    Comment(String),
    #[token("\n")]
    Newline,
    #[regex(r" +", |lex| lex.slice().as_bytes().len())]
    Whitespace(usize),

    #[token("func")]
    Func,
    #[token("var")]
    Var,
    #[token("val")]
    Val,
    #[token("ret")]
    Ret,
    #[token("pass")]
    Pass,

    #[token("(")]
    OpenParen,
    #[token(")")]
    CloseParen,
    #[token("[")]
    OpenBrace,
    #[token("]")]
    CloseBrace,

    #[token("<")]
    GreaterThan,
    #[token(">")]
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
    Range,
    #[token("->")]
    Returns,

    #[token("=")]
    Assign,
    #[token("+")]
    Add,
    #[token("-")]
    Subtract,
    #[token("*")]
    Multiply,
    #[token("/")]
    Divide,

    #[regex(r#""[^"]+""#, |lex| lex.slice().to_owned())]
    StringLiteral(String),
    #[regex(r"(\+|-)?\d+", |lex| lex.slice().parse())]
    IntLiteral(i64),
    #[regex(r"(\+|-)\d+\.(\d+)?", |lex| lex.slice().parse())]
    FloatLiteral(f64),

    #[regex(r"[a-zA-Z_][a-zA-Z0-9_]*", |lex| lex.slice().to_owned())]
    Ident(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("lexer-{}", file_name.replace("/", "-"));
        let test_desc = format!("Lexer test for {}", file_name);

        let tokens = Token::lexer(file_contents);

        let actual_data = tokens.into_iter().collect::<Result<Vec<_>, _>>().unwrap();

        insta::assert_yaml_snapshot!(test_name, actual_data, &test_desc);
    }

    #[test]
    fn basic_sample_test() {
        sample_test("basic.rov", include_str!("../../samples/basic.rov"));
    }
}
