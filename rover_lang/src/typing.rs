pub mod builtins;
mod constraints;
mod contract;
mod format;
mod functions;
mod scope;
pub mod tst;
mod types;
mod typify;
mod variable;
mod visit;

use index_vec::IndexVec;
use multimap::MultiMap;
pub use scope::ModScope;
use serde::{Deserialize, Serialize};
use thiserror::Error;
pub use types::{Dim, ResolvedType, Scalar, TypeKey};
pub use variable::VariableRef;

use crate::{
    error::Span,
    parser::ast::{self, Ident},
    typing::{
        builtins::Builtin, constraints::solve_constraints, contract::resolve_contracts,
        functions::ModuleFnKind, scope::TypeScope, types::TypeUnificationError,
        typify::typify_function, visit::visit_function,
    },
};

#[derive(Clone, Debug, Serialize, Deserialize, Error)]
pub enum TypingError {
    #[error("This dimension doesn't fit in a 32-bit integer")]
    FixedDimTooLarge(i64, Span),
    #[error("This identifier is undefined")]
    UnknownIdent(Ident),
    #[error("A Dim is required here, not a variable")]
    VariableInDimContext(Ident),
    #[error("This type is undefined")]
    UnknownType(Ident),
    #[error("The type of this is ambiguous")]
    AmbiguousType(ResolvedType, Span),
    #[error("The required types conflict")]
    TypeMismatch(#[from] TypeUnificationError<(ResolvedType, Span)>),
    #[error("Not enough dimensions for indexing")]
    TooManyIndices {
        ty: ResolvedType,
        ty_is_elem: bool,
        array_to_elem_delta: i32,
        array_span: Span,
        elem_span: Span,
    }
}

pub type TypingResult<T> = Result<T, TypingError>;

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
            let func_ty_str = func_ty.convert_idents(|id| id.name.as_str());
            let func_key = functions.push((ModuleFnKind::ProgramFn(key), func_ty_str));
            function_vis.insert(f.name.name.as_str(), func_key);
            (f, func_ty)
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
        .map(|(func, func_ty)| {
            let mut fs = visit_function(&ms, func);

            solve_constraints(&mut fs);

            typify_function(func, &func_ty, &mut fs)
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
    use crate::{lexer, parser::grammar, test_simple, typing::check_program};

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = file_name.replace("/", "-");
        let _test_desc = format!("typing test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();

        let typed_tree = check_program(&tree);

        insta::assert_yaml_snapshot!(test_name, typed_tree, {
            ".**.span" => "#",
            ".**.key_span" => "#"
        });
    }

    test_simple!(sample_test);
}
