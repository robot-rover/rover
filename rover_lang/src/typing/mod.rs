mod check;
mod resolve;
mod types;

pub use resolve::type_check_mod;
pub use types::TypeKey;

#[cfg(test)]
mod tests {
    use crate::{lexer, parser::grammar, test_foreach, typing::resolve};

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("typing-{}", file_name.replace("/", "-"));
        let test_desc = format!("typing test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();

        let actual_data = resolve::type_check_mod(&tree);

        insta::assert_yaml_snapshot!(test_name, actual_data, &test_desc);
    }

    test_foreach!(sample_test, typing);
}
