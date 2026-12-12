pub mod encryption;
pub mod fscrypt;
pub mod gatekeeper;
pub mod keystore;
pub mod keystore2;
pub mod locksettings;
pub mod refused;
pub mod sharedsecret;
pub mod token;
pub mod user;
pub mod weaver;

#[cfg(target_os = "android")]
pub mod data;
#[cfg(target_os = "android")]
pub mod keymaster_hidl;
#[cfg(target_os = "android")]
pub mod keymint;
#[cfg(target_os = "android")]
pub mod keyservice;
#[cfg(target_os = "android")]
pub mod keystore2;

#[cfg(target_os = "android")]
impl keystore::Decryptor for keymint::KeyMint<'_> {
    fn gcm_decrypt(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], body: &[u8], note: Option<&token::Token>) -> anyhow::Result<Vec<u8>> {
        keymint::KeyMint::gcm_decrypt(self, key_blob, app_id, nonce, body, note)
    }
}

#[cfg(target_os = "android")]
impl keystore::Decryptor for keymaster_hidl::KeymasterHidl<'_> {
    fn gcm_decrypt(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], body: &[u8], note: Option<&token::Token>) -> anyhow::Result<Vec<u8>> {
        keymaster_hidl::KeymasterHidl::gcm_decrypt(self, key_blob, app_id, nonce, body, note)
    }
}

#[cfg(target_os = "android")]
impl keystore::Decryptor for keyservice::KeyService<'_> {
    fn gcm_decrypt(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], body: &[u8], note: Option<&token::Token>) -> anyhow::Result<Vec<u8>> {
        keyservice::KeyService::gcm_decrypt(self, key_blob, app_id, nonce, body, note)
    }
}
