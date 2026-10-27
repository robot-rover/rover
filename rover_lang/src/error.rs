use std::range::Range;

use ariadne::{Color, Config, Label, Report, Span};
use lalrpop_util::ParseError;

use crate::{
    lexer::{LexerError, SpannedLexerError},
    parser::ParserError,
};

#[derive(Clone, Copy, Debug)]
pub struct RoverSpan<'a> {
    pub src: &'a str,
    pub range: Range<usize>,
}

impl<'a> RoverSpan<'a> {
    pub fn new(src: &'a str, range: Range<usize>) -> Self {
        Self { src, range }
    }
}

impl<'a> Span for RoverSpan<'a> {
    type SourceId = &'a str;

    fn source(&self) -> &Self::SourceId {
        &self.src
    }

    fn start(&self) -> usize {
        self.range.start
    }

    fn end(&self) -> usize {
        self.range.end
    }
}

pub fn render_lexer_error<'a>(
    error: &SpannedLexerError,
    file_name: &'a str,
    config: Config,
) -> Report<'a, RoverSpan<'a>> {
    let SpannedLexerError { span, error } = error;
    let span = RoverSpan::new(file_name, *span);
    let message = format!("{}", error);
    let builder = Report::build(ariadne::ReportKind::Error, span)
        .with_config(config)
        .with_message(message)
        .with_label(
            Label::new(span)
                .with_message("Here".to_owned())
                .with_color(Color::Red),
        );
    let builder = match error {
        LexerError::ParseIntError(parse_int_error) => {
            builder.with_note(format!("{}", parse_int_error))
        }
        LexerError::WhitespaceError => {
            builder.with_note("This indentation level does not match any blocks above it")
        }
        _ => builder,
    };

    builder.finish()
}

pub fn render_parser_error<'a>(
    error: &ParserError,
    file_name: &'a str,
    config: Config,
) -> Report<'a, RoverSpan<'a>> {
    let (message, span, expected) = match error {
        ParseError::UnrecognizedEof { location, expected } => (
            "Unexpected end of file".into(),
            *location..*location,
            Some(expected),
        ),
        ParseError::UnrecognizedToken {
            token: (start, tok, end),
            expected,
        } => (
            // TODO: this won't match "expected", can copy __TERMINALS from grammar.rs to fix
            format!("Unexpected token: `{}`", Into::<&str>::into(tok)),
            *start..*end,
            Some(expected),
        ),
        ParseError::ExtraToken {
            token: (start, tok, end),
        } => (
            format!("Extra token: `{}`", Into::<&str>::into(tok)),
            *start..*end,
            None,
        ),
        ParseError::User { error } => return render_lexer_error(error, file_name, config),
        ParseError::InvalidToken { .. } => unreachable!("Not using the lalrpop lexer"),
    };
    let span = RoverSpan::new(file_name, span.into());
    let mut builder = Report::build(ariadne::ReportKind::Error, span)
        .with_config(config)
        .with_message(message)
        .with_label(
            Label::new(span)
                .with_message("Here".to_owned())
                .with_color(Color::Red),
        );
    if let Some(expected) = expected {
        builder = builder.with_note(format!("Expected tokens: [{}]", expected.join(", ")));
    }

    builder.finish()
}
