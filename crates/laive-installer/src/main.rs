use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use std::path::PathBuf;
    use std::process::Command;

    let Some(system_root) = std::env::var_os("SystemRoot") else {
        eprintln!("SystemRoot is required to run the Windows installer builder.");
        return ExitCode::FAILURE;
    };
    let powershell = PathBuf::from(system_root)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../installer/build-installer.ps1");
    match Command::new(powershell)
        .args(["-NoProfile", "-File"])
        .arg(script)
        .args(std::env::args_os().skip(1))
        .status()
    {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Could not start the installer build: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("Run installer/build-macos-pkg.sh on macOS to create the macOS package.");
    ExitCode::FAILURE
}
