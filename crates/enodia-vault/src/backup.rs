//! Portable encrypted backup, independent of the OS key store.

use base64::{Engine, engine::general_purpose::STANDARD};
use enodia_core::{Error, ErrorCode, Result};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::crypto::{KdfParams, open, seal};

const FORMAT: &str = "enodia-backup";
const VERSION: u32 = 1;
/// Upper bound for a backup file that will be read into memory.
pub const MAX_SIZE: u64 = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    kdf: KdfParams,
    data: String,
}

fn aad(kdf: &KdfParams) -> Result<Vec<u8>> {
    let kdf = serde_json::to_vec(kdf).map_err(|_| Error::internal("Could not encode backup."))?;
    Ok([b"enodia/backup/v1".as_slice(), &kdf].concat())
}

pub fn encrypt(passphrase: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
    if passphrase.chars().count() < 8 {
        return Err(Error::invalid(
            "Use a backup passphrase with at least 8 characters.",
        ));
    }
    let kdf = KdfParams::recommended()?;
    let data = STANDARD.encode(seal(&kdf.derive(passphrase)?, &aad(&kdf)?, plaintext)?);
    let file = File {
        format: FORMAT.into(),
        version: VERSION,
        kdf,
        data,
    };
    serde_json::to_vec_pretty(&file).map_err(|_| Error::internal("Could not encode backup."))
}

pub fn decrypt(passphrase: &str, file: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let invalid = || Error::invalid("This is not an Enodia backup.");
    let file: File = serde_json::from_slice(file).map_err(|_| invalid())?;
    if file.format != FORMAT {
        return Err(invalid());
    }
    if file.version != VERSION {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "This backup was made by a newer version of Enodia.",
        ));
    }
    let data = STANDARD.decode(&file.data).map_err(|_| invalid())?;
    let key = file.kdf.derive(passphrase).map_err(|_| invalid())?;
    open(&key, &aad(&file.kdf)?, &data).map_err(|_| {
        Error::new(
            ErrorCode::WrongPassword,
            "Wrong backup passphrase, or the file is damaged.",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_failures() {
        let file = encrypt("a long passphrase", b"payload").unwrap();
        assert!(!String::from_utf8_lossy(&file).contains("payload"));
        assert_eq!(
            decrypt("a long passphrase", &file).unwrap().as_slice(),
            b"payload"
        );
        assert_eq!(
            decrypt("another phrase", &file).unwrap_err().code,
            ErrorCode::WrongPassword
        );
        assert!(decrypt("a long passphrase", b"{}").is_err());
        let damaged = String::from_utf8(file).unwrap();
        let damaged = damaged.replace("\"iterations\": 3", "\"iterations\": 99");
        assert_eq!(
            decrypt("a long passphrase", damaged.as_bytes())
                .unwrap_err()
                .code,
            ErrorCode::InvalidInput
        );
        assert!(encrypt("short", b"x").is_err());
    }
}
