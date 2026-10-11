pub mod builtins;
mod constraints;
mod contract;
mod format;
mod functions;
mod scope;
pub mod tst;
mod types;
mod typify;
mod unique_index_vec;
mod variable;
mod visit;

pub use functions::{CallKey, ProgramFnKey};
use index_vec::IndexVec;
use multimap::MultiMap;
pub use scope::ModScope;
pub use types::{Dim, ResolvedType, Scalar, TypeKey};
pub use variable::{GlobalVarKey, LocalVarKey, VariableRef};
pub use contract::ContractKey;

use crate::{
    parser::ast,
    typing::{
        builtins::Builtin, constraints::solve_constraints, contract::resolve_contracts,
        functions::ModuleFnKind, scope::TypeScope, typify::typify_function, visit::visit_function,
    },
};

pub fn check_program<'ast>(prog: &'ast ast::Program) -> tst::Program {
    let mut ty_env = Builtin::get_types();

    let globals = IndexVec::new();
    let mut functions = IndexVec::new();
    let mut function_vis = MultiMap::new();
    for (builtin, name, fd) in Builtin::get_funcs() {
        let key = functions.push((ModuleFnKind::Builtin(builtin), fd));
        function_vis.insert(name, key);
    }

    let prog_funcs = prog
        .functions
        .iter_enumerated()
        .map(|(key, f)| {
            let func_ty = ty_env.as_scope().parse_func_type(f);
            let func_key = functions.push((ModuleFnKind::ProgramFn(key), func_ty));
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
            let mut fs = visit_function(&ms, func);

            solve_constraints(&mut fs);

            typify_function(func, &ms.functions[func_key].1, &mut fs)
        })
        .collect();

    let mut tst = tst::Program {
        functions: typed_funcs,
    };

    resolve_contracts(&mut tst, &ms);

    tst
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
