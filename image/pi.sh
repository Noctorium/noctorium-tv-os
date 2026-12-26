#!/bin/bash
# /in/os.tar (the system) -> /out/$NAME.img.xz, for a microSD card. No loop devices, so it needs no privileges.
set -euo pipefail
mkdir -p /work/os && cd /work
tar -xf /in/os.tar -C os --exclude='dev/*' --exclude=.dockerenv
echo noctorium-tv > os/etc/hostname
printf '127.0.0.1 localhost noctorium-tv\n::1 localhost\n' > os/etc/hosts
rm -f os/etc/resolv.conf && touch os/etc/resolv.conf
: > os/etc/machine-id
if [ -n "${TEST:-}" ]; then bash /test-shell.sh os; fi
for file in config.txt cmdline.txt kernel8.img kernel_2712.img initramfs8 initramfs_2712 bcm2711-rpi-4-b.dtb bcm2712-rpi-5-b.dtb start4.elf; do
    [ -s "os/boot/firmware/$file" ] || { echo "boot/firmware/$file is missing"; ls os/boot/firmware; exit 1; }
done

truncate -s 512M boot.img
mkfs.vfat -F 32 -n NOCTORIUM boot.img > /dev/null
mcopy -s -i boot.img os/boot/firmware/* ::
rm -rf os/boot/firmware/*
size=$(( $(du -sm os | cut -f1) * 115 / 100 + 200 ))
truncate -s "${size}M" root.img
mke2fs -q -t ext4 -L noctorium-tv -d os root.img

truncate -s "$(( size + 520 ))M" disk.img
printf 'label: dos\nstart=4MiB, size=512MiB, type=c, bootable\nstart=516MiB, type=83\n' | sfdisk -q disk.img
dd if=boot.img of=disk.img bs=1M seek=4 conv=notrunc,sparse status=none
dd if=root.img of=disk.img bs=1M seek=516 conv=notrunc,sparse status=none
xz -T0 -"${LEVEL:-6}" -c disk.img > "/out/$NAME.img.xz"
ls -l /out
