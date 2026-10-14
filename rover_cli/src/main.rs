use rover_lang::{CodegenContext, Lexer, ProgramParser, check_program};
fn main() {
    let path = std::env::args().nth(1).expect("Please provide a file path");
    let file_contents = std::fs::read_to_string(path).expect("Could not read file");

    let lexer = Lexer::new(&file_contents);

    let tree = ProgramParser::new().parse(lexer).unwrap();

    let typed_tree = check_program(&tree);
    let mut context = CodegenContext::new(todo!(), &typed_tree);
    let main_key = typed_tree
        .functions
        .iter_enumerated()
        .filter(|(_k, f)| &f.name == "main")
        .next()
        .unwrap()
        .0;
    let f = context.translate(main_key);
    unsafe { f() };
}
