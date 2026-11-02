use std::ops::Range;

use ariadne::{Color, Config, Label, Report};
use itertools::Itertools;
use lalrpop_util::ParseError;

use crate::{
    NotEnoughDimsReason, RenderedFunc, ResolvedType, TypeUnificationError, TypingError,
    lexer::{LexerError, SpannedLexerError},
    parser::ParserError,
};

pub type Span = Range<usize>;

#[derive(Clone, Debug)]
pub struct FSpan<'a> {
    pub src: &'a str,
    pub range: Span,
}

impl<'a> FSpan<'a> {
    pub fn new(src: &'a str, range: Range<usize>) -> Self {
        Self { src, range }
    }
}

impl<'a> ariadne::Span for FSpan<'a> {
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
) -> Report<'a, FSpan<'a>> {
    let SpannedLexerError { span, error } = error;
    let span = FSpan::new(file_name, span.clone());
    let message = format!("{}", error);
    let builder = Report::build(ariadne::ReportKind::Error, span.clone())
        .with_config(config)
        .with_message(message)
        .with_label(
            Label::new(span.clone())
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
) -> Report<'a, FSpan<'a>> {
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
    let span = FSpan::new(file_name, span.clone());
    let mut builder = Report::build(ariadne::ReportKind::Error, span.clone())
        .with_config(config)
        .with_message(message)
        .with_label(
            Label::new(span.clone())
                .with_message("Here".to_owned())
                .with_color(Color::Red),
        );
    if let Some(expected) = expected {
        builder = builder.with_note(format!("Expected tokens: [{}]", expected.join(", ")));
    }

    builder.finish()
}

pub fn render_typing_error<'a>(
    error: &TypingError,
    file_name: &'a str,
    config: Config,
) -> Report<'a, FSpan<'a>> {
    let (message, span) = match error {
        TypingError::FixedDimTooLarge(_size, span) => (
            format!("This dimension is too large, it must fit within 32 bits"),
            span.clone(),
        ),
        TypingError::UnknownIdent(ident) => (
            format!(
                "The identifier `{}` is not declared in this scope",
                ident.name.as_str()
            ),
            ident.span.clone(),
        ),
        TypingError::VariableInDimContext(ident) => (
            format!(
                "The identifier `{}` is a variable, but a dim was expected",
                ident.name.as_str()
            ),
            ident.span.clone(),
        ),
        TypingError::UnknownType(ident) => (
            format!(
                "The type `{}` is is not declared in this scope",
                ident.name.as_str()
            ),
            ident.span.clone(),
        ),
        TypingError::AmbiguousType(resolved_type, span) => (
            format!(
                "The type of this expression, `{:?}`, could not be fully inferred",
                resolved_type
            ),
            span.clone(),
        ),
        TypingError::WrongNumberOfArgs {
            span,
            function: _,
            args,
            params,
        } => (
            format!(
                "This function has {} parameters, but this call site has {} arguments",
                params, args
            ),
            span.clone(),
        ),
        TypingError::NoContractResolver {
            contract,
            resolve_site,
        } => {
            let rendered = RenderedFunc {
                args: contract.args.clone(),
                ret: contract.ret.clone(),
            };
            (
                format!(
                    "No function resolves the contract `{}{:?}`",
                    &contract.name, rendered
                ),
                resolve_site.clone(),
            )
        }
        TypingError::NotEnoughDims {
            ty,
            needed_dims,
            span,
            reason,
        } => (
            match *reason {
                NotEnoughDimsReason::ArrayLiteral => format!(
                    "An array literal must have at least one dimension, but this literal is inferred tohave the type `{:?}`",
                    ty
                ),
                NotEnoughDimsReason::Indexing { is_source } => format!(
                    "Due to indexing, the {} of this indexing expression must have at least {} dimensions, but it inferred to be `{:?}`",
                    if is_source { "array" } else { "output" },
                    needed_dims,
                    ty
                ),
            },
            span.clone(),
        ),
        TypingError::NoMatchingFunction(span, ident) => (
            format!(
                "No function `{}` found satisfying this call site",
                ident.name.as_str()
            ),
            span.clone(),
        ),
        TypingError::TypeMismatch(err) => {
            return render_typing_mismatch(err, file_name, config);
        }
    };
    let span = FSpan::new(file_name, span.clone());
    let mut builder = Report::build(ariadne::ReportKind::Error, span.clone())
        .with_config(config)
        .with_message(message)
        .with_label(
            Label::new(span.clone())
                .with_message("Here".to_owned())
                .with_color(Color::Red),
        );

    if let TypingError::NoContractResolver { contract, .. } = error {
        builder = builder.with_label(
            Label::new(FSpan::new(file_name, contract.call_site.clone()))
                .with_message("Required because of this call"),
        );
    }

    builder.finish()
}

pub fn render_typing_mismatch<'a>(
    error: &TypeUnificationError<(ResolvedType, Span)>,
    file_name: &'a str,
    config: Config,
) -> Report<'a, FSpan<'a>> {
    let span = FSpan::new(file_name, error.inner.1.clone());
    let mut builder = Report::build(ariadne::ReportKind::Error, span.clone())
        .with_config(config)
        .with_message(format!("The inferred types of this expression conflict"));

    let inner_label = Label::new(FSpan::new(file_name, error.inner.1.clone()))
        .with_color(Color::Red)
        .with_message(format!(
            "This expression has the type `{:?}`",
            &error.inner.0
        ));
    builder = builder.with_label(inner_label);
    let outer_label =
        Label::new(FSpan::new(file_name, error.outer.1.clone())).with_message(format!(
            "Based on context, the expression should have the type `{:?}`",
            &error.outer.0
        ));
    builder = builder.with_label(outer_label);
    if error.scalar {
        builder = builder.with_note("The scalar parts of the types conflict");
    }
    if error.dimensionality {
        builder = builder.with_note("The types have a conflicting number of dimensions");
    }
    if error.dims.iter().any(|&b| b) {
        let mismatches = error
            .dims
            .iter()
            .enumerate()
            .filter(|&(_idx, &b)| b)
            .map(|(idx, _b)| format!("{}", idx))
            .collect_vec();
        builder = builder.with_note(format!(
            "Dimension(s) {} of the types conflict",
            mismatches.join(", ")
        ));
    }

    builder.finish()
}
