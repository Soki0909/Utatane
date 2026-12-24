//! Web Push (RFC 8030, 8188, 8291, 8292), sent with the HTTPS stack Windows
//! already has. The push services see neither the text nor who sent it.
use crate::session::{random, Res};
use aes_gcm::{aead::Aead, Aes128Gcm, KeyInit};
use hkdf::Hkdf;
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::path::PathBuf;
use std::sync::Mutex;

/// The services browsers use. A page must not make the core post anywhere else.
const SERVICES: [&str; 4] = [".push.apple.com", "fcm.googleapis.com", ".push.services.mozilla.com", ".notify.windows.com"];

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Device {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

#[derive(Serialize, Deserialize)]
struct File {
    key: String,
    devices: Vec<Device>,
}

pub struct Push {
    file: PathBuf,
    key: SecretKey,
    devices: Mutex<Vec<Device>>,
}

const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn base64(b: &[u8]) -> String {
    let mut s = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            s.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}

/// Either alphabet, padded or not.
pub fn unbase64(s: &str) -> Option<Vec<u8>> {
    let (mut v, mut n, mut bits) = (vec![], 0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        let c = match c {
            b'+' => b'-',
            b'/' => b'_',
            c => c,
        };
        n = n << 6 | ABC.iter().position(|x| *x == c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            v.push((n >> bits) as u8);
        }
    }
    Some(v)
}

fn split(endpoint: &str) -> Option<(&str, String)> {
    let (host, path) = endpoint.strip_prefix("https://")?.split_once('/')?;
    let known = SERVICES.iter().any(|s| if s.starts_with('.') { host.ends_with(s) } else { host == *s });
    known.then(|| (host, format!("/{path}")))
}

impl Push {
    pub fn open(file: PathBuf) -> Res<Self> {
        let (key, devices) = match std::fs::read(&file) {
            Ok(b) => {
                let f: File = serde_json::from_slice(&b).map_err(|e| format!("push.json: {e}"))?;
                (SecretKey::from_slice(&unbase64(&f.key).ok_or("push.json: key")?).map_err(|e| e.to_string())?, f.devices)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (new_key(), vec![]),
            Err(e) => return Err(format!("push.json: {e}")),
        };
        Ok(Self { file, key, devices: Mutex::new(devices) })
    }

    /// What the browser needs to subscribe.
    pub fn public(&self) -> String {
        base64(self.key.public_key().to_encoded_point(false).as_bytes())
    }

    fn change(&self, f: impl FnOnce(&mut Vec<Device>)) -> Res<()> {
        let mut d = self.devices.lock().unwrap();
        f(&mut d);
        let b = serde_json::to_vec(&File { key: base64(&self.key.to_bytes()), devices: d.clone() }).unwrap();
        crate::store::replace(&self.file, &b).map_err(|e| e.to_string())
    }

    pub fn add(&self, n: Device) -> Res<()> {
        split(&n.endpoint).ok_or("unknown push service")?;
        encrypt(&n, b"").ok_or("bad keys")?;
        self.change(|d| {
            d.retain(|x| x.endpoint != n.endpoint);
            d.push(n);
        })
    }

    pub fn devices(&self) -> Vec<Device> {
        self.devices.lock().unwrap().clone()
    }

    /// Blocks. Forgets the device when the service says that it is gone, and only then.
    pub fn send(&self, d: &Device, text: &[u8]) -> Res<()> {
        let (host, path) = split(&d.endpoint).ok_or("unknown push service")?;
        let body = encrypt(d, text).ok_or("bad keys")?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let head = base64(br#"{"typ":"JWT","alg":"ES256"}"#);
        // Apple refuses a contact at localhost.
        let claims = format!(r#"{{"aud":"https://{host}","exp":{},"sub":"https://example.com"}}"#, now + 12 * 3600);
        let signed = format!("{head}.{}", base64(claims.as_bytes()));
        let s: Signature = SigningKey::from(&self.key).sign(signed.as_bytes());
        let headers = format!(
            "Authorization: vapid t={signed}.{},k={}\r\nContent-Encoding: aes128gcm\r\nTTL: 3600\r\nUrgency: high",
            base64(&s.to_bytes()),
            self.public()
        );
        let (status, reply) = crate::https::request("POST", host, &path, &headers, &body)?;
        match status {
            200..=299 => Ok(()),
            404 | 410 => {
                self.change(|v| v.retain(|x| x.endpoint != d.endpoint))?;
                Err("this device is no longer registered".into())
            }
            _ => Err(format!("{status} {}", String::from_utf8_lossy(&reply).chars().take(200).collect::<String>())),
        }
    }
}

fn new_key() -> SecretKey {
    loop {
        if let Ok(k) = SecretKey::from_slice(&random::<32>()) {
            return k;
        }
    }
}

fn encrypt(d: &Device, text: &[u8]) -> Option<Vec<u8>> {
    encrypt_with(d, text, &new_key(), &random::<16>())
}

fn encrypt_with(d: &Device, text: &[u8], mine: &SecretKey, salt: &[u8; 16]) -> Option<Vec<u8>> {
    let theirs = PublicKey::from_sec1_bytes(&unbase64(&d.p256dh)?).ok()?;
    let auth = unbase64(&d.auth).filter(|a| a.len() == 16)?;
    let my = mine.public_key().to_encoded_point(false);
    let shared = p256::ecdh::diffie_hellman(mine.to_nonzero_scalar(), theirs.as_affine());
    let mut ikm = [0; 32];
    let info = [b"WebPush: info\0", theirs.to_encoded_point(false).as_bytes(), my.as_bytes()].concat();
    Hkdf::<Sha256>::new(Some(&auth), shared.raw_secret_bytes()).expand(&info, &mut ikm).ok()?;
    let h = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let (mut key, mut nonce) = ([0; 16], [0; 12]);
    h.expand(b"Content-Encoding: aes128gcm\0", &mut key).ok()?;
    h.expand(b"Content-Encoding: nonce\0", &mut nonce).ok()?;
    // One record, ended by its delimiter.
    let sealed = Aes128Gcm::new(&key.into()).encrypt(&nonce.into(), [text, &[2]].concat().as_slice()).ok()?;
    Some([&salt[..], &4096u32.to_be_bytes(), &[65], my.as_bytes(), &sealed].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_example_in_rfc_8291() {
        let d = Device {
            endpoint: String::new(),
            p256dh: "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4".into(),
            auth: "BTBZMqHH6r4Tts7J_aSIgg".into(),
        };
        let mine = SecretKey::from_slice(&unbase64("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw").unwrap()).unwrap();
        let salt = unbase64("DGv6ra1nlYgDCS1FRnbzlw").unwrap().try_into().unwrap();
        let b = encrypt_with(&d, b"When I grow up, I want to be a watermelon", &mine, &salt).unwrap();
        assert_eq!(base64(&b), "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN");
    }

    #[test]
    fn posts_only_to_push_services() {
        assert!(split("https://web.push.apple.com/abc").is_some());
        for bad in ["http://web.push.apple.com/a", "https://evil.example/web.push.apple.com/", "https://xpush.apple.com/a", "https://fcm.googleapis.com.evil.example/a", "https://a@evil.example/.push.apple.com/"] {
            assert!(split(bad).is_none(), "{bad}");
        }
    }
}
