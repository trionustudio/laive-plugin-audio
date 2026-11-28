//! Protege segredos gravados em disco. No Windows usa DPAPI: só o mesmo usuário, nesta máquina,
//! consegue ler de volta. Em outros sistemas o valor fica em texto (sem DPAPI equivalente embutido).

const PREFIX: &str = "dpapi:";

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};

    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).ok()?, pbData: data.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: `input` aponta para `data`, que vive durante a chamada; `out` é preenchido pelo sistema
    // e liberado com `LocalFree` depois de copiado.
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(bytes)
    }
}

/// Texto protegido, pronto para gravar em arquivo.
pub fn protect(plain: &str) -> String {
    #[cfg(windows)]
    if let Some(blob) = dpapi(plain.as_bytes(), true) {
        return format!("{PREFIX}{}", to_hex(&blob));
    }
    plain.to_string()
}

/// Devolve o texto original. Valor sem prefixo (arquivo antigo ou sem DPAPI) é aceito como está;
/// valor protegido que este usuário/máquina não consegue abrir devolve `None`.
pub fn unprotect(stored: &str) -> Option<String> {
    let Some(hex) = stored.strip_prefix(PREFIX) else { return Some(stored.to_string()) };
    #[cfg(windows)]
    {
        String::from_utf8(dpapi(&from_hex(hex)?, false)?).ok()
    }
    #[cfg(not(windows))]
    {
        let _ = from_hex(hex);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_hides_the_secret_on_disk() {
        let stored = protect("culto-2024-segredo");
        if cfg!(windows) {
            assert!(stored.starts_with(PREFIX) && !stored.contains("segredo"), "{stored}");
        }
        assert_eq!(unprotect(&stored).as_deref(), Some("culto-2024-segredo"));
    }

    #[test]
    fn accepts_legacy_plain_values_and_rejects_garbage() {
        assert_eq!(unprotect("codigo-antigo").as_deref(), Some("codigo-antigo"));
        assert_eq!(unprotect("dpapi:zz"), None);
        assert_eq!(unprotect("dpapi:00ff00ff"), None, "blob inválido");
    }
}
