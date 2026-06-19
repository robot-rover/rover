mod scope;
mod constraints;
mod visit;
mod types;
mod functions;
mod format;
mod variable;
mod tst;
mod contract;

pub use visit::check_program;
pub use scope::ModScope;
pub use types::TypeKey;
pub use variable::{LocalVarKey, GlobalVarKey, VariableRef};

#[cfg(test)]
mod tests {
    use crate::{lexer, parser::grammar, test_foreach, typing::visit::check_program};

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
