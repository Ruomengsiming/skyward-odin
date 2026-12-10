//! Having the phone's older key service undo an encryption. This is the
//! kind of key service a phone ran before the newer one: it is a hardware
//! service reached over the other driver, and numbers its methods its own
//! way. It does the same job for reading the data partition as the newer
//! kind does, so [`data`](crate::data) treats them alike.

// The calls and answers serve the phone's own driver and the host tests.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use anyhow::{bail, Context, Result};
use skyward_binder::hidl::{Answer, Message};
use skyward_binder::parcel::Payload;

/// The older kind, a hardware service. A phone describes it as Keymaster
/// 4.1, which numbers its methods as 4.0 does and adds a few of its own.
/// The handle is reached as @4.1 (how it registers); the call parcel
/// carries @4.0 because begin() is defined there and enforceInterface
/// checks for that token — a @4.1 token on begin() is rejected.
pub const HARDWARE_SERVICE: &str = "android.hardware.keymaster@4.1::IKeymasterDevice";
const INTERFACE: &str = "android.hardware.keymaster@4.0::IKeymasterDevice";
const INSTANCE: &str = "default";

/// The methods this kind answers, as the HIDL compiler numbers them: the
/// service's own methods start after IBase's reserved ones, which carry no
/// user serial of their own, so the first method of IKeymasterDevice is
/// the first call after the base.
const BEGIN: u32 = 16;
const UPDATE: u32 = 17;
const FINISH: u32 = 18;
const ABORT: u32 = 19;
const UPGRADE_KEY: u32 = 12;
const GET_KEY_CHARACTERISTICS: u32 = 9;
const EXPORT_KEY: u32 = 10;
const GET_HARDWARE_INFO: u32 = 1;
/// The three calls the phone's own keystore2 makes when it starts, which
/// agree on the HMAC the secure world uses to check what it hands back.
const GET_HMAC_SHARING_PARAMETERS: u32 = 2;
const COMPUTE_SHARED_HMAC: u32 = 3;
const ADD_RNG_ENTROPY: u32 = 5;
/// Make a key, and drop one: the two a key the phone already holds is
/// not involved in, so they say whether the secure world answers at all
/// without asking about any key it already has.
const GENERATE_KEY: u32 = 6;
const DELETE_KEY: u32 = 13;
/// The first method of IKeymasterDevice, which tells the secure world which
/// build is running. A dead end (opcode 0 is not a method either interface
/// answers) but left in for reference.
const CONFIGURE: u32 = 0;
/// The @4.1 methods, after the nineteen @4.0 ones: what the booted system
/// calls to tell the secure world the device is unlocked and that the
/// early boot is over. The recovery calls neither, so the secure world
/// still treats the device as locked and refuses a key the unlocked system
/// made — which is what the recovery has to fix here.
const DEVICE_LOCKED: u32 = 20;
const EARLY_BOOT_ENDED: u32 = 21;

const PURPOSE_DECRYPT: i32 = 1;
const ALGORITHM_AES: i32 = 32;
const BLOCK_MODE_GCM: i32 = 32;
const KEY_SIZE_256: i32 = 256;
const HARDWARE_TYPE_TEE: i32 = 1;

/// The settings a key is asked for with, as this kind numbers them.
const TAG_PURPOSE: i32 = 536_870_913;
const TAG_ALGORITHM: i32 = 268_435_458;
const TAG_KEY_SIZE: i32 = 805_306_371;
const TAG_BLOCK_MODE: i32 = 536_870_916;
const TAG_PADDING: i32 = 536_870_918;
const TAG_MIN_MAC_LENGTH: i32 = 805_306_376;
const TAG_NO_AUTH_REQUIRED: i32 = 1_879_048_695;
/// The record the phone keeps for the data partition asks for rollback
/// resistance, and a key asked for the same way is refused here with
/// ROLLBACK_RESISTANCE_UNAVAILABLE (-67), so the constant is kept for
/// reading that refusal rather than used to make a key with.
const TAG_ROLLBACK_RESISTANCE: i32 = 1_879_048_495;
pub const TAG_APPLICATION_ID: i32 = -1_879_047_591;

/// Which field of the union that holds a setting's value the value sits in,
/// as the kind numbers the union's fields in the order it declares them: the
/// run of enums first, then the kinds that hold a number. Saying which one
/// it is matters, because the far side reads the value out of the field the
/// name picks rather than out of the setting's own tag.
const UNION_ALGORITHM: u32 = 0;
const UNION_BLOCK_MODE: u32 = 1;
const UNION_PADDING: u32 = 2;
const UNION_PURPOSE: u32 = 7;
const UNION_BOOL: u32 = 11;
const UNION_INTEGER: u32 = 12;

/// The padding a key that never pads its messages is made with, which is
/// the only one an AES-GCM key may be opened under.
const PADDING_NONE: i32 = 1;

/// The tags an AES-GCM decryption is opened with. What value a tag carries
/// travels in the tag's own high bits, which is why the numbers look
/// arbitrary.
const TAG_MAC_LENGTH: i32 = 805_307_371;
const TAG_APPLICATION_DATA: i32 = -1_879_047_492;
/// What build the key is being renewed to, which the service needs told
/// before it will hand back a renewed key rather than nothing.
const TAG_OS_VERSION: i32 = 805_307_073;
const TAG_OS_PATCHLEVEL: i32 = 805_307_074;
const TAG_VENDOR_PATCHLEVEL: i32 = 805_307_086;
const TAG_BOOT_PATCHLEVEL: i32 = 805_307_087;
const TAG_NONCE: i32 = -1_879_047_191;

/// The kind of a tag, carried in its own high bits: what sort of value it
/// holds. A byte tag holds a run of bytes (such as what a key is bound
/// to); a number tag holds a number, a whole number twice as wide as the
/// rest for the tags that measure in the long way.
const KIND_MASK: u32 = 0xF000_0000;
const KIND_BYTES: u32 = 0x9000_0000;
const KIND_BIGNUM: u32 = 0xA000_0000;
const KIND_ULONG: u32 = 0x5000_0000;
const KIND_DATE: u32 = 0x7000_0000;

/// What a key parameter's value is, as the key service reports it: a
/// number for the tags whose value is a number, or the bytes for the tags
/// whose value is a run of bytes.
pub enum TagValue {
    Number(i64),
    Bytes(Vec<u8>),
}

/// How long the nonce of an AES-GCM key is here.
const NONCE_BYTES: usize = 12;
/// How long an AES-GCM tag is: the last bytes of a wrapped key's body.
const TAG_BYTES: usize = 16;

/// The key service's way of saying the key was made under an older build of
/// the phone's own firmware and has to be renewed before it will be used.
const KEY_REQUIRES_UPGRADE: i32 = -62;

/// What [`begin`](KeymasterHidl::begin) says when the service answers with
/// [`KEY_REQUIRES_UPGRADE`], so a caller can tell that from any other
/// refusal and renew the key instead of giving up.
const RENEWAL: &str = "renew the key";

/// Whether `e` is the service asking for the key to be renewed, as
/// [`RENEWAL`] says it and nothing else does.
fn renewal_asked(e: &anyhow::Error) -> bool {
    e.to_string() == RENEWAL
}

/// One key parameter, as the far side lays it out in memory: the tag, the
/// name of the union field that holds the value, the value itself, and a
/// vector of bytes for the tags whose value is bytes rather than a number.
/// The union is written straight after the tag with no padding between,
/// because the far side aligns each field of the parcel on its own width.
const KEY_PARAMETER_BYTES: usize = 32;
/// Where the union says which of its fields the value sits in.
const KEY_PARAMETER_UNION: usize = 4;
/// Where inside a key parameter the value sits.
const KEY_PARAMETER_VALUE: usize = 8;
/// Where inside a key parameter the byte vector's pointer sits.
const KEY_PARAMETER_BLOB: usize = 16;

/// The auth token a key guarded by the screen lock carries, flat as the far
/// side lays it out: five numbers, then a vector of bytes for the MAC.
const AUTH_TOKEN_BYTES: usize = 56;

/// How much room a vector's frame takes inside a struct: where its bytes
/// are, how many there are, and the padding that follows.
const VECTOR_FRAME: usize = 16;
/// Where inside an auth token the MAC vector's pointer sits.
const AUTH_TOKEN_MAC: usize = 40;

/// The verification token that rides along with update and finish, flat as
/// the far side lays it out.
const VERIFICATION_TOKEN_BYTES: usize = 56;
/// Where inside a verification token the verified parameters sit.
const VERIFICATION_PARAMETERS: usize = 16;
/// Where inside a verification token the MAC vector's pointer sits.
const VERIFICATION_MAC: usize = 40;

/// Write one setting into a key parameter's slot in `array`. The tag says
/// what the setting is for, `variant` names which field of the union that
/// holds its value the value sits in, and the value follows straight after;
/// bytes always sit in the vector that follows rather than in the union.
fn write_parameter(array: &mut Vec<u8>, tag: i32, variant: u32, value: u64, bytes: &[u8]) {
    let mut slot = vec![0u8; KEY_PARAMETER_BYTES];
    slot[0..4].copy_from_slice(&tag.to_le_bytes());
    slot[KEY_PARAMETER_UNION..KEY_PARAMETER_UNION + 4].copy_from_slice(&variant.to_le_bytes());
    slot[KEY_PARAMETER_VALUE..KEY_PARAMETER_VALUE + 8].copy_from_slice(&value.to_le_bytes());
    // The byte vector's pointer and count start empty; point_into fills
    // the pointer when there are bytes to hand over.
    slot[KEY_PARAMETER_BLOB..KEY_PARAMETER_BLOB + 8].copy_from_slice(&0u64.to_le_bytes());
    slot[KEY_PARAMETER_BLOB + 8..KEY_PARAMETER_BLOB + 12].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    array.extend_from_slice(&slot);
}

/// The byte vector that rides inside the key parameter just written as
/// number `index` in a run of them.
fn parameter_blob_offset(index: usize) -> usize {
    index * KEY_PARAMETER_BYTES + KEY_PARAMETER_BLOB
}

/// What the key service has to be told to use an AES-GCM key: how it is
/// used, how long its tag is, what it is bound to, and the nonce it was
/// encrypted under. The parameters are laid out as one array the far side
/// reads element by element; each element's byte vector is pointed at
/// separately when it has bytes to carry.
fn gcm_params(m: &mut Message, app_id: &[u8], app_data: &[u8], nonce: &[u8]) {
    let mut array = Vec::new();
    let mut blobs: Vec<(usize, Vec<u8>)> = Vec::new();

    let mut one = |array: &mut Vec<u8>, blobs: &mut Vec<(usize, Vec<u8>)>, tag: i32, variant: u32, value: u64, bytes: &[u8]| {
        let index = array.len() / KEY_PARAMETER_BYTES;
        write_parameter(array, tag, variant, value, bytes);
        // Every parameter's byte vector gets an object, even an empty one:
        // the far side reads them in order and expects one per field.
        blobs.push((parameter_blob_offset(index), bytes.to_vec()));
    };

    // Full AES-GCM begin() params, matching what the key was created with.
    // No PADDING: the key was never authorized for one, and the service
    // refuses an un-authorized mode with INCOMPATIBLE_BLOCK_MODE (-8).
    // No PURPOSE either: unlike keystore2's createOperation, this interface
    // takes the purpose as begin()'s own first argument, and putting it in
    // the settings as well is refused with INVALID_ARGUMENT (-38).
    one(&mut array, &mut blobs, TAG_BLOCK_MODE, UNION_BLOCK_MODE, BLOCK_MODE_GCM as u64, &[]);
    // The key was made never to pad its messages, and the service will not
    // open one under any other setting: without this it says the padding
    // does not fit the block mode (-11).
    one(&mut array, &mut blobs, TAG_PADDING, UNION_PADDING, PADDING_NONE as u64, &[]);
    one(&mut array, &mut blobs, TAG_MAC_LENGTH, UNION_INTEGER, 128, &[]); // 128-bit tag, in bits
    if !app_id.is_empty() {
        one(&mut array, &mut blobs, TAG_APPLICATION_ID, UNION_INTEGER, 0, app_id);
    }
    if !app_data.is_empty() {
        one(&mut array, &mut blobs, TAG_APPLICATION_DATA, UNION_INTEGER, 0, app_data);
    }
    one(&mut array, &mut blobs, TAG_NONCE, UNION_INTEGER, 0, nonce);

    let count = array.len() / KEY_PARAMETER_BYTES;
    // TEMP: dump params hex.
    {
        let stride = KEY_PARAMETER_BYTES;
        let mut hex = String::new();
        for (i, b) in array.iter().enumerate() {
            if i % stride == 0 {
                hex.push_str(&format!("\n  KP[{i}]: "));
            }
            hex.push_str(&format!("{b:02x} "));
        }
        let _ = std::fs::write("/skyward/run/kp.txt", format!("count={count} stride={stride}{hex}\n"));
    }
    let bytes_at = m.keep(array.clone());
    let array_at = m.framed_bytes(bytes_at, count, array.len());
    for (offset, bytes) in blobs {
        m.point_into(array_at, offset as u64, &bytes);
    }
}

/// What the service has to be told to renew a key: what it is bound to, and
/// no application data. A key made for an older build of the firmware is
/// bound to the same application id, which the renewal has to be given or
/// the service cannot load the key to renew it.
fn upgrade_params(m: &mut Message, app_id: &[u8]) -> Result<()> {
    let mut array = Vec::new();
    let mut blobs: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut one = |array: &mut Vec<u8>, blobs: &mut Vec<(usize, Vec<u8>)>, tag: i32, bytes: &[u8]| {
        let index = array.len() / KEY_PARAMETER_BYTES;
        write_parameter(array, tag, UNION_INTEGER, 0, bytes);
        blobs.push((parameter_blob_offset(index), bytes.to_vec()));
    };
    let mut number = |array: &mut Vec<u8>, blobs: &mut Vec<(usize, Vec<u8>)>, tag: i32, value: i32| {
        let index = array.len() / KEY_PARAMETER_BYTES;
        write_parameter(array, tag, UNION_INTEGER, value as u64, &[]);
        blobs.push((parameter_blob_offset(index), Vec::new()));
    };
    // The build the key is renewed to, in the same four numbers the phone's
    // own keys carry. Without them the service has nothing to renew the key
    // to and answers with no key at all.
    number(&mut array, &mut blobs, TAG_OS_VERSION, os_version()?);
    number(&mut array, &mut blobs, TAG_OS_PATCHLEVEL, patch_level("ro.build.version.security_patch")?);
    number(&mut array, &mut blobs, TAG_VENDOR_PATCHLEVEL, patch_level("ro.vendor.build.security_patch")?);
    number(&mut array, &mut blobs, TAG_BOOT_PATCHLEVEL, patch_level("ro.vendor.build.security_patch")?);
    one(&mut array, &mut blobs, TAG_APPLICATION_ID, app_id);
    one(&mut array, &mut blobs, TAG_APPLICATION_DATA, &[]);
    let count = array.len() / KEY_PARAMETER_BYTES;
    let bytes_at = m.keep(array.clone());
    let array_at = m.framed_bytes(bytes_at, count, array.len());
    for (offset, bytes) in blobs {
        m.point_into(array_at, offset as u64, &bytes);
    }
    Ok(())
}

/// The settings a key is asked for with when it is made: what it is for,
/// what it is made of, how big, how it wraps its messages, how long its tag
/// is, that it needs no screen lock, what world it lives in, and what it is
/// bound to. These make a key of the same shape as the one the phone keeps
/// for the data partition, so whether the secure world will take them says
/// whether that world answers at all.
fn generate_params(m: &mut Message, app_id: &[u8]) {
    let mut array = Vec::new();
    let mut blobs: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut one = |array: &mut Vec<u8>, blobs: &mut Vec<(usize, Vec<u8>)>, tag: i32, variant: u32, value: u64, bytes: &[u8]| {
        let index = array.len() / KEY_PARAMETER_BYTES;
        write_parameter(array, tag, variant, value, bytes);
        blobs.push((parameter_blob_offset(index), bytes.to_vec()));
    };
    one(&mut array, &mut blobs, TAG_PURPOSE, UNION_PURPOSE, PURPOSE_DECRYPT as u64, &[]);
    one(&mut array, &mut blobs, TAG_ALGORITHM, UNION_ALGORITHM, ALGORITHM_AES as u64, &[]);
    one(&mut array, &mut blobs, TAG_KEY_SIZE, UNION_INTEGER, KEY_SIZE_256 as u64, &[]);
    one(&mut array, &mut blobs, TAG_BLOCK_MODE, UNION_BLOCK_MODE, BLOCK_MODE_GCM as u64, &[]);
    one(&mut array, &mut blobs, TAG_PADDING, UNION_PADDING, PADDING_NONE as u64, &[]);
    one(&mut array, &mut blobs, TAG_MIN_MAC_LENGTH, UNION_INTEGER, 128, &[]);
    one(&mut array, &mut blobs, TAG_NO_AUTH_REQUIRED, UNION_BOOL, 1, &[]);
    one(&mut array, &mut blobs, TAG_APPLICATION_ID, UNION_INTEGER, 0, app_id);
    let count = array.len() / KEY_PARAMETER_BYTES;
    let bytes_at = m.keep(array.clone());
    let array_at = m.framed_bytes(bytes_at, count, array.len());
    for (offset, bytes) in blobs {
        m.point_into(array_at, offset as u64, &bytes);
    }
}

/// The phone's older key service, as this program talks to it. Unlike the
/// newer kind, a decryption here is named by a number the service hands
/// back rather than by an object of its own.
pub struct KeymasterHidl<'a> {
    device: skyward_binder::driver::Handle<'a>,
}

impl<'a> KeymasterHidl<'a> {
    /// Reach the running key service over the driver the phone's hardware
    /// services talk over, or say that none is.
    pub fn open(hardware: &'a skyward_binder::driver::Binder) -> Result<KeymasterHidl<'a>> {
        let device = skyward_binder::hidl::find(hardware, HARDWARE_SERVICE, INSTANCE)?
            .with_context(|| format!("{HARDWARE_SERVICE} is not running; the phone's key service has to be started first"))?;
        Ok(KeymasterHidl { device })
    }

    /// Tell the secure world which build is running: the installed system's
    /// version and patch level, and the vendor partition's patch level. It
    /// records the version a key was made under and refuses a key made under
    /// a build newer than the one it is told of, so a recovery that never
    /// told it refuses the keys the installed system made as a key it cannot
    /// recognise. The values are read from the properties the recovery
    /// adopted from the installed system.
    pub fn configure(&self) -> Result<()> {
        let os_version = prop_number("ro.build.version.sdk")?;
        let os_patch = patch_level("ro.build.version.security_patch")?;
        let vendor_patch = patch_level("ro.vendor.build.security_patch")?;
        // The service registers as @4.1; the calls the service answers with
        // an ErrorCode of its own (the key calls) carry the @4.0 token that
        // begin() is defined under, but configure() is not answered there,
        // so the @4.1 token is used for it.
        let mut m = Message::call(HARDWARE_SERVICE);
        m.u32(os_version as u32);
        m.u32(os_patch as u32);
        m.u32(vendor_patch as u32);
        let reply = self
            .device
            .transact(CONFIGURE, &m)
            .context("tell the secure world which build is running")?;
        let raw = reply.bytes().to_vec();
        // TEMP: keep the reply as it came, to read it by hand.
        let mut dump = format!("configure({os_version}, {os_patch}, {vendor_patch}) raw reply {} bytes", raw.len());
        append_hex(&mut dump, &raw, "CFG");
        let _ = std::fs::write("/skyward/run/configure.txt", dump);
        let outcome = (|| {
            let mut read = Answer::new(&raw);
            read.status().context("tell the secure world which build is running")?;
            let error = read.i32().context("read what the service said of the build")?;
            if error != 0 {
                anyhow::bail!("the secure world refused the build with code {error}, {}", error_name(error));
            }
            Ok(())
        })();
        match &outcome {
            Ok(()) => {
                let _ = skyward_sys::kmsg(&format!("the secure world is told the build is {os_version} {os_patch} {vendor_patch}"));
            }
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("the secure world would not take the build {os_version} {os_patch} {vendor_patch}: {e:#}"));
            }
        }
        outcome
    }

    /// Undo an AES-GCM encryption the key service did with `key_blob`. As
    /// with the newer kind, the plaintext only comes back when `app_id`
    /// is the one the key was made for, and a key guarded by a screen lock
    /// takes the note the secure world wrote when it was answered. The
    /// body is ciphertext followed by its 16-byte tag; both go to update
    /// as more ciphertext, and finish checks the tag with no signature of
    /// its own — the same way vold feeds a wrapped key.
    pub fn gcm_decrypt(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], body: &[u8], note: Option<&crate::token::Token>) -> Result<Vec<u8>> {
        anyhow::ensure!(body.len() >= TAG_BYTES, "the wrapped key is {} bytes, too few to hold a tag", body.len());
        let handle = match self.begin(key_blob, app_id, &[], nonce, note) {
            Ok(handle) => handle,
            // A key made for an older build of the firmware is refused with
            // a code of its own; renewing it for the build running now is
            // the way the phone answers that, and the renewed key is the
            // one that opens.
            Err(e) if renewal_asked(&e) => {
                let renewed = self.upgrade(key_blob, app_id, nonce)?;
                self.begin(&renewed, app_id, &[], nonce, note)?
            }
            Err(e) => return Err(e),
        };
        let mut out = self.update(handle, body)?;
        out.extend_from_slice(&self.finish(handle)?);
        Ok(out)
    }

    /// Open a decryption and keep the number it goes by. What comes back is
    /// the settings the service added, and then the number of the
    /// decryption, so the settings are stepped over to reach it. A key made
    /// under an older build of the firmware is refused with a code of its
    /// own, which is read off the reply directly so the caller can renew it.
    fn begin(&self, key_blob: &[u8], app_id: &[u8], app_data: &[u8], nonce: &[u8], note: Option<&crate::token::Token>) -> Result<u64> {
        self.begin_inner(key_blob, app_id, app_data, nonce, note, true)
    }

    /// Open a decryption with no settings of its own, which says whether a
    /// refusal comes from the settings this program sends or from the key.
    fn begin_plain(&self, key_blob: &[u8]) -> Result<u64> {
        self.begin_inner(key_blob, &[], &[], &[0; NONCE_BYTES], None, false)
    }

    fn begin_inner(
        &self,
        key_blob: &[u8],
        app_id: &[u8],
        app_data: &[u8],
        nonce: &[u8],
        note: Option<&crate::token::Token>,
        settings: bool,
    ) -> Result<u64> {
        let mut m = Message::call(INTERFACE);
        m.u32(PURPOSE_DECRYPT as u32);
        m.bytes(key_blob);
        if settings {
            gcm_params(&mut m, app_id, app_data, nonce);
        } else {
            empty_params(&mut m);
        }
        // A key guarded by the screen lock takes the note the secure world
        // wrote when the user answered it; one that is not guarded takes
        // nothing. Either way the service takes a token: an empty MAC
        // says there is none.
        auth_token(&mut m, note);
        let reply = self
            .device
            .transact(BEGIN, &m)
            .with_context(|| format!("start a decryption (code {BEGIN}, {} bytes)", m.values().len()))?;
        let raw = reply.bytes();
        let mut read = Answer::new(raw);
        read.status().context("start a decryption")?;
        let error = read.i32().context("read what the service said of the key")?;
        // The key was made under an older build of the firmware, which the
        // service says with a code of its own; the caller answers it by
        // renewing the key and starting again on the renewed one.
        if error == KEY_REQUIRES_UPGRADE {
            anyhow::bail!("{RENEWAL}");
        }
        if error != 0 {
            anyhow::bail!("the service refused the key with code {error}, {}", error_name(error));
        }
        let _settings = read.vector().context("read the settings the decryption came back with")?;
        read.u64().context("read the decryption the key service opened")
    }

    /// Feed the decryption the body to undo.
    fn update(&self, handle: u64, input: &[u8]) -> Result<Vec<u8>> {
        let mut m = Message::call(INTERFACE);
        m.u64(handle);
        empty_params(&mut m);
        m.bytes(input);
        auth_token(&mut m, None);
        verification_token(&mut m);
        let reply = self.device.transact(UPDATE, &m).context("feed the decryption")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("feed the decryption")?;
        let error = read.i32().context("read what the service said of the body")?;
        if error != 0 {
            anyhow::bail!("the service refused the body with code {error}, {}", error_name(error));
        }
        let _consumed = read.u32().context("read how much the decryption took")?;
        let _settings = read.vector().context("read the settings the decryption gave back")?;
        read.vector().context("read what the decryption gave back").map(|b| b.to_vec())
    }

    /// Close the decryption, which is where a wrong key is refused. The
    /// signature is the GCM tag to check against what was decrypted.
    fn finish_with(&self, handle: u64, signature: &[u8]) -> Result<Vec<u8>> {
        let mut m = Message::call(INTERFACE);
        m.u64(handle);
        empty_params(&mut m);
        m.bytes(&[]); // no more input
        m.bytes(signature); // the tag to verify
        auth_token(&mut m, None);
        verification_token(&mut m);
        let reply = self.device.transact(FINISH, &m).context("close the decryption")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("close the decryption, which is where a wrong key is refused")?;
        let error = read.i32().context("read what the service said of the close")?;
        if error != 0 {
            anyhow::bail!("the service refused the close with code {error}, {}", error_name(error));
        }
        let _settings = read.vector().context("read the settings the decryption gave back")?;
        read.vector().context("read what the decryption ended with").map(|b| b.to_vec())
    }

    /// Close the decryption with no signature to check, which is how an
    /// operation that produced no tag ends.
    fn finish(&self, handle: u64) -> Result<Vec<u8>> {
        self.finish_with(handle, &[])
    }

    fn abort(&self, handle: u64) -> Result<()> {
        let mut m = Message::call(INTERFACE);
        m.u64(handle);
        let reply = self.device.transact(ABORT, &m).context("drop the decryption")?;
        Answer::new(reply.bytes()).status().context("drop the decryption")
    }

    /// A key for the firmware running now, from one made under an older
    /// build. What it is bound to has to be given again, as the renewal's
    /// own parameters, or the service cannot load the key to renew it.
    pub fn upgrade(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8]) -> Result<Vec<u8>> {
        let mut m = Message::call(INTERFACE);
        m.bytes(key_blob);
        upgrade_params(&mut m, app_id)?;
        let reply = self.device.transact(UPGRADE_KEY, &m).context("renew the key")?;
        // TEMP: keep the upgrade reply as it came.
        {
            let raw = reply.bytes();
            let mut s = format!("raw reply {} bytes", raw.len());
            append_hex(&mut s, raw, "UP");
            let _ = std::fs::write("/skyward/run/upgrade.txt", s);
        }
        let mut read = Answer::new(reply.bytes());
        read.status().context("renew the key")?;
        let error = read.i32().context("read what the service said of the renewal")?;
        if error != 0 {
            anyhow::bail!("the service refused the renewal with code {error}, {}", error_name(error));
        }
        // TEMP: read the frame the vector's own object points at, to see
        // whether a renewed key is there and this program is reading the
        // frame's two fields the wrong way round.
        {
            let raw = reply.bytes();
            if raw.len() >= 48 {
                let object = &raw[8..48];
                let at = u64::from_le_bytes(object[8..16].try_into().expect("eight bytes"));
                let length = u64::from_le_bytes(object[16..24].try_into().expect("eight bytes"));
                let mut s = format!("object buffer={at:#x} length={length}\n");
                if at != 0 && (16..=4096).contains(&length) {
                    let header = unsafe { std::slice::from_raw_parts(at as *const u8, length as usize) };
                    append_hex(&mut s, header, "FRM");
                }
                let _ = std::fs::write("/skyward/run/upframe.txt", s);
            }
        }
        read.vector().context("read the renewed key").map(|b| b.to_vec())
    }

    /// What the key service gives back for `key_blob` in the form `format`
    /// asks for: for a symmetric key, the key itself, which is what the
    /// storage hardware wants of a key the secure world holds wrapped. The
    /// phone's own vold asks for this before it hands the key to the kernel,
    /// and without it the kernel is given the wrapped form and will not take
    /// it.
    pub fn export_key(&self, format: u32, key_blob: &[u8], client_id: &[u8]) -> Result<Vec<u8>> {
        let mut m = Message::call(INTERFACE);
        m.u32(format);
        m.bytes(key_blob);
        m.bytes(client_id);
        m.bytes(&[]);
        let reply = self.device.transact(EXPORT_KEY, &m).context("export the key")?;
        // TEMP: keep the export reply as it came.
        {
            let raw = reply.bytes();
            let mut s = format!("raw reply {} bytes", raw.len());
            append_hex(&mut s, raw, "EX");
            let _ = std::fs::write("/skyward/run/export.txt", s);
        }
        let mut read = Answer::new(reply.bytes());
        read.status().context("export the key")?;
        let error = read.i32().context("read what the service said of the export")?;
        if error != 0 {
            anyhow::bail!("the service refused to export the key with code {error}, {}", error_name(error));
        }
        read.vector().context("read the exported key").map(|b| b.to_vec())
    }

    /// Whether the secure world will unwrap the key at all: a decryption is
    /// opened on it under a nonce of nothing and dropped again, which reads
    /// nothing and changes nothing.
    pub fn usable(&self, key_blob: &[u8], app_id: &[u8], app_data: &[u8]) -> Result<()> {
        let handle = self.begin(key_blob, app_id, app_data, &[0; NONCE_BYTES], None)?;
        self.abort(handle)
    }

    /// Open and drop a decryption with no settings at all, which says
    /// whether a refusal comes from the settings or from the key.
    pub fn usable_plain(&self, key_blob: &[u8]) -> Result<()> {
        let handle = self.begin_plain(key_blob)?;
        self.abort(handle)
    }

    /// A key of the same shape as the one the phone keeps for the data
    /// partition, made by the secure world now. Whether the secure world
    /// will make one at all says whether the path to it is open, and the
    /// key's own characteristics then say whether the parameters come back
    /// laid out the way this program reads them.
    pub fn generate(&self, app_id: &[u8]) -> Result<Vec<u8>> {
        let mut m = Message::call(INTERFACE);
        generate_params(&mut m, app_id);
        let reply = self.device.transact(GENERATE_KEY, &m).context("ask for a new key")?;
        // TEMP: keep the reply as it came.
        {
            let raw = reply.bytes();
            let mut s = format!("raw reply {} bytes", raw.len());
            append_hex(&mut s, raw, "GEN");
            let _ = std::fs::write("/skyward/run/gen.txt", s);
        }
        let mut read = Answer::new(reply.bytes());
        read.status().context("ask for a new key")?;
        let error = read.i32().context("read what the service said of the new key")?;
        if error != 0 {
            anyhow::bail!("the service refused to make a key with code {error}, {}", error_name(error));
        }
        let blob = read.vector().context("read the new key")?.to_vec();
        // TEMP: keep the key itself, to compare its shape with the one
        // the phone already holds for the data partition.
        {
            let _ = std::fs::write("/skyward/run/genkey.bin", &blob);
        }
        Ok(blob)
    }

    /// What the key service says of a key's characteristics, with the whole
    /// reply kept as it came. The parameters that come back are laid out as
    /// the far side chooses, so reading them as they are says which layout
    /// of a key parameter is the one the far side writes.
    pub fn characteristics_raw(&self, key_blob: &[u8], app_id: &[u8]) -> Result<Vec<u8>> {
        let mut m = Message::call(INTERFACE);
        m.bytes(key_blob);
        m.bytes(app_id); // the key's binding travels in the client id slot
        m.bytes(&[]); // and there is no application data
        let reply = self
            .device
            .transact(GET_KEY_CHARACTERISTICS, &m)
            .context("ask what the new key may be used for")?;
        // TEMP: keep the reply as it came, to read where the parameters sit.
        {
            let raw = reply.bytes();
            let mut s = format!("raw reply {} bytes", raw.len());
            append_hex(&mut s, raw, "KCR");
            let _ = std::fs::write("/skyward/run/kc_raw.txt", s);
        }
        Ok(reply.bytes().to_vec())
    }

    /// Drop a key the secure world holds. A key made only for this check is
    /// dropped so nothing of it is left behind.
    pub fn delete_key(&self, key_blob: &[u8]) -> Result<()> {
        let mut m = Message::call(INTERFACE);
        m.bytes(key_blob);
        let reply = self.device.transact(DELETE_KEY, &m).context("drop the key")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("drop the key")?;
        let error = read.i32().context("read what the service said of the key")?;
        if error != 0 {
            anyhow::bail!("the service refused to drop the key with code {error}, {}", error_name(error));
        }
        Ok(())
    }

    /// What the key service says of itself: its own version and the world
    /// it keeps its keys in. The answer is the error it reports and the
    /// whole reply after that, kept as it came so it can be read by hand.
    pub fn hardware_info(&self) -> Result<(i32, Vec<u8>)> {
        let mut m = Message::call(INTERFACE);
        let reply = self.device.transact(GET_HARDWARE_INFO, &m).context("ask what the key service is")?;
        let raw = reply.bytes().to_vec();
        let mut read = Answer::new(&raw);
        read.status().context("ask what the key service is")?;
        let error = read.i32().context("read what the service said of itself")?;
        Ok((error, raw))
    }

    /// The seed and nonce the key service offers for agreeing on a shared
    /// HMAC, which is the first of the calls the phone's own keystore2
    /// makes when it starts. The answer is one structure — the seed's
    /// pointer and length, then the 32-byte nonce — followed by the seed's
    /// own object, so the seed is read from that object rather than through
    /// the pointer the structure holds.
    pub fn get_hmac_sharing_parameters(&self) -> Result<(Vec<u8>, Vec<u8>)> {
        let mut m = Message::call(INTERFACE);
        let reply = self
            .device
            .transact(GET_HMAC_SHARING_PARAMETERS, &m)
            .context("ask for the hmac sharing parameters")?;
        let raw = reply.bytes();
        {
            let mut s = format!("raw reply {} bytes", raw.len());
            append_hex(&mut s, raw, "HSP");
            let _ = std::fs::write("/skyward/run/hsp.txt", s);
        }
        let mut read = Answer::new(raw);
        read.status().context("ask for the hmac sharing parameters")?;
        let error = read.i32().context("read what the service said of the hmac parameters")?;
        if error != 0 {
            anyhow::bail!(
                "the service refused to share hmac parameters with code {error}, {}",
                error_name(error)
            );
        }
        let structure = read.structure().context("read the hmac sharing parameters")?;
        if structure.len() < 48 {
            anyhow::bail!("the hmac sharing parameters came back {} bytes, not 48", structure.len());
        }
        let seed_size = u32::from_le_bytes(structure[8..12].try_into().expect("four bytes")) as usize;
        let nonce = structure[16..48].to_vec();
        let seed = if seed_size == 0 {
            Vec::new()
        } else {
            read.pointed().context("read the seed the parameters point at")?.to_vec()
        };
        Ok((seed, nonce))
    }

    /// Settle the shared HMAC from the parameters every keymint device
    /// offers, which is the second of the calls keystore2 makes at start.
    pub fn compute_shared_hmac(&self, params: &[(Vec<u8>, Vec<u8>)]) -> Result<Vec<u8>> {
        let mut m = Message::call(INTERFACE);
        // A run of HmacSharingParameters: each is the seed's pointer and
        // length, then its 32-byte nonce, so 48 bytes apiece.
        let mut array = Vec::new();
        let mut blobs: Vec<(usize, Vec<u8>)> = Vec::new();
        for (i, (seed, nonce)) in params.iter().enumerate() {
            let base = i * 48;
            array.extend_from_slice(&[0u8; 48]);
            // The seed travels as a pointer and a length; the pointer is
            // filled in by point_into, but the length has to be written
            // here or the far side reads the seed as empty.
            array[base + 8..base + 12].copy_from_slice(&(seed.len() as u32).to_le_bytes());
            array[base + 16..base + 48].copy_from_slice(nonce);
            blobs.push((base, seed.clone()));
        }
        let count = params.len();
        let bytes_at = m.keep(array.clone());
        let array_at = m.framed_bytes(bytes_at, count, array.len());
        for (offset, bytes) in blobs {
            m.point_into(array_at, offset as u64, &bytes);
        }
        let reply = self
            .device
            .transact(COMPUTE_SHARED_HMAC, &m)
            .context("settle the shared hmac")?;
        let raw = reply.bytes();
        {
            let mut s = format!("raw reply {} bytes", raw.len());
            append_hex(&mut s, raw, "CSH");
            let _ = std::fs::write("/skyward/run/csh.txt", s);
        }
        let mut read = Answer::new(raw);
        read.status().context("settle the shared hmac")?;
        let error = read.i32().context("read what the service said of the shared hmac")?;
        if error != 0 {
            anyhow::bail!(
                "the service refused to settle the shared hmac with code {error}, {}",
                error_name(error)
            );
        }
        read.vector().context("read the shared hmac").map(|b| b.to_vec())
    }

    /// Feed the secure world more entropy, which is the third of the calls
    /// keystore2 makes at start.
    pub fn add_rng_entropy(&self, data: &[u8]) -> Result<()> {
        let mut m = Message::call(INTERFACE);
        m.bytes(data);
        let reply = self.device.transact(ADD_RNG_ENTROPY, &m).context("add entropy")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("add entropy")?;
        let error = read.i32().context("read what the service said of the entropy")?;
        if error != 0 {
            anyhow::bail!("the service refused the entropy with code {error}, {}", error_name(error));
        }
        Ok(())
    }

    /// What the key service says a key may be used for, as the older
    /// service numbers it: the tags the key was made with, which say how it
    /// may be used and what it is bound to. The key is only recognised when
    /// `app_id` is the one it was made bound to, so this says at once
    /// whether the binding is the right one — a wrong binding is refused
    /// with INVALID_KEY_BLOB (-33), the same error begin() gives.
    pub fn authorizations(&self, key_blob: &[u8], app_id: &[u8]) -> Result<Vec<(i32, TagValue)>> {
        self.authorizations_parts(key_blob, app_id, &[])
    }

    /// What the key service says a key may be used for, with the client id
    /// and the application data given apart: a key the service finds by one
    /// of them and not the other says which of the two it was made with.
    pub fn authorizations_parts(&self, key_blob: &[u8], client_id: &[u8], app_data: &[u8]) -> Result<Vec<(i32, TagValue)>> {
        let mut m = Message::call(INTERFACE);
        m.bytes(key_blob);
        m.bytes(client_id); // the key's binding travels in the client id slot
        m.bytes(app_data); // and the application data in its own
        let reply = self
            .device
            .transact(GET_KEY_CHARACTERISTICS, &m)
            .with_context(|| format!("ask what the key may be used for (code {GET_KEY_CHARACTERISTICS})"))?;
        let mut read = Answer::new(reply.bytes());
        // TEMP: keep the reply as it came, whether or not it is readable.
        {
            let raw = reply.bytes();
            let mut s = String::new();
            append_hex(&mut s, raw, "RAW");
            let _ = std::fs::write("/skyward/run/kc.txt", format!("raw reply {} bytes{s}\n", raw.len()));
        }
        read.status().context("ask what the key may be used for")?;
        let error = read.i32().context("read what the service said of the key")?;
        if error != 0 {
            anyhow::bail!("the service refused the key with code {error}, {}", error_name(error));
        }
        let kc = read.structure().context("read the key's characteristics")?;
        // TEMP: dump the characteristics and their parameter runs as they
        // came, to read where the layout was not the one expected.
        let mut dump = format!("characteristics {} bytes:", kc.len());
        append_hex(&mut dump, kc, "KC");
        let hardware = parameter_array(kc, 0, &mut dump).context("read the hardware-enforced characteristics")?;
        let software = parameter_array(kc, 16, &mut dump).context("read the software-enforced characteristics")?;
        let _ = std::fs::write("/skyward/run/kc.txt", dump);
        let mut out = hardware;
        out.extend(software);
        Ok(out)
    }

    /// Tell the secure world the device is unlocked, as the booted system
    /// would. A key made while the device was unlocked is not usable until
    /// the secure world is told the device is not locked; the recovery
    /// never says it, so the secure world still thinks the device is
    /// locked and refuses the key. The token is empty, as the interface
    /// says a TEE implementation receives.
    pub fn device_locked(&self, password_only: bool) -> Result<()> {
        let mut m = Message::call(HARDWARE_SERVICE);
        m.u32(password_only as u32);
        verification_token(&mut m);
        let reply = self
            .device
            .transact(DEVICE_LOCKED, &m)
            .context("tell the secure world the device is unlocked")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("tell the secure world the device is unlocked")?;
        let error = read.i32().context("read what the secure world said of the unlock")?;
        if error != 0 {
            anyhow::bail!("the secure world refused the unlock with code {error}, {}", error_name(error));
        }
        Ok(())
    }

    /// Say the early boot is over, which is the point where the device's
    /// own keys become usable. The recovery has to say it, or the secure
    /// world still thinks the early boot is going on.
    pub fn early_boot_ended(&self) -> Result<()> {
        let mut m = Message::call(HARDWARE_SERVICE);
        let reply = self.device.transact(EARLY_BOOT_ENDED, &m).context("say the early boot is over")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("say the early boot is over")?;
        let error = read.i32().context("read what the secure world said of the early boot")?;
        if error != 0 {
            anyhow::bail!("the secure world refused the early boot end with code {error}, {}", error_name(error));
        }
        Ok(())
    }
}

/// What the key service means by the code it answers with, as the interface
/// numbers them: a negative number naming which of its own refusals it was.
/// A refusal says what the service would not do, which is the whole of what
/// is needed to tell one broken call from another.
pub fn error_name(error: i32) -> &'static str {
    match error {
        0 => "ok",
        -1 => "root of trust already set",
        -2 => "unsupported purpose",
        -3 => "incompatible purpose",
        -4 => "unsupported algorithm",
        -5 => "incompatible algorithm",
        -6 => "unsupported key size",
        -7 => "unsupported block mode",
        -8 => "incompatible block mode",
        -9 => "unsupported mac length",
        -10 => "unsupported padding mode",
        -11 => "incompatible padding mode",
        -12 => "unsupported digest",
        -13 => "incompatible digest",
        -14 => "invalid expiration time",
        -15 => "invalid user id",
        -16 => "invalid authorization timeout",
        -17 => "unsupported key format",
        -18 => "incompatible key format",
        -21 => "invalid input length",
        -24 => "key not yet valid",
        -25 => "key expired",
        -26 => "key user not authenticated",
        -27 => "output parameter null",
        -28 => "invalid operation handle",
        -29 => "insufficient buffer space",
        -30 => "verification failed",
        -31 => "too many operations",
        -32 => "unexpected null pointer",
        -33 => "invalid key blob",
        -38 => "invalid argument",
        -39 => "unsupported tag",
        -40 => "invalid tag",
        -41 => "memory allocation failed",
        -45 => "secure hardware access denied",
        -49 => "secure hardware communication failed",
        -51 => "missing nonce",
        -52 => "invalid nonce",
        -53 => "missing mac length",
        -57 => "invalid mac length",
        -58 => "missing min mac length",
        -62 => "key requires upgrade",
        -64 => "keymaster not configured",
        -67 => "rollback resistance unavailable",
        -72 => "device locked",
        -100 => "unimplemented",
        -101 => "version mismatch",
        -1000 => "unknown error",
        _ => "a code the interface does not number",
    }
}

/// A system property as a number, as the recovery adopted it from the
/// installed system.
fn prop_number(name: &str) -> Result<i32> {
    let value = skyward_sys::prop(name).with_context(|| format!("the recovery does not know {name}"))?;
    value.parse::<i32>().with_context(|| format!("{name} = {value:?} is not a number"))
}

/// A patch level as the secure world numbers it: the year and month of a
/// "YYYY-MM-DD" patch level as one number, so "2024-08-01" is 202408.
/// The recovery carries no patch level of its own and adopts none, so an
/// absent property is the level zero — which is what the secure world is
/// told, and what makes it renew a key made under a real one.
fn patch_level(name: &str) -> Result<i32> {
    let Some(value) = skyward_sys::prop(name) else {
        return Ok(0);
    };
    let digits: String = value.chars().filter(|c| c.is_ascii_digit()).take(6).collect();
    digits.parse::<i32>().with_context(|| format!("{name} = {value:?} is not a patch level"))
}

/// What the installed system calls its release, as the secure world numbers
/// it: the release "14" is 140000, which is the number the keys carry.
fn os_version() -> Result<i32> {
    let release =
        skyward_sys::prop("ro.build.version.release").context("the recovery does not know ro.build.version.release")?;
    let major: i32 = release
        .split('.')
        .next()
        .unwrap_or("0")
        .parse()
        .with_context(|| format!("{release:?} is not a release"))?;
    Ok(major * 10_000)
}

/// Append a run of bytes as hex, in rows, to `dump`, under `label`.
fn append_hex(dump: &mut String, bytes: &[u8], label: &str) {
    for (i, b) in bytes.iter().enumerate() {
        if i % 16 == 0 {
            dump.push_str(&format!("\n  {label}[{i:03x}]: "));
        }
        dump.push_str(&format!("{b:02x} "));
    }
}

/// The parameters a vector at `offset` inside a characteristics struct
/// holds. The far side lays the vector's elements out as one run, each as
/// long as a key parameter is, with the tag at the start and the value that
/// follows; a byte value travels as a pointer and length where the vector
/// sits.
fn parameter_array(layout: &[u8], offset: usize, dump: &mut String) -> Result<Vec<(i32, TagValue)>> {
    if layout.len() < offset + VECTOR_FRAME {
        bail!("a characteristics struct of {} bytes has no vector at {offset}", layout.len());
    }
    let at = u64::from_le_bytes(layout[offset..offset + 8].try_into().expect("eight bytes"));
    let count = u32::from_le_bytes(layout[offset + 8..offset + 12].try_into().expect("four bytes")) as usize;
    if count == 0 {
        return Ok(Vec::new());
    }
    if at == 0 {
        bail!("the service left out the parameters it counted");
    }
    let stride = KEY_PARAMETER_BYTES;
    let blob_slot = KEY_PARAMETER_BLOB;
    let value_at = KEY_PARAMETER_VALUE;
    let bytes = unsafe { std::slice::from_raw_parts(at as *const u8, count * stride) };
    dump.push_str(&format!("\n  vec@{offset} has {count} parameters of {stride} bytes:"));
    append_hex(dump, bytes, "PARAM");
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let kp = &bytes[i * stride..(i + 1) * stride];
        let tag = i32::from_le_bytes(kp[0..4].try_into().expect("four bytes"));
        let value = match tag as u32 & KIND_MASK {
            KIND_BYTES | KIND_BIGNUM => {
                let blob_at = u64::from_le_bytes(kp[blob_slot..blob_slot + 8].try_into().expect("eight bytes"));
                let blob_size = u32::from_le_bytes(kp[blob_slot + 8..blob_slot + 12].try_into().expect("four bytes")) as usize;
                let blob = if blob_size == 0 {
                    Vec::new()
                } else {
                    unsafe { std::slice::from_raw_parts(blob_at as *const u8, blob_size).to_vec() }
                };
                TagValue::Bytes(blob)
            }
            KIND_ULONG | KIND_DATE => TagValue::Number(i64::from_le_bytes(kp[value_at..value_at + 8].try_into().expect("eight bytes"))),
            _ => TagValue::Number(i32::from_le_bytes(kp[value_at..value_at + 4].try_into().expect("four bytes")) as i64),
        };
        out.push((tag, value));
    }
    Ok(out)
}

/// An empty list of key parameters, which is how update and finish say
/// they add no settings of their own.
fn empty_params(m: &mut Message) {
    // A vector of nothing: a frame that points at nothing.
    m.bytes(&[]);
}

/// Hand over the note the secure world wrote when the user answered their
/// screen lock, flat as this kind lays it out. An empty MAC says there is
/// no note; the struct itself is always present.
fn auth_token(m: &mut Message, note: Option<&crate::token::Token>) {
    let mut layout = vec![0u8; AUTH_TOKEN_BYTES];
    if let Some(note) = note {
        layout[0..8].copy_from_slice(&(note.challenge as u64).to_le_bytes());
        layout[8..16].copy_from_slice(&(note.user as u64).to_le_bytes());
        layout[16..24].copy_from_slice(&(note.authenticator as u64).to_le_bytes());
        layout[24..28].copy_from_slice(&(note.kind as u32).to_le_bytes());
        layout[32..40].copy_from_slice(&(note.when as u64).to_le_bytes());
        // The MAC vector's count sits at 48; its pointer at 40 is filled
        // by point_into when there are bytes.
        layout[48..52].copy_from_slice(&(note.mac.len() as u32).to_le_bytes());
    }
    let parent = m.keep_struct(layout);
    // The MAC vector always gets an object, even when there is no note:
    // the far side reads it either way.
    let mac: &[u8] = note.map(|n| n.mac.as_slice()).unwrap_or(&[]);
    m.point_into(parent, AUTH_TOKEN_MAC as u64, mac);
}

/// The empty verification token that rides along when nothing was verified
/// beyond the operation itself. Both of its vectors get an object, even
/// empty ones: the far side reads them either way.
fn verification_token(m: &mut Message) {
    let layout = vec![0u8; VERIFICATION_TOKEN_BYTES];
    let parent = m.keep_struct(layout);
    m.point_into(parent, VERIFICATION_PARAMETERS as u64, &[]);
    m.point_into(parent, VERIFICATION_MAC as u64, &[]);
}
