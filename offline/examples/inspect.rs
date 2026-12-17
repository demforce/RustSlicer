fn main() -> std::process::ExitCode {
    match orca_rust_core::cli::inspect() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
