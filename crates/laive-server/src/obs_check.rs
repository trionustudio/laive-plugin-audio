//! Diagnóstico em tempo real da integração com OBS Studio, vMix e drivers de saída.
//!
//! No Windows verifica registro de `Laive Audio ASIO`, instalação do OBS Studio, presença do plugin
//! `obs-asio` e cabos virtuais (VB-Cable / Voicemeeter). No macOS verifica o bundle CoreAudio HAL.

use std::path::PathBuf;

use laive_core::model::ObsDiagnostics;

const VIRTUAL_CABLE_PATTERNS: &[&str] = &["cable", "vb-audio", "voicemeeter", "virtual", "blackhole", "loopback"];

pub fn detect(available_outputs: &[String]) -> ObsDiagnostics {
    let virtual_cable_name = find_virtual_cable(available_outputs);
    let virtual_cable_detected = virtual_cable_name.is_some();

    #[cfg(windows)]
    {
        ObsDiagnostics {
            asio_registered: is_windows_asio_registered(),
            obs_installed: is_windows_obs_installed(),
            obs_asio_installed: is_windows_obs_asio_installed(),
            virtual_cable_detected,
            virtual_cable_name,
        }
    }

    #[cfg(target_os = "macos")]
    {
        let hal_installed = PathBuf::from("/Library/Audio/Plug-Ins/HAL/LaiveAudio.driver").exists();
        let obs_installed = PathBuf::from("/Applications/OBS.app").exists();
        ObsDiagnostics {
            asio_registered: hal_installed,
            obs_installed,
            // No macOS o CoreAudio é nativo do OBS: não precisa de plugin obs-asio.
            obs_asio_installed: true,
            virtual_cable_detected,
            virtual_cable_name,
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        ObsDiagnostics {
            asio_registered: false,
            obs_installed: false,
            obs_asio_installed: false,
            virtual_cable_detected,
            virtual_cable_name,
        }
    }
}

pub fn find_virtual_cable(outputs: &[String]) -> Option<String> {
    outputs
        .iter()
        .find(|name| {
            let lower = name.to_ascii_lowercase();
            VIRTUAL_CABLE_PATTERNS.iter().any(|p| lower.contains(p))
        })
        .cloned()
}

#[cfg(windows)]
fn is_windows_asio_registered() -> bool {
    use std::ffi::CString;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegOpenKeyExA, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};

    let Ok(subkey) = CString::new(r"SOFTWARE\ASIO\Laive Audio ASIO") else {
        return false;
    };
    let mut hkey: HKEY = null_mut();
    // SAFETY: chamada padrão Win32 de leitura no registro, fechando a chave se aberta.
    let status = unsafe {
        RegOpenKeyExA(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr() as *const u8,
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if status == 0 {
        unsafe { RegCloseKey(hkey) };
        true
    } else {
        false
    }
}

#[cfg(windows)]
fn is_windows_obs_installed() -> bool {
    let candidates = [
        PathBuf::from(r"C:\Program Files\obs-studio\bin\64bit\obs64.exe"),
        PathBuf::from(r"C:\Program Files (x86)\obs-studio\bin\64bit\obs64.exe"),
    ];
    candidates.iter().any(|p| p.exists())
}

#[cfg(windows)]
fn is_windows_obs_asio_installed() -> bool {
    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\obs-studio\obs-plugins\64bit\obs-asio.dll"),
        PathBuf::from(r"C:\Program Files (x86)\obs-studio\obs-plugins\64bit\obs-asio.dll"),
    ];
    if let Some(pd) = std::env::var_os("ProgramData") {
        let base = PathBuf::from(pd).join("obs-studio").join("plugins").join("obs-asio");
        candidates.push(base.join("bin").join("64bit").join("obs-asio.dll"));
        candidates.push(base.join("obs-asio.dll"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let base = PathBuf::from(appdata).join("obs-studio").join("plugins").join("obs-asio");
        candidates.push(base.join("bin").join("64bit").join("obs-asio.dll"));
    }
    candidates.iter().any(|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_virtual_cables() {
        let outs = vec![
            "Padrão do Sistema (OBS / Monitor)".to_string(),
            "CABLE Input (VB-Audio Virtual Cable)".to_string(),
        ];
        assert_eq!(
            find_virtual_cable(&outs).as_deref(),
            Some("CABLE Input (VB-Audio Virtual Cable)")
        );

        let none = vec!["Alto-falantes (Realtek)".to_string()];
        assert_eq!(find_virtual_cable(&none), None);
    }
}
