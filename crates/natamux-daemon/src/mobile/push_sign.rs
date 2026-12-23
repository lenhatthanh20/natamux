//! The signature a push service asks of who sends an alert (VAPID, RFC 8292). The secret half is
//! `<data dir>/mobile/push-signing.der`, made when a phone first turns alerts on.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use natamux_core::workspaces::private_dir::{private_dir, write_private};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use serde_json::json;

use super::settings::folder;

const FILE: &str = "push-signing.der";
/// Who a push service may contact about these alerts. It asks for one, and it is the same for all
/// users.
const CONTACT: &str = "https://natamux.dev";
/// How long a signature holds. A day is the longest a push service takes.
const VALID_SECONDS: i64 = 60 * 60;

pub(super) struct Signer {
    folder: PathBuf,
    pair: Mutex<Option<Arc<EcdsaKeyPair>>>,
}

fn encode(bytes: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The saved secret, or a new one. A file that cannot be read is left alone: a new secret would
/// silently end the alerts of every phone.
fn read_or_make(folder: &Path) -> Result<Vec<u8>, String> {
    let file = folder.join(FILE);
    match std::fs::read(&file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        read => return read.map_err(|error| error.to_string()),
    }
    let made = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
        .map_err(|_| "the system gave no random bytes")?;
    let secret: &[u8] = made.as_ref();
    // Write beside, then rename: a failed write never leaves a cut file.
    let temp = file.with_extension("der.tmp");
    private_dir(folder)
        .and_then(|()| write_private(&temp, secret))
        .and_then(|()| std::fs::rename(&temp, &file))
        .map_err(|error| error.to_string())?;
    Ok(secret.to_vec())
}

impl Signer {
    pub(super) fn new(data_dir: &Path) -> Signer {
        Signer {
            folder: folder(data_dir),
            pair: Mutex::default(),
        }
    }

    fn pair(&self) -> Result<Arc<EcdsaKeyPair>, String> {
        // Held while the file is made, so two phones at once get the same pair.
        let mut held = self.pair.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(pair) = held.as_ref() {
            return Ok(Arc::clone(pair));
        }
        let secret = read_or_make(&self.folder)?;
        let read = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &secret,
            &SystemRandom::new(),
        );
        let pair = Arc::new(read.map_err(|_| format!("mobile/{FILE} is damaged"))?);
        *held = Some(Arc::clone(&pair));
        Ok(pair)
    }

    /// The public half, as the browser takes it when it subscribes.
    pub(super) fn public(&self) -> Result<String, String> {
        Ok(encode(self.pair()?.public_key()))
    }

    /// The `Authorization` value for the push service `host`, at `now` in seconds since 1970.
    pub(super) fn authorization(&self, host: &str, now: i64) -> Result<String, String> {
        let pair = self.pair()?;
        let head = json!({ "typ": "JWT", "alg": "ES256" });
        let claims = json!({
            "aud": format!("https://{host}"),
            "exp": now + VALID_SECONDS,
            "sub": CONTACT,
        });
        let [head, claims] = [head, claims].map(|part| encode(part.to_string()));
        let signed = format!("{head}.{claims}");
        let signature = pair
            .sign(&SystemRandom::new(), signed.as_bytes())
            .map_err(|_| "the alert could not be signed")?;
        let (signature, public) = (encode(signature), encode(pair.public_key()));
        Ok(format!("vapid t={signed}.{signature}, k={public}"))
    }
}

#[cfg(test)]
mod tests {
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
    use serde_json::Value;

    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nx-sign-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn decode(text: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD.decode(text).unwrap()
    }

    #[test]
    fn the_authorization_is_signed_for_one_push_service_and_one_hour() {
        let dir = dir("jwt");
        let signer = Signer::new(&dir);
        let text = signer.authorization("web.push.apple.com", 1000).unwrap();
        let (jwt, public) = text
            .strip_prefix("vapid t=")
            .and_then(|rest| rest.split_once(", k="))
            .unwrap();
        assert_eq!(public, signer.public().unwrap());
        // An uncompressed P-256 point, as the browser wants it.
        assert_eq!((decode(public).len(), decode(public)[0]), (65, 4));

        let (signed, signature) = jwt.rsplit_once('.').unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, decode(public))
            .verify(signed.as_bytes(), &decode(signature))
            .unwrap();
        let (head, claims) = signed.split_once('.').unwrap();
        let read = |part: &str| serde_json::from_slice::<Value>(&decode(part)).unwrap();
        assert_eq!(read(head), json!({ "typ": "JWT", "alg": "ES256" }));
        let claims = read(claims);
        assert_eq!(claims["aud"], "https://web.push.apple.com");
        assert_eq!(claims["exp"], 4600);
        assert_eq!(claims["sub"], CONTACT);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_secret_is_made_once_and_only_the_user_can_read_it() {
        let dir = dir("file");
        let signer = Signer::new(&dir);
        let file = folder(&dir).join(FILE);
        assert!(!file.exists());
        let public = signer.public().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert_eq!(Signer::new(&dir).public().unwrap(), public);

        std::fs::write(&file, "cut").unwrap();
        assert!(Signer::new(&dir).public().is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"cut");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
