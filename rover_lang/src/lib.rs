mod codegen;
mod indices;
mod lexer;
mod multi;
mod parser;
mod typing;
mod unique_index_vec;
mod util;

pub use codegen::{CodegenContext, ir::translate::IrBuilder, runtime::Runtime};
pub use lexer::Lexer;
pub use multi::MultiMapExt;
pub use parser::grammar::ProgramParser;
pub use typing::*;

#[cfg(test)]
#[macro_use]
mod test_macro;

pub fn add(left: u64, right: u64) -> u64 {
    left + right
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_works() {
        let result = add(2, 2);
        assert_eq!(result, 4);
    }
}
