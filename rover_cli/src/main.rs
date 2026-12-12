use std::sync::atomic::Ordering;

use ariadne::{Config, Source};
use rover_lang::{
    CodegenContext, ENABLE_COLORS, IrBuilder, Lexer, ProgramParser, Runtime, check_program,
    render_parser_error, render_typing_error,
};
fn main() {
    ENABLE_COLORS.store(true, Ordering::Relaxed);
    let path = std::env::args().nth(1).expect("Please provide a file path");
    let file_contents = std::fs::read_to_string(&path).expect("Could not read file");

    let source = Source::from(file_contents.as_str());
    let config = Config::new();

    let lexer = Lexer::new(&file_contents);

    let tree = ProgramParser::new()
        .parse(lexer)
        .map_err(|e| {
            render_parser_error(&e, &path, config)
                .eprint((path.as_str(), &source))
                .unwrap()
        })
        .unwrap();

    let typed_tree = check_program(&tree);
    let errors = typed_tree
        .functions
        .iter()
        .flat_map(|f| f.errors.iter())
        .collect::<Vec<_>>();

    if !errors.is_empty() {
        for error in errors {
            render_typing_error(error, &path, config)
                .eprint((path.as_str(), &source))
                .unwrap()
        }
        panic!()
    }

    let main_key = typed_tree
        .functions
        .iter_enumerated()
        .filter(|(_k, f)| &f.name == "main")
        .next()
        .unwrap()
        .0;
    let mut ir_builder = IrBuilder::new(&typed_tree);
    let main_ir_key = ir_builder.translate(main_key);
    let program = ir_builder.finish();
    for fun in &program.functions {
        println!("{:#}", fun);
    }
    let runtime = Runtime::new();
    let mut context = CodegenContext::new(runtime, &program);
    let f = context.compile(main_ir_key);
    println!("{:x}", f as *const u8 as usize);
    unsafe { f() };
}
