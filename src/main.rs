use std::env;
use std::fs;
use std::process::ExitCode;

use mini_compiler::{
    interner::StringInterner,
    minic::{
        diagnostic::DiagnosticRenderer,
        frontend::{Frontend, FrontendError},
        ir::lower_program,
        lexer::MiniCLexer,
    },
};

enum Mode {
    Tokens,
    Ast,
    Quads,
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let (flags, slr) = match args.as_slice() {
        [flag, rest @ ..] if flag == "--slr" => (rest, true),
        rest => (rest, false),
    };
    let (mode, path) = match flags {
        [path] if !slr && !path.starts_with("--") => (Mode::Tokens, path),
        [flag, path] if flag == "--ast" => (Mode::Ast, path),
        [flag, path] if flag == "--quads" => (Mode::Quads, path),
        _ => {
            eprintln!("Usage: mini_compiler [[--slr] (--ast | --quads)] <source-file>");
            return ExitCode::FAILURE;
        }
    };

    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("{path}: {error}");
            return ExitCode::FAILURE;
        }
    };

    match mode {
        Mode::Tokens => emit_tokens(path, &source),
        Mode::Ast | Mode::Quads => emit_program(path, &source, mode, slr),
    }
}

fn emit_tokens(path: &str, source: &str) -> ExitCode {
    let lexer = match MiniCLexer::new() {
        Ok(lexer) => lexer,
        Err(error) => {
            eprintln!("Failed to build lexer: {error:?}");
            return ExitCode::FAILURE;
        }
    };

    let mut errors = Vec::new();

    for result in lexer.runner(source) {
        match result {
            Ok(token) => {
                let lexeme = &source[token.span.start..token.span.end];

                println!(
                    "{:<20?} [{:>4}, {:>4})  {:?}",
                    token.kind, token.span.start, token.span.end, lexeme,
                );
            }
            Err(error) => errors.push(FrontendError::from(error)),
        }
    }

    if errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        report_errors(path, source, &errors)
    }
}

fn report_errors(path: &str, source: &str, errors: &[FrontendError]) -> ExitCode {
    let renderer = DiagnosticRenderer::new(path, source);
    eprintln!("{}", renderer.render_all(errors));
    ExitCode::FAILURE
}

fn emit_program(path: &str, source: &str, mode: Mode, slr: bool) -> ExitCode {
    let frontend = match Frontend::new() {
        Ok(frontend) => frontend,
        Err(error) => {
            eprintln!("Failed to build frontend: {error:?}");
            return ExitCode::FAILURE;
        }
    };
    let mut names = StringInterner::new();
    let parsed = if slr {
        frontend.parse_slr(source, &mut names)
    } else {
        frontend.parse(source, &mut names)
    };
    // 即使解析有错误也能查看部分 AST，但不能继续生成四元式。
    if matches!(mode, Mode::Ast) {
        print!("{}", parsed.ast.format_tree(source, &names));
    }
    if !parsed.errors.is_empty() {
        return report_errors(path, source, &parsed.errors);
    }
    if matches!(mode, Mode::Ast) {
        return ExitCode::SUCCESS;
    }

    match lower_program(&parsed.ast) {
        Ok(functions) => {
            println!("Parse OK");
            for function in functions {
                print!("{}", function.format(source, &names));
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            let span = error.span;
            eprintln!("IR error at {}..{}: {:?}", span.start, span.end, error.kind);
            ExitCode::FAILURE
        }
    }
}
