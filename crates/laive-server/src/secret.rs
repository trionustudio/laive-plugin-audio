//! Persiste códigos do Bridge usando a proteção de segredos da conta do sistema.

const PREFIX: &str = "dpapi:";
const KEYCHAIN_PREFIX: &str = "keychain:";
#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "com.laive.audio.bridge";

pub fn is_protected(value: &str) -> bool {
    value.starts_with(PREFIX) || value.starts_with(KEYCHAIN_PREFIX)
}

#[cfg(windows)]
fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(windows)]
fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(data.len()).ok()?, pbData: data.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: `input` aponta para `data`, que vive durante a chamada; `out` é preenchido pelo sistema
    // e liberado com `LocalFree` depois de copiado.
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(bytes)
    }
}

pub fn protect(plain: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        dpapi(plain.as_bytes(), true)
            .map(|blob| format!("{PREFIX}{}", to_hex(&blob)))
            .ok_or_else(|| "O Windows não conseguiu proteger o código do Bridge com DPAPI.".to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let account = uuid::Uuid::new_v4().to_string();
        security_framework::passwords::set_generic_password(KEYCHAIN_SERVICE, &account, plain.as_bytes())
            .map_err(|error| format!("Não foi possível salvar o código do Bridge no Acesso às Chaves: {error}"))?;
        Ok(format!("{KEYCHAIN_PREFIX}{account}"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = plain;
        Err("Armazenamento seguro do código do Bridge indisponível neste sistema.".to_string())
    }
}

pub fn discard(reference: &str) {
    #[cfg(target_os = "macos")]
    if let Some(account) = reference.strip_prefix(KEYCHAIN_PREFIX)
        && uuid::Uuid::parse_str(account).is_ok() {
        let _ = security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, account);
    }
    let _ = reference;
}

/// Mantém leitura de arquivo legado em texto para migrá-lo depois de abrir os segredos.
pub fn unprotect(stored: &str) -> Option<String> {
    if !is_protected(stored) {
        return Some(stored.to_string());
    }
    #[cfg(windows)]
    if let Some(hex) = stored.strip_prefix(PREFIX) {
        return String::from_utf8(dpapi(&from_hex(hex)?, false)?).ok();
    }
    #[cfg(target_os = "macos")]
    if let Some(account) = stored.strip_prefix(KEYCHAIN_PREFIX) {
        uuid::Uuid::parse_str(account).ok()?;
        let options = security_framework::passwords::PasswordOptions::new_generic_password(KEYCHAIN_SERVICE, account);
        return String::from_utf8(security_framework::passwords::generic_password(options).ok()?).ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn roundtrip_hides_the_secret_on_disk() {
        let stored = protect("culto-2024-segredo").unwrap();
        assert!(stored.starts_with(PREFIX) && !stored.contains("segredo"));
        assert_eq!(unprotect(&stored).as_deref(), Some("culto-2024-segredo"));
    }

    #[test]
    fn accepts_legacy_plain_values_and_rejects_garbage() {
        assert_eq!(unprotect("codigo-antigo").as_deref(), Some("codigo-antigo"));
        assert_eq!(unprotect("dpapi:zz"), None);
        assert_eq!(unprotect("dpapi:00ff00ff"), None, "blob inválido");
    }
}
