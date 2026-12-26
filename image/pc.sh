#!/bin/bash
# /in/os.tar (the system) -> /out/$NAME.iso, which starts from a USB stick or a disc, on new and old computers.
set -euo pipefail
mkdir -p /work/os /work/iso/live /work/iso/boot/grub/i386-pc /work/iso/EFI/debian
cd /work
tar -xf /in/os.tar -C os --exclude='dev/*' --exclude=.dockerenv
# Docker keeps these for itself while it builds.
echo noctorium-tv > os/etc/hostname
printf '127.0.0.1 localhost noctorium-tv\n::1 localhost\n' > os/etc/hosts
rm -f os/etc/resolv.conf && touch os/etc/resolv.conf
# Empty: each start from the stick makes a new one, and nothing takes it for a first start of a normal Debian.
: > os/etc/machine-id
if [ -n "${TEST:-}" ]; then bash /test-shell.sh os; fi
# Only here, not in the squashfs too. The installer takes them from here.
mv os/boot/vmlinuz-* iso/live/vmlinuz
mv os/boot/initrd.img-* iso/live/initrd
mksquashfs os iso/live/filesystem.squashfs -comp zstd -Xcompression-level "${LEVEL:-19}" -quiet -no-progress

cat > iso/boot/grub/grub.cfg <<'E'
set timeout=0
insmod all_video
menuentry "Noctorium TV OS" {
    search --no-floppy --set=root --file /live/filesystem.squashfs
    linux /live/vmlinuz boot=live quiet splash loglevel=3 noresume vt.global_cursor_default=0
    initrd /live/initrd
}
E
# Where Debian's signed GRUB looks, whichever way the file was put on the stick.
cp iso/boot/grub/grub.cfg iso/EFI/debian/grub.cfg
grub-mkimage -O i386-pc -o core.img -p /boot/grub biosdisk iso9660 part_msdos part_gpt fat search search_fs_file normal linux all_video configfile
cat /usr/lib/grub/i386-pc/cdboot.img core.img > iso/boot/grub/bios.img
cp /usr/lib/grub/i386-pc/*.mod /usr/lib/grub/i386-pc/*.lst iso/boot/grub/i386-pc/
truncate -s 8M efi.img
mkfs.vfat -n NOCTORIUM efi.img > /dev/null
mmd -i efi.img ::EFI ::EFI/BOOT ::EFI/debian
mcopy -i efi.img /usr/lib/shim/shimx64.efi.signed ::EFI/BOOT/BOOTX64.EFI
mcopy -i efi.img /usr/lib/shim/mmx64.efi.signed ::EFI/BOOT/mmx64.efi
mcopy -i efi.img /usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed ::EFI/BOOT/grubx64.efi
mcopy -i efi.img iso/EFI/debian/grub.cfg ::EFI/debian/grub.cfg
mkdir -p iso/EFI/BOOT && mcopy -i efi.img '::EFI/BOOT/*' iso/EFI/BOOT/
xorriso -as mkisofs -quiet -r -V NOCTORIUM_TV -o "/out/$NAME.iso" -iso-level 3 \
    --grub2-mbr /usr/lib/grub/i386-pc/boot_hybrid.img -partition_offset 16 --mbr-force-bootable \
    -append_partition 2 0xef efi.img -appended_part_as_gpt \
    -c boot/boot.cat -b boot/grub/bios.img -no-emul-boot -boot-load-size 4 -boot-info-table --grub2-boot-info \
    -eltorito-alt-boot -e '--interval:appended_partition_2:::' -no-emul-boot iso
ls -l /out iso/live
