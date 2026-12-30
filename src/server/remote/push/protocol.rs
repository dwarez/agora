use super::super::channel::random;
use crate::now;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use reqwest::{Client, Request, Url};
use ring::{
    aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey, agree_ephemeral},
    error::Unspecified,
    hkdf::{HKDF_SHA256, KeyType, Salt},
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Subscription {
    endpoint: String,
    receiver: Vec<u8>,
    auth: [u8; 16],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authorization: Option<Authorization>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Authorization {
    refresh_at: i64,
    value: String,
}

fn endpoint(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
        || url.as_str() != value
        || value.len() > 2048
        || url.path().len() <= 1
    {
        return None;
    }
    match url.host_str()? {
        "web.push.apple.com" => Some(url),
        "fcm.googleapis.com"
            if ["/fcm/send/", "/wp/", "/preprod/wp/"]
                .iter()
                .any(|prefix| url.path().starts_with(prefix)) =>
        {
            Some(url)
        }
        "updates.push.services.mozilla.com" if url.path().starts_with("/wpush/") => Some(url),
        _ => None,
    }
}

impl Subscription {
    pub(super) fn parse(value: &Value) -> Option<Self> {
        let endpoint = endpoint(value["endpoint"].as_str()?)?;
        let receiver = B64.decode(value["keys"]["p256dh"].as_str()?).ok()?;
        let auth = B64
            .decode(value["keys"]["auth"].as_str()?)
            .ok()?
            .try_into()
            .ok()?;
        let secret = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new()).ok()?;
        agree_ephemeral(
            secret,
            &UnparsedPublicKey::new(&ECDH_P256, &receiver),
            |_| (),
        )
        .ok()?;
        Some(Self {
            endpoint: endpoint.into(),
            receiver,
            auth,
            authorization: None,
        })
    }

    fn authorize(
        &mut self,
        signer: &SigningKey,
        target: &Url,
        at: i64,
    ) -> Result<bool, Unspecified> {
        if self
            .authorization
            .as_ref()
            .is_some_and(|auth| at < auth.refresh_at)
        {
            return Ok(false);
        }
        // Safari limits JWT refreshes to once per hour. Leave an hour of expiry margin.
        let refresh_at = at + 3_600_000;
        self.authorization = Some(Authorization {
            refresh_at,
            value: signer.authorization(
                &target.origin().ascii_serialization(),
                refresh_at / 1000 + 3600,
            )?,
        });
        Ok(true)
    }

    pub(super) fn request(
        &mut self,
        http: &Client,
        signer: &SigningKey,
        event: &str,
        url: &str,
        ttl: u64,
    ) -> Option<(Request, bool)> {
        let target = endpoint(&self.endpoint)?;
        let message = serde_json::to_vec(&json!({"event":event,"url":url})).ok()?;
        let encrypted = self.encrypt(&message).ok()?;
        let refreshed = self.authorize(signer, &target, now()).ok()?;
        let request = http
            .post(target)
            .timeout(Duration::from_secs(6))
            .header("Authorization", &self.authorization.as_ref()?.value)
            .header("TTL", ttl)
            .header("Urgency", "high")
            .header("Content-Type", "application/octet-stream")
            .header("Content-Encoding", "aes128gcm")
            .body(encrypted)
            .build()
            .ok()?;
        Some((request, refreshed))
    }

    // RFC 8291 section 3.4 and RFC 8188: a fresh sender key and one fixed-size final record.
    fn encrypt(&self, message: &[u8]) -> Result<Vec<u8>, Unspecified> {
        let secret = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new())?;
        let public = secret.compute_public_key()?;
        let receiver = UnparsedPublicKey::new(&ECDH_P256, &self.receiver);
        let ikm = agree_ephemeral(secret, &receiver, |shared| {
            let prk = Salt::new(HKDF_SHA256, &self.auth).extract(shared);
            let mut ikm = [0; 32];
            prk.expand(
                &[b"WebPush: info\0", &self.receiver, public.as_ref()],
                HKDF_SHA256,
            )?
            .fill(&mut ikm)?;
            Ok::<_, Unspecified>(ikm)
        })??;
        let salt = random::<16>();
        let prk = Salt::new(HKDF_SHA256, &salt).extract(&ikm);
        let key = LessSafeKey::new(UnboundKey::from(
            prk.expand(&[b"Content-Encoding: aes128gcm\0"], &AES_128_GCM)?,
        ));
        struct NonceSize;
        impl KeyType for NonceSize {
            fn len(&self) -> usize {
                12
            }
        }
        let mut nonce = [0; 12];
        prk.expand(&[b"Content-Encoding: nonce\0"], NonceSize)?
            .fill(&mut nonce)?;
        if message.len() >= 384 {
            return Err(Unspecified);
        }
        let mut body = Vec::with_capacity(86 + 384 + AES_128_GCM.tag_len());
        body.extend_from_slice(&salt);
        body.extend_from_slice(&4096u32.to_be_bytes());
        body.push(public.as_ref().len() as u8);
        body.extend_from_slice(public.as_ref());
        let start = body.len();
        body.extend_from_slice(message);
        body.push(2);
        body.resize(start + 384, 0);
        let tag = key.seal_in_place_separate_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::empty(),
            &mut body[start..],
        )?;
        body.extend_from_slice(tag.as_ref());
        Ok(body)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SigningKey(Vec<u8>);

impl SigningKey {
    pub(super) fn generate() -> Result<Self, Unspecified> {
        let key =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())?;
        Ok(Self(key.as_ref().to_vec()))
    }

    fn pair(&self) -> Result<EcdsaKeyPair, Unspecified> {
        EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &self.0,
            &SystemRandom::new(),
        )
        .map_err(|_| Unspecified)
    }

    pub(super) fn public(&self) -> Result<String, Unspecified> {
        Ok(B64.encode(self.pair()?.public_key()))
    }

    fn authorization(&self, origin: &str, expires: i64) -> Result<String, Unspecified> {
        let pair = self.pair()?;
        let claims = json!({"aud":origin,"exp":expires,"sub":env!("CARGO_PKG_REPOSITORY")});
        let header = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let input = format!("{header}.{}", B64.encode(claims.to_string()));
        let signature = pair.sign(&SystemRandom::new(), input.as_bytes())?;
        Ok(format!(
            "vapid t={input}.{}, k={}",
            B64.encode(signature),
            B64.encode(pair.public_key())
        ))
    }
}

#[test]
fn legacy_subscription_rotates_authorization_after_a_full_hour() {
    let signer = SigningKey::generate().unwrap();
    let mut subscription: Subscription = serde_json::from_value(json!({
        "endpoint":"https://web.push.apple.com/example",
        "receiver": B64.decode(signer.public().unwrap()).unwrap(),
        "auth": vec![0; 16]
    }))
    .unwrap();
    let target = endpoint(&subscription.endpoint).unwrap();
    let start = 1_800_000_000_999;
    let mut token = |at| {
        subscription.authorize(&signer, &target, at).unwrap();
        subscription.authorization.as_ref().unwrap().value.clone()
    };
    let first = token(start);
    assert_eq!(token(start + 3_599_999), first);
    let next = token(start + 3_600_000);
    assert_ne!(next, first);
    assert_eq!(token(start + 7_199_999), next);
}
