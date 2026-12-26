#!/bin/bash
# Installs from a tiny live system onto an image file in QEMU, then starts the result on an old BIOS and
# with Secure Boot on. Only files are written, so this needs no privileges. From the `system` folder:
#   docker build -t noctorium-tv-system-vm tests/vm
#   docker run --rm -v "${PWD}:/src:ro" -v "${PWD}/../parts:/parts:ro" -v C:\nrt\tv-system:/out:ro noctorium-tv-system-vm bash /src/tests/vm/run.sh
# where C:\nrt\tv-system holds the built noctorium-tv-system.
set -e
mkdir -p /work/stick/live /os/opt/test /os/opt/noctorium-tv/0.1.0/bin /os/opt/noctorium/0.1.0/bin
cd /work
install -m755 /out/noctorium-tv-system /os/opt/noctorium-tv/0.1.0/bin/
ln -sfn 0.1.0 /os/opt/noctorium-tv/current; ln -sfn 0.1.0 /os/opt/noctorium/current
install -m755 /src/tests/vm/guest.sh /os/opt/test/; cp /src/tests/vm/connect.json /os/opt/test/
cp /os/etc/machine-id /os/opt/test/machine-id
cp /parts/units/noctorium-tv-system.service /src/tests/vm/guest.service /os/etc/systemd/system/
mkdir -p /os/etc/systemd/system/graphical.target.wants /os/etc/default/grub.d
ln -sf ../noctorium-tv-system.service /os/etc/systemd/system/graphical.target.wants/
ln -sf ../guest.service /os/etc/systemd/system/graphical.target.wants/
echo 'GRUB_CMDLINE_LINUX="console=ttyS0"' > /os/etc/default/grub.d/test.cfg
cp /os/boot/vmlinuz-* stick/live/vmlinuz; cp /os/boot/initrd.img-* stick/live/initrd
mksquashfs /os stick/live/filesystem.squashfs -e boot -comp lz4 -quiet -no-progress
mke2fs -q -t ext4 -d stick stick.img 3G
truncate -s 10G disk.img
[ -w /dev/kvm ] && fast="-enable-kvm -cpu host"
vm() { timeout 900 qemu-system-x86_64 $fast -machine q35,smm=on -smp 3 -m 2048 -nographic -no-reboot -nic user,model=virtio \
    -audiodev none,id=a -device intel-hda -device hda-output,audiodev=a "$@" | stdbuf -oL tr -d '\r'; }
show() { grep -aE 'PASS|FAIL|SOUND|SCREEN|DISKS|INSTALL|TEST FINISHED|"current"|->' "$1" | sed 's/^.*guest.sh\[[0-9]*\]: //'; }

vm -kernel /os/boot/vmlinuz-* -initrd /os/boot/initrd.img-* -append "boot=live console=ttyS0" \
    -drive file=stick.img,format=raw,if=virtio,readonly=off -drive file=disk.img,format=raw,if=virtio > live.log
echo "== live"; show live.log
cp /usr/share/OVMF/OVMF_VARS_4M.ms.fd vars.fd
vm -drive file=disk.img,format=raw,if=virtio,snapshot=on > bios.log &
vm -global driver=cfi.pflash01,property=secure,value=on \
    -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.ms.fd \
    -drive if=pflash,format=raw,unit=1,file=vars.fd \
    -drive file=disk.img,format=raw,if=virtio,snapshot=on > uefi.log &
wait
echo "== BIOS"; show bios.log
echo "== UEFI with Secure Boot"; show uefi.log
if grep -aq FAIL ./*.log || [ "$(grep -al 'TEST FINISHED' ./*.log | wc -l)" != 3 ]; then
    tail -n 40 ./*.log; echo "== FAILED"; exit 1
fi
echo "== ALL PASSED"
