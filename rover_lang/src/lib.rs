mod lexer;
mod parser;
mod typing;

pub use lexer::Lexer;
pub use parser::grammar::ProgramParser;
pub use typing::type_check_mod;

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
