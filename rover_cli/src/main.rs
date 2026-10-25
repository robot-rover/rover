use rover_lang::{CodegenContext, IrBuilder, Lexer, ProgramParser, Runtime, check_program};
fn main() {
    let path = std::env::args().nth(1).expect("Please provide a file path");
    let file_contents = std::fs::read_to_string(path).expect("Could not read file");

    let lexer = Lexer::new(&file_contents);

    let tree = ProgramParser::new().parse(lexer).unwrap();

    let typed_tree = check_program(&tree);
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
    println!("{:#?}", program);
    let runtime = Runtime::new();
    let mut context = CodegenContext::new(runtime, &program);
    let f = context.compile(main_ir_key);
    println!("{:x}", f as *const u8 as usize);
    unsafe { f() };
}
