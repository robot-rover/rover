mod check;
mod constraints;
mod resolve;
mod types;

pub use resolve::check_program;
pub use check::ModScope;
pub use types::TypeKey;

#[cfg(test)]
mod tests {
    use crate::{lexer, parser::grammar, test_foreach, typing::resolve::check_program};

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("typing-{}", file_name.replace("/", "-"));
        let test_desc = format!("typing test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();

        check_program(&tree);

        insta::assert_yaml_snapshot!(test_name, (), &test_desc);
    }

    test_foreach!(sample_test, typing);
}
