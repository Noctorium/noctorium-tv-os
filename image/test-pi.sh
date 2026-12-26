#!/bin/bash
# Starts a test build (TEST=1) on a Raspberry Pi 4 that QEMU pretends to be. That one has no graphics, USB or network,
# so this shows that the card starts, grows, and runs Noctorium and the helper, and nothing about the screen.
#   docker run --rm -v <folder with test.img.xz>:/in:ro -v ./test-pi.sh:/test.sh:ro -v ./ask.py:/ask.py:ro debian:trixie-slim bash /test.sh
set -uo pipefail
apt-get update -q > /dev/null && apt-get install -yq --no-install-recommends qemu-system-arm mtools xz-utils socat python3-minimal device-tree-compiler > /dev/null 2>&1
mkdir -p /work && cd /work
xz -dc /in/test.img.xz > card.img
truncate -s 8G card.img
for file in kernel8.img initramfs8 bcm2711-rpi-4-b.dtb cmdline.txt; do mcopy -i card.img@@4M "::$file" .; done
# Else Bluetooth has the serial port.
fdtput -t s bcm2711-rpi-4-b.dtb /soc/serial@7e201000/bluetooth status disabled
qemu-system-aarch64 -M raspi4b -kernel kernel8.img -initrd initramfs8 -dtb bcm2711-rpi-4-b.dtb \
    -append "$(sed 's/quiet splash loglevel=3//' cmdline.txt) console=ttyAMA1,115200" \
    -drive file=card.img,format=raw,if=sd -display none -monitor none \
    -serial unix:serial,server=on,wait=off &
qemu=$!
sleep 5
socat -u unix:serial - > boot.log & log=$!
for _ in $(seq 120); do grep -aq 'TEST SHELL' boot.log && break; sleep 5; done
kill $log
tr -d '\r' < boot.log | tail -n 25
grep -aq 'TEST SHELL' boot.log || { echo "FAIL: it did not start"; kill $qemu; exit 1; }
ask() { python3 /ask.py serial "$1" 60; }
failed=1
for _ in $(seq 20); do
    # The page itself, and the helper, which answers 401 to somebody without its key.
    state=$(ask 'for at in 7300/tv.html 7301/status; do curl -s -o /dev/null -w "%{http_code} " http://127.0.0.1:$at; done')
    if [ "$state" = '200 401 ' ]; then failed=0; break; fi
    sleep 10
done
echo "page and helper: $state"
ask 'df -h / | tail -1; uname -r; systemctl --failed --no-legend --no-pager; free -m | head -2'
size=$(ask 'df -m --output=size / | tail -1' | tr -dc 0-9)
[ "${size:-0}" -gt 6000 ] || { echo "FAIL: the card did not grow (${size:-?} MB)"; failed=1; }
[ $failed = 0 ] && echo "PASS" || { ask 'journalctl -b --no-pager | tail -80'; echo FAIL; }
kill $qemu
exit $failed
