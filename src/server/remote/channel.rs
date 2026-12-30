use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(super) fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("OS randomness unavailable");
    bytes
}

pub(super) fn check() -> String {
    format!("{:06}", u32::from_be_bytes(random()) % 1_000_000)
}

#[derive(Deserialize)]
pub(super) struct Frame {
    pub ticket: String,
    pub id: String,
    iv: String,
    data: String,
}

pub(super) struct Key {
    pub id: String,
    pub(super) raw: [u8; 32],
    cipher: LessSafeKey,
}

impl Key {
    pub fn invite() -> (String, Self) {
        let bytes = random::<32>();
        (B64.encode(bytes), Self::new(&bytes))
    }

    pub fn decode(code: &str) -> Option<Self> {
        Some(Self::new(&B64.decode(code).ok()?.try_into().ok()?))
    }

    pub(super) fn new(raw: &[u8; 32]) -> Self {
        let id = format!("{:x}", Sha256::digest(raw))[..32].to_owned();
        let cipher = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, raw).expect("32-byte AES key"));
        Self {
            id,
            raw: *raw,
            cipher,
        }
    }

    pub fn open(&self, frame: &Frame) -> Option<Value> {
        let nonce = Nonce::try_assume_unique_for_key(&B64.decode(&frame.iv).ok()?).ok()?;
        let mut bytes = B64.decode(&frame.data).ok()?;
        let aad = Aad::from(format!("agora:1:request:{}", self.id));
        let plaintext = self.cipher.open_in_place(nonce, aad, &mut bytes).ok()?;
        serde_json::from_slice(plaintext).ok()
    }

    pub fn respond(&self, frame: &Frame, value: &Value) -> Option<Value> {
        let iv = random();
        let aad = Aad::from(format!("agora:1:response:{}:{}", self.id, frame.iv));
        let mut data = serde_json::to_vec(value).ok()?;
        self.cipher
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), aad, &mut data)
            .ok()?;
        Some(json!({"ticket":frame.ticket,"iv":B64.encode(iv),"data":B64.encode(data)}))
    }
}
