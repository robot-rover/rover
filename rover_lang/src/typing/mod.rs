mod constraints;
mod contract;
mod format;
mod functions;
mod scope;
mod tst;
mod types;
mod typify;
mod variable;
mod visit;

pub use functions::CallKey;
use index_vec::IndexVec;
use multimap::MultiMap;
pub use scope::ModScope;
pub use types::TypeKey;
pub use variable::{GlobalVarKey, LocalVarKey, VariableRef};

use crate::{
    parser::ast,
    typing::{
        constraints::solve_constraints,
        functions::{Builtins, FuncType},
        scope::{FuncScope, TypeScope},
        typify::typify_function,
    },
};

pub fn check_program<'ast>(prog: &'ast ast::Program) -> tst::Program {
    let mut ty_env = Builtins::get_types();

    let globals = IndexVec::new();
    let mut functions = IndexVec::new();
    let mut function_vis = MultiMap::new();
    for (name, fds) in Builtins::get_funcs() {
        function_vis.insert_many(name, fds.into_iter().map(|fd| functions.push(fd)));
    }

    let prog_funcs = prog
        .functions
        .iter()
        .map(|f| {
            let func_ty = ty_env.as_scope().parse_func_type(f);
            let func_key = functions.push(func_ty);
            function_vis.insert(f.name.name.as_str(), func_key);
            (f, func_key)
        })
        .collect::<Vec<_>>();

    let ms = ModScope {
        functions,
        function_vis,
        ty_env,
        globals,
    };

    let typed_funcs = prog_funcs
        .into_iter()
        .map(|(func, func_key)| {
            let mut fs = ast::walk_func::<FuncScope>(func, &ms);

            solve_constraints(&mut fs);

            typify_function(func, &ms.functions[func_key], &mut fs)
        })
        .collect();

    tst::Program {
        functions: typed_funcs,
    }
}

#[cfg(test)]
mod tests {
    use crate::{lexer, parser::grammar, test_foreach, typing::check_program};

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("typing-{}", file_name.replace("/", "-"));
        let test_desc = format!("typing test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();

        let typed_tree = check_program(&tree);

        insta::assert_yaml_snapshot!(test_name, typed_tree, {
            ".**.body.func" => "#"
        });
    }

    test_foreach!(sample_test, typing);
}
