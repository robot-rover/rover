use serde::{Deserialize, Serialize};

use crate::lexer::Token;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Block {
    tokens: Vec<Token>,
    children: Vec<Block>,
}

impl Block {
    fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            children: vec![],
        }
    }
}

pub fn chunk(tokens: Vec<Token>) -> Vec<Block> {
    let mut token_it = tokens.into_iter().peekable();

    let mut block_stack = vec![];
    let mut current_block = (0, Block::default());

    while token_it.peek().is_some() {
        dbg!(block_stack.len());
        dbg!(&current_block);
        let current_indent = if let Some(Token::Whitespace(indent)) = token_it.peek() {
            *indent
        } else {
            0
        };
        dbg!(current_indent);

        let current_line = token_it
            .by_ref()
            .filter(|tok| !matches!(tok, Token::Whitespace(_amount)))
            .take_while(|tok| !matches!(tok, Token::Newline))
            .collect::<Vec<_>>();

        if current_line.is_empty() {
            continue;
        }

        let current_line = Block::new(current_line);
        dbg!(&current_line);

        while current_indent < current_block.0 {
            // We have left the current block
            let child_block = current_block;
            current_block = block_stack.pop().expect("Invariant violated");
            current_block.1.children.push(child_block.1);
        }

        if current_indent > current_block.0 {
            panic!("unexpected indent");
        }

        if current_line.tokens.last() == Some(&Token::Colon) {
            block_stack.push(current_block);
            let new_indent = match token_it.peek() {
                Some(Token::Whitespace(indent)) => *indent,
                _ => 0,
            };
            current_block = (new_indent, current_line);
        } else {
            current_block.1.children.push(current_line);
        }
    }

    let mut last_block = current_block.1;

    while let Some((_, mut block)) = block_stack.pop() {
        block.children.push(last_block);
        last_block = block;
    }

    assert!(last_block.tokens.is_empty(), "Root block is not empty");

    last_block.children
}

#[cfg(test)]
mod tests {
    use logos::Logos;

    use super::*;

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("chunker-{}", file_name.replace("/", "-"));
        let test_desc = format!("Chunker test for {}", file_name);

        let tokens = Token::lexer(file_contents)
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();

        let actual_data = chunk(tokens);

        insta::assert_yaml_snapshot!(test_name, actual_data, &test_desc);
    }

    #[test]
    fn basic_sample_test() {
        sample_test("basic.rov", include_str!("../../samples/basic.rov"));
    }
}
