use lalrpop_util::lalrpop_mod;
use thiserror::Error;

use crate::lexer;

pub mod ast;
lalrpop_mod!(pub grammar);

#[derive(Debug, Error)]
pub enum ParserError {
    #[error("Invalid token: {0}")]
    LexerError(#[from] lexer::LexerError),
}

#[cfg(test)]
mod tests {
    use ariadne::{Color, Label, Report, Source};
    use lalrpop_util::ParseError;

    use super::*;

    use crate::test_foreach;

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("parser-{}", file_name.replace("/", "-"));
        let test_desc = format!("parser test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let actual_data = match grammar::ProgramParser::new().parse(lexer) {
            Ok(tree) => tree,
            Err(ParseError::UnrecognizedToken {
                token: (start, tok, end),
                expected,
            }) => {
                Report::build(ariadne::ReportKind::Error, (file_name, start..end))
                    .with_message("Encountered unexpected token!")
                    .with_label(
                        Label::new((file_name, start..end))
                            .with_message("Here".to_owned())
                            .with_color(Color::Red),
                    )
                    .with_note(format!("Expected tokens: [{}]", expected.join(", ")))
                    .finish()
                    .print((file_name, Source::from(file_contents)))
                    .unwrap();
                panic!();
            }
            Err(err) => panic!("{:?}", err),
        };

        insta::assert_yaml_snapshot!(test_name, actual_data, &test_desc);
    }

    test_foreach!(sample_test, parser);
}
