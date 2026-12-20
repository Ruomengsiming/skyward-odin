//! Keeping this recovery in the recovery partitions an install writes
//! over: this recovery as its partition holds it, what each slot's
//! partition held before the install, and which slots get it back after.

use crate::image;
use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use skyward_vab::Slot;
use std::fs::File;
use std::io::{Cursor, Read};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};

/// What a slot's recovery (or boot, on recovery-as-boot) holds: a digest
/// of all of it, and whether that is Skyward, any build of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub digest: [u8; 32],
    pub skyward: bool,
}

/// This recovery, held from the current slot's recovery partition before
/// an install, and what each slot's partition held then, slot A first.
pub struct Kept {
    dir: PathBuf,
    image: Vec<u8>,
    own: [u8; 32],
    before: [Held; 2],
}

impl Kept {
    /// Hold this recovery from the recovery partitions among the links in
    /// `dir`, before an install; none when the partition of the `current`
    /// slot does not hold Skyward, as when it was started without being
    /// flashed.
    pub fn hold(dir: &Path, current: Slot) -> Result<Option<Kept>> {
        let home = image::recovery_home(dir);
        let (a, image_a) = read(&image::device(dir, home, Slot::A))?;
        let (b, image_b) = read(&image::device(dir, home, Slot::B))?;
        let (held, image) = match current {
            Slot::A => (a, image_a),
            Slot::B => (b, image_b),
        };
        Ok(held.skyward.then(|| Kept { dir: dir.to_path_buf(), image, own: held.digest, before: [a, b] }))
    }

    /// The slots whose recovery partition gets this recovery back, by what
    /// the partitions hold once the install is done; `next` is the slot
    /// that starts next.
    pub fn wanted(&self, next: Slot) -> Result<Vec<Slot>> {
        let home = image::recovery_home(&self.dir);
        let (a, _) = read(&image::device(&self.dir, home, Slot::A))?;
        let (b, _) = read(&image::device(&self.dir, home, Slot::B))?;
        Ok(restore(self.before, [a, b], self.own, next, home))
    }

    /// Write this recovery into the recovery partitions of `slots` and read
    /// each back; `progress` hears the bytes so far, of all.
    pub fn write(&self, slots: &[Slot], progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
        let home = image::recovery_home(&self.dir);
        let devices: Vec<PathBuf> = slots.iter().map(|&slot| image::device(&self.dir, home, slot)).collect();
        // A recovery partition is marked read-only where the system is
        // written, as the phone's own recovery leaves it; the write this
        // recovery has of itself is the one that has it written at all.
        const BLKROSET: u64 = 0x125d;
        for device in &devices {
            use std::os::unix::fs::FileTypeExt;
            let file = File::open(device).with_context(|| format!("open {}", device.display()))?;
            if file.metadata().with_context(|| format!("stat {}", device.display()))?.file_type().is_block_device() {
                let mut writable: libc::c_int = 0;
                if unsafe { libc::ioctl(file.as_raw_fd(), BLKROSET as _, &mut writable) } != 0 {
                    return Err(std::io::Error::last_os_error()).with_context(|| format!("let {} be written", device.display()));
                }
            }
        }
        image::flash(&mut Cursor::new(&self.image), self.image.len() as u64, &devices, progress)
    }
}

/// What the partition at `path` holds, read past any pages cached of it,
/// and all of it.
fn read(path: &Path) -> Result<(Held, Vec<u8>)> {
    let mut file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    image::drop_cache(&file).with_context(|| format!("drop the cached pages of {}", path.display()))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).with_context(|| format!("read {}", path.display()))?;
    let skyward = image::is_skyward(&mut Cursor::new(&bytes)).with_context(|| format!("look into {}", path.display()))?;
    Ok((Held { digest: Sha256::digest(&bytes).into(), skyward }, bytes))
}

/// The slots this recovery goes back into once an install is done, by
/// what each held `before` and `after` it, slot A first.
///
/// With a recovery partition: the slot that starts next gets this build
/// unless it already holds it, and any other the install wrote over with
/// something that is not Skyward.
///
/// Recovery-as-boot (`home == "boot"`): the slot that starts next holds
/// the *system* — never write Skyward over it. The other slot is where
/// recovery lives; put Skyward back there when the install left something
/// that is not Skyward.
pub fn restore(before: [Held; 2], after: [Held; 2], own: [u8; 32], next: Slot, home: &str) -> Vec<Slot> {
    if home == "boot" {
        let recovery_slot = next.other();
        let k = recovery_slot.number() as usize;
        return if after[k].skyward {
            Vec::new()
        } else {
            vec![recovery_slot]
        };
    }
    [Slot::A, Slot::B]
        .into_iter()
        .filter(|&slot| {
            let k = slot.number() as usize;
            match slot == next {
                true => after[k].digest != own,
                false => after[k].digest != before[k].digest && !after[k].skyward,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::samples::recovery;

    const SKYWARD: Held = Held { digest: [1; 32], skyward: true };
    const OWN: [u8; 32] = SKYWARD.digest;
    /// Another build of Skyward.
    const OTHER_BUILD: Held = Held { digest: [4; 32], skyward: true };
    const STOCK: Held = Held { digest: [2; 32], skyward: false };
    const OLD: Held = Held { digest: [3; 32], skyward: false };

    #[test]
    fn the_slot_that_starts_next_gets_this_build() {
        assert_eq!(restore([SKYWARD, OLD], [SKYWARD, STOCK], OWN, Slot::B, "recovery"), [Slot::B], "an update or a package that went to slot B");
        assert_eq!(restore([SKYWARD, OLD], [SKYWARD, OLD], OWN, Slot::B, "recovery"), [Slot::B], "an older recovery there, left alone by the install");
        assert_eq!(restore([SKYWARD, OTHER_BUILD], [SKYWARD, OTHER_BUILD], OWN, Slot::B, "recovery"), [Slot::B], "another build of Skyward there");
        assert!(restore([SKYWARD, SKYWARD], [SKYWARD, SKYWARD], OWN, Slot::A, "recovery").is_empty(), "this recovery is there already");
    }

    #[test]
    fn elsewhere_it_goes_back_only_where_the_install_wrote_something_else() {
        assert!(restore([SKYWARD, OLD], [SKYWARD, OLD], OWN, Slot::A, "recovery").is_empty(), "a package that left recovery alone, such as a root installer");
        assert_eq!(restore([SKYWARD, OLD], [SKYWARD, STOCK], OWN, Slot::A, "recovery"), [Slot::B]);
        assert_eq!(restore([SKYWARD, OLD], [STOCK, STOCK], OWN, Slot::A, "recovery"), [Slot::A, Slot::B]);
        assert!(restore([SKYWARD, OLD], [SKYWARD, OTHER_BUILD], OWN, Slot::A, "recovery").is_empty(), "a package that put another build of Skyward in");
    }

    #[test]
    fn recovery_as_boot_never_writes_over_the_system_slot() {
        // OTA to B: B becomes the system; A still holds Skyward — leave it.
        assert!(restore([SKYWARD, SKYWARD], [SKYWARD, STOCK], OWN, Slot::B, "boot").is_empty());
        // OTA to A: A becomes the system; B still holds Skyward — leave it.
        assert!(restore([SKYWARD, SKYWARD], [STOCK, SKYWARD], OWN, Slot::A, "boot").is_empty());
        // Magisk/system on A (next), Skyward still on B: leave both alone.
        assert!(restore([SKYWARD, SKYWARD], [STOCK, SKYWARD], OWN, Slot::A, "boot").is_empty());
        // Something wrote stock over the recovery home: put Skyward back.
        assert_eq!(restore([SKYWARD, SKYWARD], [STOCK, STOCK], OWN, Slot::A, "boot"), [Slot::B]);
        // System OTA wiped Skyward from the recovery home only.
        assert_eq!(restore([SKYWARD, SKYWARD], [STOCK, SKYWARD], OWN, Slot::B, "boot"), [Slot::A], "recovery home is A, now stock");
        assert_eq!(restore([SKYWARD, SKYWARD], [SKYWARD, STOCK], OWN, Slot::A, "boot"), [Slot::B], "recovery home is B, now stock");
    }

    /// Recovery partitions of `size` bytes holding `a` and `b`.
    fn partitions(a: &[u8], b: &[u8], size: usize) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, image) in [("recovery_a", a), ("recovery_b", b)] {
            let mut bytes = image.to_vec();
            bytes.resize(size, 0);
            std::fs::write(dir.path().join(name), bytes).unwrap();
        }
        dir
    }

    #[test]
    fn this_recovery_goes_back_where_an_install_wrote_over_it() {
        let (skyward, stock) = (recovery(true), recovery(false));
        let size = skyward.len().max(stock.len()) + 4096;
        let dir = partitions(&skyward, &stock, size);
        let kept = Kept::hold(dir.path(), Slot::A).unwrap().expect("slot A's partition holds Skyward");
        assert!(kept.wanted(Slot::A).unwrap().is_empty(), "nothing written over");
        // A package puts the stock recovery in both slots.
        let mut written = stock.clone();
        written.resize(size, 0);
        std::fs::write(dir.path().join("recovery_a"), &written).unwrap();
        assert_eq!(kept.wanted(Slot::A).unwrap(), [Slot::A], "slot B held the stock recovery already");
        let mut told = Vec::new();
        kept.write(&[Slot::A], &mut |done, total| told.push((done, total))).unwrap();
        assert_eq!(told.last(), Some(&(2 * size as u64, 2 * size as u64)), "written and read back");
        let mut whole = skyward.clone();
        whole.resize(size, 0);
        assert_eq!(std::fs::read(dir.path().join("recovery_a")).unwrap(), whole);
        assert!(kept.wanted(Slot::A).unwrap().is_empty());
        assert_eq!(kept.wanted(Slot::B).unwrap(), [Slot::B], "an install that has slot B start next");
    }

    #[test]
    fn nothing_is_kept_when_this_recovery_was_started_without_being_flashed() {
        let dir = partitions(&recovery(false), &recovery(false), 1 << 20);
        assert!(Kept::hold(dir.path(), Slot::B).unwrap().is_none());
        let erased = partitions(&recovery(true), &[], 1 << 20);
        assert!(Kept::hold(erased.path(), Slot::B).unwrap().is_none(), "an erased partition");
        assert!(Kept::hold(erased.path(), Slot::A).unwrap().is_some());
    }
}
