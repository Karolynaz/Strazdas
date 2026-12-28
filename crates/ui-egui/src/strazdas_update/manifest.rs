//! What a Strazdas release says about its downloads, signed with the maintainer's own key.
//!
//! `strazdas-update.json` names the release's version and, for each kind of Mac, the archive, its size
//! and its SHA-256. `strazdas-update.json.sig` is an Ed25519 signature of those exact bytes. The app
//! has the public key built in ([`PUBLIC_KEY`]) and installs nothing the signature doesn't cover, so
//! whoever can change the release page (or the network) still can't make the app run their file.
//!
//! `cargo xtask strazdas` writes both files; it compiles this file too, so the two can't drift apart.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

pub const MANIFEST: &str = "strazdas-update.json";
pub const SIGNATURE: &str = "strazdas-update.json.sig";

/// The public half of the key the releases are signed with (base64), written by
/// `cargo xtask strazdas key`.
pub const PUBLIC_KEY: &str = include_str!("update-key.pub");

/// Signed ahead of the manifest's bytes, so a signature made for anything else never fits one.
const CONTEXT: &[u8] = b"strazdas update manifest 1\n";

/// The largest archive the app downloads.
const MAX_ARCHIVE: u64 = 2 << 30;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The release's version, which its tag (`v` and the version) and the app inside must match.
    pub version: String,
    pub files: Vec<Archive>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archive {
    /// The Macs it runs on: `arm64` or `x86_64`.
    pub arch: String,
    pub name: String,
    pub size: u64,
    /// Lowercase hex.
    pub sha256: String,
}

impl Archive {
    /// Whether every field is what the packager writes: a plain file name, a size and a checksum.
    fn is_sound(&self) -> bool {
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
        self.name.ends_with(".zip")
            && !self.name.starts_with('.')
            && self.name.len() <= 128
            && self.name.bytes().all(plain)
            && (1..=MAX_ARCHIVE).contains(&self.size)
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}

/// What is signed for `manifest`. [`SIGNATURE`] holds the base64 of that signature.
pub fn signed_bytes(manifest: &[u8]) -> Vec<u8> {
    [CONTEXT, manifest].concat()
}

/// The manifest in `bytes`, when `signature` (the text of [`SIGNATURE`]) is `key`'s (the text of
/// [`PUBLIC_KEY`]) for them. Nothing is read from `bytes` before that is known.
pub fn verify(bytes: &[u8], signature: &str, key: &str) -> Result<Manifest, &'static str> {
    let key = STANDARD.decode(key.trim()).map_err(|_| "this app has no usable update key")?;
    let signature = STANDARD.decode(signature.trim()).map_err(|_| "the release's signature can't be read")?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(&signed_bytes(bytes), &signature)
        .map_err(|_| "the release isn't signed with Strazdas's key")?;
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|_| "the release's file list can't be read")?;
    if manifest.files.iter().all(Archive::is_sound) { Ok(manifest) } else { Err("the release's file list isn't valid") }
}
