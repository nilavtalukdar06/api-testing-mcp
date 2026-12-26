use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

use fernet::Fernet;

use crate::db::data_dir;
use crate::error::Result;
use crate::{bail, tool_error};

const KEY_ENV_VAR: &str = "API_TESTING_MCP_SECRET_KEY";
const KEY_FILE: &str = ".secret.key";

fn key_path() -> PathBuf {
    data_dir().join(KEY_FILE)
}

fn load_or_create_key() -> Result<String> {
    if let Ok(key) = std::env::var(KEY_ENV_VAR)
        && !key.is_empty()
    {
        return Ok(key);
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(key_path()) {
        Ok(mut file) => {
            let key = Fernet::generate_key();
            file.write_all(key.as_bytes())?;
            Ok(key)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let bytes = std::fs::read(key_path())?;
            Ok(String::from_utf8_lossy(&bytes).trim().to_string())
        }
        Err(error) => Err(error.into()),
    }
}

fn cipher() -> Result<&'static Fernet> {
    static CIPHER: OnceLock<Fernet> = OnceLock::new();
    if let Some(cipher) = CIPHER.get() {
        return Ok(cipher);
    }
    let Some(cipher) = Fernet::new(&load_or_create_key()?) else {
        bail!(
            "The encryption key is not valid. Fernet key must be 32 url-safe base64-encoded bytes."
        );
    };
    Ok(CIPHER.get_or_init(|| cipher))
}

pub fn encrypt_value(value: &str) -> Result<String> {
    Ok(cipher()?.encrypt(value.as_bytes()))
}

pub fn decrypt_value(token: &str) -> Result<String> {
    let plain = cipher()?.decrypt(token).map_err(|_| {
        tool_error!(
            "This value was stored with a different encryption key. Restore the old {KEY_FILE} \
             file or {KEY_ENV_VAR}, or set the environment's auth and variables again"
        )
    })?;
    String::from_utf8(plain).map_err(|_| tool_error!("A stored value is not valid text"))
}
