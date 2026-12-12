mod codegen;
mod error;
mod indices;
mod lexer;
mod multi;
mod parser;
mod typing;
mod unique_index_vec;
mod util;

pub use codegen::{
    CodegenContext,
    ir::{format::ENABLE_COLORS, translate::IrBuilder},
    runtime::Runtime,
};
pub use error::{render_lexer_error, render_parser_error, render_typing_error};
pub use lexer::Lexer;
pub use multi::MultiMapExt;
pub use parser::grammar::ProgramParser;
pub use typing::*;

#[cfg(test)]
#[macro_use]
mod test_macro;

#[cfg(test)]
mod test_util {
    use ariadne::{CharSet, Config};

    pub fn test_config() -> Config {
        Config::new()
            .with_color(false)
            .with_char_set(CharSet::Ascii)
    }

    pub fn trim_ends(s: String) -> String {
        s.lines()
            .map(|l| l.trim_end())
            .collect::<Vec<&str>>()
            .join("\n")
    }
}
