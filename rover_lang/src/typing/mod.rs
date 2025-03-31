mod check;
mod resolve;
mod types;

pub use check::ModScope;
pub use types::TypeKey;

#[cfg(test)]
mod tests {
    use crate::{
        ModScope, lexer,
        parser::{ast::walk_program, grammar},
        test_foreach,
    };

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("typing-{}", file_name.replace("/", "-"));
        let test_desc = format!("typing test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();

        let actual_data = walk_program::<ModScope>(&tree);

        insta::assert_yaml_snapshot!(test_name, actual_data, &test_desc);
    }

    test_foreach!(sample_test, typing);
}
