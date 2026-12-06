use std::env;
use std::fs;
use std::process::ExitCode;

use mini_compiler::minic::lexer::MiniCLexer;

fn main() -> ExitCode {
    let Some(path) = env::args().nth(1) else {
        eprintln!("Usage: mini_compiler <source-file>");
        return ExitCode::FAILURE;
    };

    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("{path}: {error}");
            return ExitCode::FAILURE;
        }
    };

    let lexer = match MiniCLexer::new() {
        Ok(lexer) => lexer,
        Err(error) => {
            eprintln!("Failed to build lexer: {error:?}");
            return ExitCode::FAILURE;
        }
    };

    let mut has_error = false;

    for result in lexer.runner(&source) {
        match result {
            Ok(token) => {
                let lexeme = &source[token.span.start..token.span.end];

                println!(
                    "{:<20?} [{:>4}, {:>4})  {:?}",
                    token.kind, token.span.start, token.span.end, lexeme,
                );
            }
            Err(error) => {
                eprintln!("{error:?}");
                has_error = true;
            }
        }
    }

    if has_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
