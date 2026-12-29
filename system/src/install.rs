//! Putting Noctorium TV OS from the USB stick onto a whole disk. Everything on that disk is lost, so every
//! check is made again right before the first write.

use crate::cmd::{broke, refused, run, run_with, Fail, Res};
use crate::system::{self, replace, replace_link};
use serde_json::{json, Value};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::{fs, path::Path};

/// Where Debian's live-boot mounts the stick, and the system on it.
const STICK: &str = "/run/live/medium";
const SQUASHFS: &str = "/run/live/medium/live/filesystem.squashfs";
/// Beside the system rather than in it, so that they are on the stick once.
const KERNEL: &str = "/run/live/medium/live/vmlinuz";
const INITRD: &str = "/run/live/medium/live/initrd";
const TARGET: &str = "/run/noctorium-tv-target";
const WIFI: &str = "/etc/NetworkManager/system-connections";
/// Enough for the system, the player twice during an update, and its song cache.
const SMALLEST: u64 = 8_000_000_000;

struct Progress {
    state: &'static str,
    step: &'static str,
    percent: u64,
    error: Option<String>,
}

static PROGRESS: Mutex<Progress> = Mutex::new(Progress { state: "idle", step: "", percent: 0, error: None });

fn step(step: &'static str, percent: u64) {
    let mut progress = PROGRESS.lock().unwrap();
    (progress.step, progress.percent) = (step, percent);
}

pub fn working() -> bool {
    PROGRESS.lock().unwrap().state == "working"
}

pub fn live() -> bool {
    let line = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    line.split_whitespace().any(|word| word == "boot=live") && Path::new(STICK).is_dir()
}

fn only_live() -> Res<()> {
    if live() {
        return Ok(());
    }
    refused("This only works when Noctorium TV OS was started from the USB stick.")
}

/// The disk or disks the running system comes from. Empty means it cannot be told, and then nothing may be
/// erased.
fn stick() -> Vec<String> {
    let Ok(source) = run(&["findmnt", "-nro", "SOURCE", "--mountpoint", STICK], 10) else { return Vec::new() };
    let below = run(&["lsblk", "-nrso", "PATH,TYPE", "--", source.trim()], 10).unwrap_or_default();
    let disks = below.lines().filter_map(|line| line.strip_suffix(" disk").or(line.strip_suffix(" rom")));
    disks.map(str::to_owned).collect()
}

fn block_devices() -> Res<Value> {
    let columns = "PATH,TYPE,TRAN,SIZE,RO,VENDOR,MODEL,SERIAL,WWN,DISK-SEQ,PTUUID,PARTUUID,PARTTYPENAME,UUID,FSTYPE,LABEL,MOUNTPOINTS";
    let text = run(&["lsblk", "-J", "-b", "-o", columns], 20)?;
    serde_json::from_str(&text).or_else(|_| broke("The disks could not be read."))
}

fn whole_disks(tree: &Value) -> impl Iterator<Item = &Value> {
    let size = |disk: &Value| disk["size"].as_u64().unwrap_or(0);
    tree["blockdevices"]
        .as_array()
        .into_iter()
        .flatten()
        // Below a gigabyte are empty card readers and the boot areas of soldered storage.
        .filter(move |disk| disk["type"] == "disk" && size(disk) >= 1_000_000_000)
}

fn parts(disk: &Value) -> impl Iterator<Item = &Value> {
    disk["children"].as_array().into_iter().flatten()
}

fn mounted(device: &Value) -> bool {
    let here = device["mountpoints"].as_array().is_some_and(|points| points.iter().any(|p| !p.is_null()));
    here || parts(device).any(mounted)
}

/// Changes when the disk is another one, was plugged in again, or was partitioned or formatted since.
fn fingerprint(disk: &Value) -> String {
    fn plain(mut device: Value) -> Value {
        device["mountpoints"].take();
        for child in device["children"].as_array_mut().into_iter().flatten() {
            *child = plain(child.take());
        }
        device
    }
    let mut hasher = DefaultHasher::new();
    plain(disk.clone()).to_string().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// What is on the disk now, for the person about to erase it: "Windows (ntfs), Photos (exfat)". Nothing for an empty one,
/// which the page has its own word for.
fn contents(disk: &Value) -> String {
    let text = |device: &Value, name: &str| device[name].as_str().unwrap_or("").trim().to_owned();
    let describe = |device: &Value| match (text(device, "label"), text(device, "fstype")) {
        (_, kind) if kind == "BitLocker" => "Windows (BitLocker)".into(),
        (label, kind) if !label.is_empty() => format!("{label} ({kind})"),
        (_, kind) if !kind.is_empty() => kind,
        _ => text(device, "parttypename"),
    };
    let mut found: Vec<String> = Vec::new();
    for device in std::iter::once(disk).chain(parts(disk)) {
        let what = describe(device);
        if !what.is_empty() && !found.contains(&what) {
            found.push(what);
        }
    }
    found.join(", ")
}

fn name(disk: &Value) -> String {
    // A maker without a name gives its number, such as 0x1af4.
    let words = ["vendor", "model"].map(|key| disk[key].as_str().unwrap_or("").trim());
    match words.map(|word| if word.starts_with("0x") { "" } else { word }).join(" ").trim() {
        "" => "Disk".into(),
        name => name.to_owned(),
    }
}

/// What kind of disk it is, for the page's own word: "usb", "card" (an SD card) or "inside".
fn kind(disk: &Value) -> &'static str {
    let path = disk["path"].as_str().unwrap_or("");
    let card = path.strip_prefix("/dev/").filter(|name| name.starts_with("mmcblk")).is_some_and(|name| {
        // Storage soldered onto the board has the same name, and says MMC.
        fs::read_to_string(format!("/sys/block/{name}/device/type")).is_ok_and(|kind| kind.trim() == "SD")
    });
    match disk["tran"].as_str() {
        _ if card => "card",
        Some("usb") => "usb",
        _ => "inside",
    }
}

pub fn disks() -> Res<Value> {
    only_live()?;
    let (tree, stick) = (block_devices()?, stick());
    if stick.is_empty() {
        return broke("Could not tell which disk is the USB stick, so none can be offered.");
    }
    let list: Vec<Value> = whole_disks(&tree)
        .filter(|disk| disk["ro"] != true && !stick.iter().any(|s| disk["path"] == s.as_str()))
        .map(|disk| {
            json!({ "path": disk["path"], "kind": kind(disk), "name": name(disk), "size": disk["size"],
                    "contents": contents(disk), "fingerprint": fingerprint(disk) })
        })
        .collect();
    Ok(json!({ "disks": list }))
}

/// The path of the disk if it may be erased. It is taken from what the system lists, never from the request.
fn check(tree: &Value, stick: &[String], disk: &str, wanted: &str) -> Res<String> {
    if stick.is_empty() {
        return refused("Could not tell which disk is the USB stick, so nothing was erased.");
    }
    if stick.iter().any(|s| s == disk) {
        return refused("This is the USB stick Noctorium TV OS runs from.");
    }
    let Some(found) = whole_disks(tree).find(|d| d["path"] == disk) else {
        return refused("This disk is not there any more.");
    };
    if fingerprint(found) != wanted {
        return refused("This disk has changed. Choose it again.");
    }
    if mounted(found) {
        return refused("This disk is in use.");
    }
    if found["ro"] == true {
        return refused("This disk cannot be written to.");
    }
    if found["size"].as_u64().unwrap_or(0) < SMALLEST {
        return refused("This disk is too small. Noctorium TV OS needs 8 GB.");
    }
    Ok(disk.to_owned())
}

/// Everything the later steps need, asked for while the disk is still whole.
fn check_stick_is_complete() -> Res<()> {
    let needed = [
        SQUASHFS,
        KERNEL,
        INITRD,
        "/usr/lib/grub/i386-pc/modinfo.sh",
        "/usr/lib/grub/x86_64-efi/modinfo.sh",
        "/usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed",
        "/usr/lib/shim/shimx64.efi.signed",
        "/usr/sbin/grub-install",
        "/usr/sbin/update-grub",
        "/usr/sbin/sfdisk",
        "/usr/sbin/mkfs.vfat",
        "/usr/sbin/mkfs.ext4",
        "/usr/bin/unsquashfs",
    ];
    match needed.iter().find(|file| !Path::new(file).exists()) {
        Some(file) => broke(&format!("The USB stick is not complete: {file} is missing.")),
        None => Ok(()),
    }
}

pub fn status() -> Res<Value> {
    only_live()?;
    let progress = PROGRESS.lock().unwrap();
    let mut value = json!({ "state": progress.state, "step": progress.step, "percent": progress.percent });
    if let Some(error) = &progress.error {
        value["error"] = json!(error);
    }
    Ok(value)
}

pub fn start(disk: &str, wanted: &str, language: &str, timezone: &str) -> Res<Value> {
    only_live()?;
    system::check_place(language, timezone)?;
    {
        let mut progress = PROGRESS.lock().unwrap();
        if progress.state == "working" {
            return refused("Noctorium TV OS is already being installed.");
        }
        *progress = Progress { state: "working", step: "disk", percent: 0, error: None };
    }
    let checked = check_stick_is_complete().and_then(|_| {
        let tree = block_devices()?;
        let disk = check(&tree, &stick(), disk, wanted)?;
        let stays = whole_disks(&tree).any(|d| d["path"] == disk.as_str() && kind(d) == "inside");
        Ok((disk, stays))
    });
    let (disk, stays) = match checked {
        Ok(checked) => checked,
        Err(fail) => {
            PROGRESS.lock().unwrap().state = "idle";
            return Err(fail);
        }
    };
    let (language, timezone) = (language.to_owned(), timezone.to_owned());
    std::thread::spawn(move || {
        let mut result = install(&disk, stays, &language, &timezone);
        // Not being able to let go of the disk after a good install would leave it half written.
        if let Err(fail) = run(&["umount", "-R", TARGET], 600) {
            let _ = run(&["umount", "-R", "-l", TARGET], 60);
            result = result.and(Err(fail));
        }
        let mut progress = PROGRESS.lock().unwrap();
        match result {
            Ok(()) => (progress.state, progress.percent) = ("done", 100),
            Err(Fail(_, message)) => (progress.state, progress.error) = ("failed", Some(message)),
        }
    });
    status()
}

/// A small area for GRUB on old computers, the EFI partition for new ones, and the rest for the system.
fn partition(disk: &str) -> Res<()> {
    let table = "label: gpt\n\
        size=1MiB, type=21686148-6449-6E6F-744E-656564454649\n\
        size=512MiB, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B\n\
        type=0FC63DAF-8483-4772-8E79-3D69D8477DE4\n";
    run_with(&["sfdisk", "--quiet", "--lock", "--wipe", "always", "--wipe-partitions", "always", disk], table, 60)
        .map(drop)
}

/// `/dev/sda` has `/dev/sda3`, but `/dev/nvme0n1` has `/dev/nvme0n1p3`.
fn part(disk: &str, number: u8) -> String {
    let between = if disk.ends_with(|c: char| c.is_ascii_digit()) { "p" } else { "" };
    format!("{disk}{between}{number}")
}

/// [stays]: the disk is part of this computer. A stick or a card is carried to others.
fn install(disk: &str, stays: bool, language: &str, timezone: &str) -> Res<()> {
    let (efi, root) = (part(disk, 2), part(disk, 3));
    partition(disk)?;
    run(&["udevadm", "settle"], 60)?;
    run(&["mkfs.vfat", "-F", "32", "-n", "NOCTORIUM", &efi], 60)?;
    run(&["mkfs.ext4", "-q", "-F", "-L", "noctorium-tv", &root], 600)?;
    // GRUB writes the partition's own id into its menu only once udev has linked it.
    run(&["udevadm", "settle"], 60)?;
    fs::create_dir_all(TARGET)?;
    run(&["mount", &root, TARGET], 30)?;

    step("copy", 5);
    copy()?;
    let within = |path: &str| format!("{TARGET}{path}");
    let release = fs::read_to_string("/proc/sys/kernel/osrelease")?;
    fs::copy(KERNEL, within(&format!("/boot/vmlinuz-{}", release.trim())))?;
    fs::copy(INITRD, within(&format!("/boot/initrd.img-{}", release.trim())))?;

    step("settings", 85);
    for folder in ["/boot/efi", "/dev", "/proc", "/sys"] {
        fs::create_dir_all(within(folder))?;
    }
    run(&["mount", &efi, &within("/boot/efi")], 30)?;
    let uuid = |device: &str| run(&["blkid", "-p", "-s", "UUID", "-o", "value", device], 20);
    let (efi_id, root_id) = (uuid(&efi)?, uuid(&root)?);
    let (efi_id, root_id) = (efi_id.trim(), root_id.trim());
    let fstab = format!("UUID={root_id} / ext4 noatime,errors=remount-ro 0 1\nUUID={efi_id} /boot/efi vfat umask=0077 0 1\n");
    replace(&within("/etc/fstab"), &fstab, 0o644)?;
    let machine = fs::read_to_string("/proc/sys/kernel/random/uuid")?.replace('-', "");
    replace(&within("/etc/machine-id"), &machine, 0o444)?;
    fs::create_dir_all(within("/var/lib/dbus"))?;
    replace_link(&within("/var/lib/dbus/machine-id"), "/etc/machine-id")?;
    system::set_language(TARGET, language)?;
    system::set_timezone(TARGET, timezone)?;
    copy_wifi(WIFI, &within(WIFI))?;

    step("boot", 90);
    if !Path::new(&within("/etc/default/grub")).exists() {
        replace(&within("/etc/default/grub"), "GRUB_TIMEOUT=0\nGRUB_CMDLINE_LINUX_DEFAULT=\"quiet noresume\"\n", 0o644)?;
    }
    for folder in ["/dev", "/proc", "/sys"] {
        run(&["mount", "--rbind", "--make-rslave", folder, &within(folder)], 30)?;
    }
    let grub = |args: &[&str]| run(&[&["chroot", TARGET, "grub-install"], args].concat(), 300);
    grub(&["--target=i386-pc", disk])?;
    // Signed by Debian and also at the path every firmware tries, so it starts with Secure Boot on and
    // without an entry in the firmware, which some firmwares refuse to store. The signed GRUB looks for its
    // menu in the folder called debian and nowhere else.
    let uefi = [
        "--target=x86_64-efi",
        "--efi-directory=/boot/efi",
        "--bootloader-id=debian",
        "--uefi-secure-boot",
        "--force-extra-removable",
    ];
    // For a stick or a card there is none to store: this computer would look for it long after it is gone.
    let entry = stays && Path::new("/sys/firmware/efi").exists() && grub(&uefi).is_ok();
    if !entry {
        grub(&[&uefi[..], &["--no-nvram"]].concat())?;
    }
    run(&["chroot", TARGET, "update-grub"], 300)?;
    if !fs::read_to_string(within("/boot/grub/grub.cfg"))?.contains(&format!("root=UUID={root_id}")) {
        return broke("The start menu could not be written.");
    }
    step("boot", 98);
    run(&["sync", "-f", TARGET], 600).map(drop)
}

/// Unpacks the system, moving the progress from 5 to 85 percent.
fn copy() -> Res<()> {
    let mut child = Command::new("unsquashfs")
        .args(["-f", "-percentage", "-d", TARGET, SQUASHFS])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut number = 0;
    for byte in std::io::BufReader::new(child.stdout.take().unwrap()).bytes() {
        match byte? {
            digit @ b'0'..=b'9' => number = (number * 10 + u64::from(digit - b'0')).min(1000),
            end => {
                if end == b'\n' && (1..=100).contains(&number) {
                    step("copy", 5 + number * 80 / 100);
                }
                number = 0;
            }
        }
    }
    if child.wait()?.success() { Ok(()) } else { broke("Copying to the disk did not work.") }
}

fn copy_wifi(from: &str, to: &str) -> Res<()> {
    fs::create_dir_all(to)?;
    for file in fs::read_dir(from).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name.ends_with(".nmconnection") {
            replace(&format!("{to}/{name}"), &fs::read_to_string(file.path())?, 0o600)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tree() -> Value {
        json!({ "blockdevices": [
            { "path": "/dev/sda", "type": "disk", "size": 500_000_000_000u64, "ro": false, "vendor": "ATA ", "model": "Big", "serial": "1",
              "mountpoints": [null], "children": [
                { "path": "/dev/sda1", "type": "part", "size": 100, "parttypename": "Microsoft reserved", "mountpoints": [null] },
                { "path": "/dev/sda2", "type": "part", "size": 200, "fstype": "ntfs", "label": "Windows", "mountpoints": [null] }] },
            { "path": "/dev/sdb", "type": "disk", "size": 16_000_000_000u64, "ro": false, "mountpoints": [null], "children": [
                { "path": "/dev/sdb1", "type": "part", "size": 1, "mountpoints": ["/run/live/medium"] }] },
            { "path": "/dev/sdc", "type": "disk", "size": 4_000_000_000u64, "ro": false, "mountpoints": [null] },
            { "path": "/dev/sdd", "type": "disk", "size": 64_000_000_000u64, "ro": false, "mountpoints": [null], "children": [
                { "path": "/dev/sdd1", "type": "part", "size": 1, "mountpoints": [null], "children": [
                    { "path": "/dev/dm-0", "type": "lvm", "mountpoints": ["[SWAP]"] }] }] },
            { "path": "/dev/sde", "type": "disk", "size": 64_000_000_000u64, "ro": true, "mountpoints": [null] },
            { "path": "/dev/loop0", "type": "loop", "size": 64_000_000_000u64, "ro": false, "mountpoints": [null] }
        ] })
    }

    fn print(tree: &Value, path: &str) -> String {
        let all = tree["blockdevices"].as_array().unwrap();
        fingerprint(all.iter().find(|d| d["path"] == path).unwrap())
    }

    #[test]
    fn erases_only_a_disk_it_may() {
        let tree = tree();
        let stick = ["/dev/sdb".to_owned()];
        let try_it = |path: &str| check(&tree, &stick, path, &print(&tree, path));
        let why = |path: &str| try_it(path).unwrap_err().1;
        assert_eq!(try_it("/dev/sda").unwrap(), "/dev/sda");
        assert!(why("/dev/sdb").contains("USB stick"));
        assert!(why("/dev/sdc").contains("too small"));
        assert!(why("/dev/sdd").contains("in use"));
        assert!(why("/dev/sde").contains("written"));
        assert!(why("/dev/loop0").contains("not there"));
        assert!(check(&tree, &[], "/dev/sda", &print(&tree, "/dev/sda")).is_err());
        assert!(check(&tree, &stick, "/dev/sda1", "").is_err());
        assert!(check(&tree, &stick, "--help", "").is_err());
    }

    #[test]
    fn refuses_a_changed_disk() {
        let before = tree();
        let print = print(&before, "/dev/sda");
        let stick = ["/dev/sdb".to_owned()];
        for (at, value) in [("/serial", json!("2")), ("/children/1/label", json!("Photos")), ("/size", json!(9_000_000_000u64))] {
            let mut after = before.clone();
            *after["blockdevices"][0].pointer_mut(at).unwrap() = value;
            assert!(check(&after, &stick, "/dev/sda", &print).unwrap_err().1.contains("changed"), "{at}");
        }
    }

    #[test]
    fn describes_disks() {
        let tree = tree();
        assert_eq!(contents(&tree["blockdevices"][0]), "Microsoft reserved, Windows (ntfs)");
        assert_eq!(contents(&tree["blockdevices"][2]), "");
        assert_eq!(name(&tree["blockdevices"][0]), "ATA Big");
        assert_eq!(name(&tree["blockdevices"][2]), "Disk");
        assert_eq!(kind(&tree["blockdevices"][0]), "inside");
        assert_eq!(kind(&json!({ "path": "/dev/sdb", "tran": "usb" })), "usb");
        assert_eq!(kind(&json!({ "path": "/dev/mmcblk77", "tran": "mmc" })), "inside");
        assert_eq!((part("/dev/sda", 3), part("/dev/nvme0n1", 3)), ("/dev/sda3".into(), "/dev/nvme0n1p3".into()));
    }

    /// On an image file, never a disk.
    #[test]
    fn partitions_a_disk_image() {
        let image = std::env::temp_dir().join("noctorium-disk.img");
        fs::File::create(&image).unwrap().set_len(8_000_000_000).unwrap();
        let path = image.to_str().unwrap();
        partition(path).unwrap();
        let table: Value = serde_json::from_str(&run(&["sfdisk", "--json", path], 10).unwrap()).unwrap();
        let table = &table["partitiontable"];
        let parts = table["partitions"].as_array().unwrap();
        let size = |n: usize| parts[n]["size"].as_u64().unwrap() * 512;
        assert_eq!((table["label"].as_str(), parts.len()), (Some("gpt"), 3));
        assert_eq!(parts[0]["type"], "21686148-6449-6E6F-744E-656564454649");
        assert_eq!(parts[1]["type"], "C12A7328-F81F-11D2-BA4B-00A0C93EC93B");
        assert_eq!((size(0), size(1)), (1 << 20, 512 << 20));
        assert!(size(2) > 7_400_000_000);
        fs::remove_file(image).unwrap();
    }

    #[test]
    fn copies_wifi_for_root_only() {
        let base = std::env::temp_dir().join("noctorium-wifi");
        let (from, to) = (base.join("from"), base.join("to"));
        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("home.nmconnection"), "psk=x").unwrap();
        fs::write(from.join("notes.txt"), "").unwrap();
        copy_wifi(from.to_str().unwrap(), to.to_str().unwrap()).unwrap();
        assert_eq!(fs::read_dir(&to).unwrap().count(), 1);
        let copied = fs::metadata(to.join("home.nmconnection")).unwrap();
        assert_eq!(copied.permissions().mode() & 0o777, 0o600);
        fs::remove_dir_all(base).unwrap();
    }
}
