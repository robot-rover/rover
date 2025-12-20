mod lexer;
mod parser;
mod typing;
mod multi;

pub use multi::MultiMapExt;
pub use lexer::Lexer;
pub use parser::ast::{Walk, walk_func};
pub use parser::grammar::ProgramParser;
pub use typing::*;

#[cfg(test)]
#[macro_use]
mod test_macro;

fn main() {
    println!("Hello, world!");

    let path = std::env::args().nth(1).expect("Please provide a file path");
    let file_contents = std::fs::read_to_string(path).expect("Could not read file");

    let lexer = lexer::Lexer::new(&file_contents);

    let tree = ProgramParser::new().parse(lexer).unwrap();

    typing::check_program(&tree);
}
