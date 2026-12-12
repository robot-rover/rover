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

pub use format::RenderedFunc;
use index_vec::IndexVec;
use multimap::MultiMap;
pub use scope::ModScope;
use serde::{Deserialize, Serialize};
use thiserror::Error;
pub use types::{Dim, ResolvedType, Scalar, TypeKey, TypeUnificationError};
pub use variable::{PreVariableRef, VariableRef};

use crate::{
    builtins::BUILTINS,
    error::Span,
    parser::ast::{self, Ident},
    typing::{
        builtins::Builtin,
        constraints::solve_constraints,
        contract::{Contract, resolve_contracts},
        functions::ModuleFnKind,
        scope::TypeScope,
        typify::typify_function,
        visit::visit_function,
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
    NotEnoughDims {
        ty: ResolvedType,
        needed_dims: u8,
        span: Span,
        reason: NotEnoughDimsReason,
    },
    #[error("Wrong number of args supplied")]
    WrongNumberOfArgs {
        span: Span,
        function: Ident,
        args: usize,
        params: usize,
    },
    // TODO: maybe include a list of functions and why they didn't match?
    #[error("No function matching this call site was found")]
    NoMatchingFunction(Span, Ident),
    #[error("No function fulfilling this contract was found")]
    NoContractResolver {
        contract: Contract,
        resolve_site: Span,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum NotEnoughDimsReason {
    ArrayLiteral,
    Indexing { is_source: bool },
}

pub type TypingResult<T> = Result<T, TypingError>;

pub fn check_program<'ast>(prog: &'ast ast::Program) -> tst::Program {
    let mut ty_env = Builtin::get_types();

    let globals = IndexVec::new();
    let mut functions = IndexVec::new();
    let mut function_vis = MultiMap::new();
    for &(builtin, name, ref fd) in &*BUILTINS {
        let key = functions.push((ModuleFnKind::Builtin(builtin), fd.clone()));
        function_vis.insert(name, key);
    }

    let prog_funcs = prog
        .functions
        .iter_enumerated()
        .map(|(key, f)| {
            let func_ty = ty_env.as_scope().parse_func_type(f);
            let func_key = functions.push((ModuleFnKind::ProgramFn(key), func_ty.clone()));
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
            fs.merge_to_constraint();
            solve_constraints(&mut fs);
            typify_function(func, &func_ty, &mut fs)
        })
        .collect();

    let mut tst = tst::Program {
        functions: typed_funcs,
    };

    if tst.functions.iter().all(|f| f.errors.is_empty()) {
        resolve_contracts(&mut tst, &ms);
    }

    tst
}

#[cfg(test)]
mod tests {
    use ariadne::{Config, Source};
    use itertools::Itertools;

    use crate::{
        error::render_typing_error, lexer, parser::grammar, test_simple, typing::check_program,
    };

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = file_name.replace("/", "-");
        let _test_desc = format!("typing test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();

        let typed_tree = check_program(&tree);

        let errs = typed_tree
            .functions
            .iter()
            .flat_map(|f| f.errors.iter())
            .collect_vec();
        if !errs.is_empty() {
            let source = Source::from(file_contents);
            for err in errs {
                let mut msg = Vec::new();
                render_typing_error(&err, file_name, Config::new())
                    .write_for_stdout((file_name, &source), &mut msg)
                    .unwrap();
                println!("{}", String::from_utf8_lossy_owned(msg));
            }
            panic!()
        }

        insta::assert_yaml_snapshot!(test_name, typed_tree, {
            ".**.span" => "#",
            ".**.key_span" => "#"
        });
    }

    test_simple!(sample_test);
}
