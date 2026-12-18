use std::env;
use std::fs;
use std::process::ExitCode;

use crate::{lex_named, parser::parse_named};

pub fn run() -> ExitCode {
    run_with_args(env::args().skip(1))
}

fn run_with_args(mut arguments: impl Iterator<Item = String>) -> ExitCode {
    let Some(command) = arguments.next() else {
        print_help();
        return ExitCode::SUCCESS;
    };

    match command.as_str() {
        "--help" | "-h" if arguments.next().is_none() => {
            print_help();
            ExitCode::SUCCESS
        }
        "--version" | "-V" if arguments.next().is_none() => {
            println!("wpp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "lex" => match (arguments.next(), arguments.next()) {
            (Some(path), None) => lex_file(&path),
            _ => usage_error(),
        },
        "check" => match (arguments.next(), arguments.next()) {
            (Some(path), None) => check_file(&path),
            _ => usage_error(),
        },
        "build" | "run" => match (arguments.next(), arguments.next()) {
            (Some(path), None) => {
                eprintln!("wpp: `{command}` is under development (requested `{path}`)");
                ExitCode::FAILURE
            }
            _ => usage_error(),
        },
        _ => usage_error(),
    }
}

fn lex_file(path: &str) -> ExitCode {
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("wpp: cannot read `{path}`: {error}");
            return ExitCode::FAILURE;
        }
    };
    match lex_named(path, &source) {
        Ok(file) => {
            for token in file.tokens {
                println!(
                    "{}:{}  {}",
                    token.span.start.line, token.span.start.column, token.kind
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn check_file(path: &str) -> ExitCode {
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("wpp: cannot read `{path}`: {error}");
            return ExitCode::FAILURE;
        }
    };
    match parse_named(path, &source) {
        Ok(_) => {
            println!("wpp: syntax is valid (semantic checking is under development)");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn usage_error() -> ExitCode {
    print_help();
    ExitCode::from(2)
}

fn print_help() {
    println!("Wagner++ compiler {}", env!("CARGO_PKG_VERSION"));
    println!("Usage: wpp <COMMAND> [ARGS]");
    println!();
    println!("Commands:");
    println!("  build <file.wpp>  Build a native executable (under development)");
    println!("  check <file.wpp>  Parse source and report syntax errors");
    println!("  run <file.wpp>    Build and run a source file (under development)");
    println!("  lex <file.wpp>    Print source tokens");
    println!();
    println!("Options:");
    println!("  -h, --help        Print this help message");
    println!("  -V, --version     Print the compiler version");
}

#[cfg(test)]
mod tests {
    use super::run_with_args;
    use std::process::ExitCode;

    #[test]
    fn rejects_commands_without_required_source_paths() {
        for command in ["build", "check", "run", "lex"] {
            let status = run_with_args([command.to_owned()].into_iter());
            assert_eq!(status, ExitCode::from(2));
        }
    }
}
