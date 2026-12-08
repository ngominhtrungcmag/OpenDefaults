use std::{env, io, process::ExitCode};

fn main() -> ExitCode {
    let code = opendefaults_cli::run(
        env::args_os(),
        opendefaults_cli::native_adapter,
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    );
    ExitCode::from(code as u8)
}
