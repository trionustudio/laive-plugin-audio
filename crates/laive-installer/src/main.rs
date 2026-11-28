use std::fs;
use std::process::Command;

const PAYLOAD_ZIP: &[u8] = include_bytes!("../../../dist/stage/payload.zip");
const SETUP_PS1: &str = include_str!("../../../installer/setup.ps1");

fn main() {
    let temp_dir = std::env::temp_dir().join("laive-audio-driver-setup");
    let _ = fs::remove_dir_all(&temp_dir);
    if let Err(e) = fs::create_dir_all(&temp_dir) {
        eprintln!("Erro ao preparar pasta temporaria: {e}");
        std::process::exit(1);
    }

    let zip_path = temp_dir.join("payload.zip");
    let ps1_path = temp_dir.join("setup.ps1");

    if let Err(e) = fs::write(&zip_path, PAYLOAD_ZIP) {
        eprintln!("Erro ao extrair payload: {e}");
        std::process::exit(1);
    }
    if let Err(e) = fs::write(&ps1_path, SETUP_PS1) {
        eprintln!("Erro ao extrair script de instalacao: {e}");
        std::process::exit(1);
    }

    let status = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &ps1_path.to_string_lossy(),
        ])
        .status();

    let _ = fs::remove_dir_all(&temp_dir);

    match status {
        Ok(s) if s.success() => {}
        Ok(s) => std::process::exit(s.code().unwrap_or(1)),
        Err(e) => {
            eprintln!("Erro ao executar instalador: {e}");
            std::process::exit(1);
        }
    }
}
