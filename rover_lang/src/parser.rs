use lalrpop_util::{ParseError, lalrpop_mod};

use crate::lexer::{SpannedLexerError, Token};

pub mod ast;
lalrpop_mod!(pub grammar);

pub type ParserError = ParseError<usize, Token, SpannedLexerError>;

#[cfg(test)]
mod tests {
    use ariadne::Source;

    use super::*;

    use crate::{
        error::render_parser_error,
        lexer, test_lexer, test_parser, test_simple,
        test_util::{test_config, trim_ends},
    };

    fn parser_test(file_name: &str, file_contents: &str) {
        let test_name = file_name.replace("/", "-");

        let lexer = lexer::Lexer::new(file_contents);

        let actual_data = grammar::ProgramParser::new().parse(lexer).unwrap();

        insta::assert_yaml_snapshot!(test_name, actual_data, {
            ".**.span" => "#",
            ".**.key_span" => "#"
        });
    }
    test_simple!(parser_test);

    fn error_test(file_name: &str, file_contents: &str) {
        let test_name = file_name.replace("/", "-");
        let test_desc = format!("parser test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let error = grammar::ProgramParser::new().parse(lexer).unwrap_err();

        let mut report = Vec::new();
        let message = render_parser_error(&error, file_name, test_config());
        message
            .write_for_stdout((file_name, Source::from(file_contents)), &mut report)
            .unwrap();
        let report_string = trim_ends(String::from_utf8(report).unwrap());

        insta::assert_snapshot!(test_name, report_string, &test_desc);
    }
    test_lexer!(error_test);
    test_parser!(error_test);
}
