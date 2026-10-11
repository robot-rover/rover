use rover_lang::{Lexer, ProgramParser, check_program, CodegenContext, Runtime};
fn main() {
    let path = std::env::args().nth(1).expect("Please provide a file path");
    let file_contents = std::fs::read_to_string(path).expect("Could not read file");

    let lexer = Lexer::new(&file_contents);

    let tree = ProgramParser::new().parse(lexer).unwrap();

    let typed_tree = check_program(&tree);
    let mut context = CodegenContext::new(Runtime::new());
    let f = context.translate(&typed_tree);
    unsafe { f() };
}
