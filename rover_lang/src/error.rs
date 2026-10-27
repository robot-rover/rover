use std::range::Range;

use ariadne::{Cache, Color, Config, Label, Report, Span};

use crate::lexer::{LexerError, SpannedLexerError};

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
