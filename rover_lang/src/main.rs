mod codegen;
mod lexer;
mod multi;
mod parser;
mod typing;

pub use lexer::Lexer;
pub use multi::MultiMapExt;
pub use parser::grammar::ProgramParser;
pub use typing::*;

use crate::codegen::{CodegenContext, runtime::Runtime};

#[cfg(test)]
#[macro_use]
mod test_macro;

fn main() {
    println!("Hello, world!");

    let path = std::env::args().nth(1).expect("Please provide a file path");
    let file_contents = std::fs::read_to_string(path).expect("Could not read file");

    let lexer = lexer::Lexer::new(&file_contents);

    let tree = ProgramParser::new().parse(lexer).unwrap();

    let typed_tree = typing::check_program(&tree);
    let mut context = CodegenContext::new(Runtime::new());
    let f = context.translate(&typed_tree);
    unsafe { f() };
}
