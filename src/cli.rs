use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::compiler::validate_file;
use crate::lex_named;
use crate::native::{compile_file, OutputKind};
use crate::toolchain::TempWorkspace;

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
        "build" => build_command(arguments.collect()),
        "run" => match (arguments.next(), arguments.next()) {
            (Some(path), None) => run_file(&path),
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
    match validate_file(path) {
        Ok(_) => {
            println!("wpp: semantic analysis succeeded");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn build_command(arguments: Vec<String>) -> ExitCode {
    let mut source = None;
    let mut output = None;
    let mut kind = OutputKind::Executable;
    let mut saw_kind = false;
    let mut index = 0;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "-o" => {
                index += 1;
                if index == arguments.len() || output.is_some() {
                    return usage_error();
                }
                output = Some(PathBuf::from(&arguments[index]));
            }
            "--emit-llvm" | "--emit-obj" => {
                if saw_kind {
                    return usage_error();
                }
                saw_kind = true;
                kind = if arguments[index] == "--emit-llvm" {
                    OutputKind::LlvmIr
                } else {
                    OutputKind::Object
                };
            }
            option if option.starts_with('-') || source.is_some() => return usage_error(),
            path => source = Some(PathBuf::from(path)),
        }
        index += 1;
    }
    let Some(source) = source else {
        return usage_error();
    };
    let output = output.unwrap_or_else(|| default_output_path(&source, kind));
    match compile_file(&source, &output, kind) {
        Ok(()) => {
            println!("wpp: wrote {}", output.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run_file(path: &str) -> ExitCode {
    let workspace = match TempWorkspace::new("run") {
        Ok(workspace) => workspace,
        Err(error) => {
            eprintln!("wpp: {error}");
            return ExitCode::FAILURE;
        }
    };
    let executable = workspace.path().join("program");
    if let Err(error) = compile_file(path, &executable, OutputKind::Executable) {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    match Command::new(&executable).status() {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1).clamp(0, 255) as u8),
        Err(error) => {
            eprintln!("wpp: cannot run native executable: {error}");
            ExitCode::FAILURE
        }
    }
}

fn default_output_path(source: &Path, kind: OutputKind) -> PathBuf {
    let extension = match kind {
        OutputKind::Executable => "",
        OutputKind::Object => "o",
        OutputKind::LlvmIr => "ll",
    };
    let mut output = source.with_extension(extension);
    if kind == OutputKind::Executable && output == source {
        output = source.with_extension("out");
    }
    output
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
    println!("  build <file.wpp> [-o PATH] [--emit-llvm|--emit-obj]");
    println!("                    Build an optimized LLVM module, object, or native executable");
    println!("  check <file.wpp>  Parse source and check names and types");
    println!("  run <file.wpp>    Build and run a native executable");
    println!("  lex <file.wpp>    Print source tokens");
    println!();
    println!("Options:");
    println!("  -h, --help        Print this help message");
    println!("  -V, --version     Print the compiler version");
}

#[cfg(test)]
mod tests {
    use super::{default_output_path, run_with_args};
    use crate::native::OutputKind;
    use std::path::Path;
    use std::process::ExitCode;

    #[test]
    fn rejects_commands_without_required_source_paths() {
        for command in ["build", "check", "run", "lex"] {
            let status = run_with_args([command.to_owned()].into_iter());
            assert_eq!(status, ExitCode::from(2));
        }
    }

    #[test]
    fn chooses_output_extensions_for_build_modes() {
        assert_eq!(
            default_output_path(Path::new("hello.wpp"), OutputKind::Executable),
            Path::new("hello")
        );
        assert_eq!(
            default_output_path(Path::new("hello.wpp"), OutputKind::LlvmIr),
            Path::new("hello.ll")
        );
        assert_eq!(
            default_output_path(Path::new("hello.wpp"), OutputKind::Object),
            Path::new("hello.o")
        );
    }
}
