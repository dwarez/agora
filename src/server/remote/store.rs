use super::{Deployment, Device, Grant, Key, State, channel, sessions::Session};
use crate::{id, now};
use anyhow::{Result, anyhow, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    hkdf,
};
use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Serialize, Deserialize)]
struct Settings {
    #[serde(flatten)]
    deployment: Deployment,
    #[serde(skip_serializing_if = "Option::is_none")]
    pairings: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Approval {
    key: [u8; 32],
    name: String,
    expires: Option<i64>,
    last_seen: i64,
    grants: Vec<Permission>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    push: Option<super::push::Config>,
}

#[derive(Serialize, Deserialize)]
struct Permission {
    link: String,
    session: Session,
    actor: String,
    launch: String,
    // Before Pi support every saved grant belonged to omp.
    #[serde(default)]
    pi: bool,
    history: bool,
    steer: bool,
}

impl From<&Device> for Approval {
    fn from(device: &Device) -> Self {
        Self {
            key: device.key.raw,
            name: device.name.clone(),
            expires: device.expires,
            last_seen: device.last_seen,
            push: device.alerts.config.clone(),
            grants: device
                .grants
                .iter()
                .map(|g| Permission {
                    link: g.link.clone(),
                    session: g.session.clone(),
                    actor: g.session.actor.clone(),
                    launch: g.session.launch.clone(),
                    pi: g.session.pi,
                    history: g.history,
                    steer: g.steer,
                })
                .collect(),
        }
    }
}

impl From<Approval> for Device {
    fn from(saved: Approval) -> Self {
        Self {
            key: Key::new(&saved.key),
            name: saved.name,
            expires: saved.expires,
            last_seen: saved.last_seen,
            alerts: super::push::Alerts::new(saved.push),
            check: String::new(),
            revision: id(),
            grants: saved
                .grants
                .into_iter()
                .map(|mut p| {
                    p.session.actor = p.actor;
                    p.session.launch = p.launch;
                    p.session.pi = p.pi;
                    let mut grant = Grant::new(p.session, p.steer, p.history);
                    grant.link = p.link;
                    grant.connected = false;
                    grant
                })
                .collect(),
        }
    }
}

pub(super) struct Storage(LessSafeKey);

impl Storage {
    pub(super) fn new(owner_hash: &[u8; 32]) -> Self {
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, b"agora:remote").extract(owner_hash);
        let key = prk
            .expand(&[b"pairings:v1"], &AES_256_GCM)
            .expect("AES-256 key size");
        Self(LessSafeKey::new(UnboundKey::from(key)))
    }

    pub(super) fn load(&self, bytes: &[u8], state: &mut State) -> Result<()> {
        let Settings {
            deployment,
            pairings,
        } = serde_json::from_slice(bytes)?;
        ensure!(deployment.valid(), "Invalid deployment");
        if deployment.enabled
            && let Some(encoded) = pairings
        {
            state.deployment = Some(Deployment {
                enabled: false,
                ..deployment.clone()
            });
            let mut data = B64.decode(encoded)?;
            ensure!(data.len() >= 12, "Missing nonce");
            let (nonce, ciphertext) = data.split_at_mut(12);
            let nonce = Nonce::try_assume_unique_for_key(nonce).expect("12-byte nonce");
            let aad = Aad::from(serde_json::to_vec(&deployment)?);
            let plaintext = self
                .0
                .open_in_place(nonce, aad, ciphertext)
                .map_err(|_| anyhow!("Invalid pairing data"))?;
            let approvals: Vec<Approval> = serde_json::from_slice(plaintext)?;
            for saved in approvals
                .into_iter()
                .filter(|a| a.expires.is_none_or(|until| until > now()))
            {
                let device = Device::from(saved);
                state.devices.insert(device.key.id.clone(), device);
            }
        }
        state.deployment = Some(deployment);
        Ok(())
    }

    pub(super) fn write<'a>(
        &self,
        writer: impl Write,
        deployment: &Deployment,
        devices: impl Iterator<Item = &'a Device>,
    ) -> Result<()> {
        let approvals: Vec<_> = devices
            .filter(|d| !d.grants.is_empty() && d.active(now()))
            .map(Approval::from)
            .collect();
        let pairings = if approvals.is_empty() {
            None
        } else {
            let iv = channel::random::<12>();
            let mut bytes = serde_json::to_vec(&approvals)?;
            let aad = Aad::from(serde_json::to_vec(deployment)?);
            self.0
                .seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), aad, &mut bytes)
                .map_err(|_| anyhow!("Cannot protect pairings"))?;
            let mut encoded = B64.encode(iv);
            B64.encode_string(bytes, &mut encoded);
            Some(encoded)
        };
        serde_json::to_writer(
            writer,
            &Settings {
                deployment: deployment.clone(),
                pairings,
            },
        )?;
        Ok(())
    }
}
