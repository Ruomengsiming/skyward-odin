//! The phone's key service, whichever of its two kinds the phone runs. A
//! phone describes the newer kind with the service directory and the older
//! kind with the hardware services; both do the same job for reading the
//! data partition, so [`data`](crate::data) treats them alike.

use crate::token::Token;
use anyhow::{Context, Result};
use skyward_binder::driver::Binder;

use crate::keymint::{KeyMint, SERVICE};
use crate::keymaster_hidl::KeymasterHidl;

/// The phone's key service, as this program talks to it: the newer kind,
/// reached over the driver the rest of the phone uses, or the older kind, a
/// hardware service reached over the other driver.
pub enum KeyService<'a> {
    Newer(KeyMint<'a>),
    Older(KeymasterHidl<'a>),
}

impl<'a> KeyService<'a> {
    /// Reach the running key service: the newer kind through `binder` where
    /// the phone describes one, the older kind through `hardware`
    /// otherwise. Say so where neither is running.
    pub fn open(binder: &'a Binder, hardware: &'a Binder) -> Result<KeyService<'a>> {
        if skyward_binder::service::declared(binder, SERVICE).unwrap_or(false) {
            let device = skyward_binder::service::find(binder, SERVICE)?
                .with_context(|| format!("{SERVICE} is not running; the phone's key service has to be started first"))?;
            return Ok(KeyService::Newer(KeyMint::from_device(device)));
        }
        let device = KeymasterHidl::open(hardware)?;
        Ok(KeyService::Older(device))
    }

    /// Undo an AES-GCM encryption the key service did with `key_blob`.
    pub fn gcm_decrypt(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], body: &[u8], note: Option<&Token>) -> Result<Vec<u8>> {
        match self {
            KeyService::Newer(km) => km.gcm_decrypt(key_blob, app_id, nonce, body, note),
            KeyService::Older(km) => km.gcm_decrypt(key_blob, app_id, nonce, body, note),
        }
    }

    /// Turn a key that only the storage hardware can use into the form it
    /// takes for this start of the phone.
    pub fn ephemeral_storage_key(&self, key: &[u8]) -> Result<Vec<u8>> {
        match self {
            KeyService::Newer(km) => km.ephemeral_storage_key(key),
            // The older kind answers exportKey where the newer kind answers
            // convertStorageKeyToEphemeral. What the wrapping holds is a key
            // record of the secure world's own, with the wrapper keystore2
            // puts on the records it stores still around it; the record has
            // to be handed over bare, and renewed first if it was made under
            // an older build than the one running now.
            KeyService::Older(km) => {
                let record = crate::keystore::strip_km_prefix(key);
                let exported = km
                    .export_key(3, &record, &[])
                    .or_else(|_| {
                        let renewed = km.upgrade(&record, &[], &[0; 12])?;
                        km.export_key(3, &renewed, &[])
                    })
                    .with_context(|| format!("export the key for the storage hardware, which took {} bytes", record.len()))?;
                let _ = skyward_sys::kmsg(&format!(
                    "the key service exported {} bytes from a record of {} bytes",
                    exported.len(),
                    record.len()
                ));
                Ok(exported)
            }
        }
    }

    /// Whether the secure world will unwrap the key at all.
    pub fn usable(&self, key_blob: &[u8], app_id: &[u8]) -> Result<()> {
        match self {
            KeyService::Newer(km) => km.usable(key_blob, app_id),
            KeyService::Older(km) => km.usable(key_blob, app_id, &[]),
        }
    }
}
