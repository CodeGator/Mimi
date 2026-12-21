//! Key derivation and authenticated encryption, exactly as MimiDesktop does them.
//!
//! - Vault format 2 uses scrypt (N = 2^17, r = 8, p = 1, a 32-byte salt) and AES-256-GCM with a
//!   16-byte IV, the header being the additional authenticated data.
//! - Vault format 1, and every export file, use PBKDF2-HMAC-SHA256 with 600,000 iterations.
//! - What is stored is `IV (16) + ciphertext + tag (16)`.
//!
//! None of these numbers may change: the files already written depend on them.

use aes_gcm::aead::consts::U16;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::aes::Aes256;
use aes_gcm::{AesGcm, Nonce};
use rand::Rng;
use zeroize::Zeroizing;

use crate::error::{Error, Result};

/// The length of a key, in bytes.
pub const KEY_LENGTH: usize = 32;
/// The length of the IV in front of the ciphertext.
pub const IV_LENGTH: usize = 16;
/// The length of the authentication tag after the ciphertext.
pub const TAG_LENGTH: usize = 16;
/// The length of a salt.
pub const SALT_LENGTH: usize = 32;
/// The PBKDF2 round count of the old format and of exports.
pub const PBKDF2_ITERATIONS: u32 = 600_000;

/// AES-256 in Galois/Counter Mode with MimiDesktop's unusual 16-byte IV.
type Cipher = AesGcm<Aes256, U16>;

/// A key, wiped when it is dropped.
pub type Key = Zeroizing<[u8; KEY_LENGTH]>;

/// How a key is made from a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kdf {
    /// PBKDF2-HMAC-SHA256: vault format 1 and export files.
    Pbkdf2,
    /// scrypt with these costs: vault format 2.
    Scrypt {
        /// CPU and memory cost (a power of two).
        n: u32,
        /// Block size.
        r: u32,
        /// Parallelism.
        p: u32,
    },
}

/// The most scrypt memory a header may ask for (N = 2^18, 256 MiB). Vaults are written with 2^17, so
/// this leaves room without letting a doctored file demand a gigabyte before it is rejected.
const MAX_N: u64 = 1 << 18;

impl Kdf {
    /// What new vaults are written with: scrypt, 128 MiB, as OWASP advises.
    pub const CURRENT: Kdf = Kdf::Scrypt {
        n: 131_072,
        r: 8,
        p: 1,
    };

    /// Checks a description read from a file header. Anything outside known-safe bounds is
    /// refused, so a changed header cannot demand huge memory or a trivial derivation.
    ///
    /// # Errors
    /// [`Error::InvalidFormat`] if the numbers are out of bounds.
    pub fn from_header(n: u64, r: u64, p: u64) -> Result<Self> {
        let power_of_two = n.is_power_of_two() && (1 << 15..=MAX_N).contains(&n);
        if !power_of_two || r != 8 || !(1..=4).contains(&p) {
            return Err(Error::InvalidFormat);
        }
        let n = u32::try_from(n).map_err(|_| Error::InvalidFormat)?;
        Ok(Kdf::Scrypt {
            n,
            r: 8,
            p: u32::try_from(p).map_err(|_| Error::InvalidFormat)?,
        })
    }
}

/// A fresh random salt.
pub fn generate_salt() -> [u8; SALT_LENGTH] {
    let mut salt = [0u8; SALT_LENGTH];
    rand::rng().fill_bytes(&mut salt);
    salt
}

/// Makes a key from a password and a salt. The password's UTF-8 bytes are used as they are.
///
/// # Errors
/// [`Error::InvalidFormat`] if the salt is not [`SALT_LENGTH`] bytes or the costs are refused.
pub fn derive_key(password: &str, salt: &[u8], kdf: Kdf) -> Result<Key> {
    if salt.len() != SALT_LENGTH {
        return Err(Error::message("Invalid salt"));
    }
    let mut key = Zeroizing::new([0u8; KEY_LENGTH]);
    match kdf {
        Kdf::Pbkdf2 => {
            pbkdf2::pbkdf2_hmac::<sha2::Sha256>(
                password.as_bytes(),
                salt,
                PBKDF2_ITERATIONS,
                key.as_mut_slice(),
            );
        }
        Kdf::Scrypt { n, r, p } => {
            let log_n = n.trailing_zeros();
            if !n.is_power_of_two() || log_n > 255 {
                return Err(Error::InvalidFormat);
            }
            let params =
                scrypt::Params::new(u8::try_from(log_n).map_err(|_| Error::InvalidFormat)?, r, p)
                    .map_err(|_| Error::InvalidFormat)?;
            scrypt::scrypt(password.as_bytes(), salt, &params, key.as_mut_slice())
                .map_err(|_| Error::InvalidFormat)?;
        }
    }
    Ok(key)
}

/// Encrypts text. The result is `IV + ciphertext + tag`. `aad` is authenticated, not stored.
///
/// # Errors
/// [`Error::Message`] if the cipher refuses (it does not, for sizes a vault reaches).
pub fn encrypt(key: &Key, plaintext: &str, aad: Option<&[u8]>) -> Result<Vec<u8>> {
    let cipher =
        Cipher::new_from_slice(key.as_slice()).map_err(|_| Error::message("Invalid key"))?;
    let mut iv = [0u8; IV_LENGTH];
    rand::rng().fill_bytes(&mut iv);
    let payload = Payload {
        msg: plaintext.as_bytes(),
        aad: aad.unwrap_or(&[]),
    };
    let sealed = cipher
        .encrypt(&Nonce::<U16>::from(iv), payload)
        .map_err(|_| Error::message("Encryption failed"))?;
    let mut out = Vec::with_capacity(IV_LENGTH + sealed.len());
    out.extend_from_slice(&iv);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Decrypts what [`encrypt`] made.
///
/// # Errors
/// [`Error::InvalidPassword`] if the key is wrong or anything (data or `aad`) was changed.
pub fn decrypt(key: &Key, data: &[u8], aad: Option<&[u8]>) -> Result<Zeroizing<String>> {
    if data.len() < IV_LENGTH + TAG_LENGTH {
        return Err(Error::message("Invalid ciphertext"));
    }
    let cipher =
        Cipher::new_from_slice(key.as_slice()).map_err(|_| Error::message("Invalid key"))?;
    let (iv, sealed) = data.split_at(IV_LENGTH);
    let nonce = Nonce::<U16>::try_from(iv).map_err(|_| Error::InvalidFormat)?;
    let payload = Payload {
        msg: sealed,
        aad: aad.unwrap_or(&[]),
    };
    let plain = Zeroizing::new(
        cipher
            .decrypt(&nonce, payload)
            .map_err(|_| Error::InvalidPassword)?,
    );
    // One copy, wiped: the bytes above go when this returns, whether or not they are text.
    let text = std::str::from_utf8(&plain).map_err(|_| Error::InvalidFormat)?;
    Ok(Zeroizing::new(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_with_and_without_aad() {
        let salt = generate_salt();
        let key = derive_key(
            "a password",
            &salt,
            Kdf::Scrypt {
                n: 1 << 15,
                r: 8,
                p: 1,
            },
        )
        .unwrap();
        let sealed = encrypt(&key, "héllo ✓", Some(b"header")).unwrap();
        assert_eq!(
            &**decrypt(&key, &sealed, Some(b"header")).unwrap(),
            "héllo ✓"
        );
        assert!(matches!(
            decrypt(&key, &sealed, Some(b"other")),
            Err(Error::InvalidPassword)
        ));
        assert!(matches!(
            decrypt(&key, &sealed, None),
            Err(Error::InvalidPassword)
        ));
        let plain = encrypt(&key, "x", None).unwrap();
        assert_eq!(&**decrypt(&key, &plain, None).unwrap(), "x");
    }

    #[test]
    fn a_changed_byte_is_refused() {
        let key = derive_key(
            "pw",
            &[7u8; SALT_LENGTH],
            Kdf::Scrypt {
                n: 1 << 15,
                r: 8,
                p: 1,
            },
        )
        .unwrap();
        let mut sealed = encrypt(&key, "secret", None).unwrap();
        let mid = sealed.len() / 2;
        sealed[mid] ^= 1;
        assert!(decrypt(&key, &sealed, None).is_err());
    }

    #[test]
    fn header_costs_are_bounded() {
        assert!(Kdf::from_header(131_072, 8, 1).is_ok());
        assert!(Kdf::from_header(1 << 18, 8, 1).is_ok());
        assert!(Kdf::from_header(1 << 19, 8, 1).is_err(), "too much memory");
        assert!(Kdf::from_header(1 << 21, 8, 1).is_err(), "too much memory");
        assert!(Kdf::from_header(1 << 10, 8, 1).is_err(), "too weak");
        assert!(
            Kdf::from_header(100_000, 8, 1).is_err(),
            "not a power of two"
        );
        assert!(Kdf::from_header(131_072, 9, 1).is_err());
        assert!(Kdf::from_header(131_072, 8, 5).is_err());
        assert!(Kdf::from_header(131_072, 8, 0).is_err());
    }

    #[test]
    fn a_short_salt_is_refused() {
        assert!(derive_key("pw", &[0u8; 5], Kdf::Pbkdf2).is_err());
    }
}
