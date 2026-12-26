#!/bin/bash
# Starts a test build (TEST=1) in QEMU, on an old BIOS and with Secure Boot on: Noctorium must come up from the
# stick, install itself on an empty disk, and come up again from there. Pictures of the screen go to $2.
#   ./test.sh <file.iso> <folder for pictures>      needs qemu-system-x86, ovmf, socat, and /dev/kvm to be quick
set -uo pipefail
iso=$(realpath "$1") shots=$(realpath "$2")
[ -w /dev/kvm ] && fast="-enable-kvm -cpu host"

one() {
    local kind=$1 work; work=$(mktemp -d); shift
    truncate -s 12G "$work/disk.img"
    cp /usr/share/OVMF/OVMF_VARS_4M.ms.fd "$work/vars.fd"
    local uefi=()
    [ "$kind" = uefi ] && uefi=(-global driver=cfi.pflash01,property=secure,value=on
        -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.secboot.fd
        -drive if=pflash,format=raw,unit=1,file="$work/vars.fd")
    start() {
        rm -f "$work/serial" "$work/monitor"
        # shellcheck disable=SC2086
        qemu-system-x86_64 ${fast:-} -machine q35,smm=on -smp 2 -m 2048 -display none -vga virtio -nic user,model=virtio \
            -audiodev none,id=a -device intel-hda -device hda-output,audiodev=a "${uefi[@]}" \
            -serial "unix:$work/serial,server=on,wait=off" -monitor "unix:$work/monitor,server=on,wait=off" \
            -drive "file=$work/disk.img,format=raw,if=virtio" "$@" &
        qemu=$!
    }
    ask() { printf '%s; echo "DONE"\n' "$1" | timeout "${2:-20}" socat -t "${2:-20}" - "unix:$work/serial" 2>/dev/null | sed '/^DONE/q' | grep -v '^DONE'; }
    api='curl -s -m 60 -H "X-Noctorium-Key: $(cat /run/noctorium-tv/key)" http://127.0.0.1:7301'
    shot() { echo "screendump $work/s.ppm" | socat - "unix:$work/monitor" > /dev/null; sleep 2; convert "$work/s.ppm" "$shots/$kind-$1.png"; }
    up() {
        for _ in $(seq 90); do
            # WebKit is running, and Noctorium answers.
            [ "$(ask 'pgrep -f WPEWebProcess >/dev/null && curl -s -o /dev/null -w "%{http_code}" http://127.0.0.1:7300/tv.html')" = 200 ] && { sleep 15; return 0; }
            sleep 2
        done
        ask 'systemctl --no-pager status "noctorium-tv-*"; journalctl -b --no-pager | tail -60'
        return 1
    }
    fail() { echo "FAIL $kind: $1"; kill $qemu 2>/dev/null; return 1; }

    start -cdrom "$iso"
    up || { shot stick; fail "did not start from the stick"; return 1; }
    shot stick
    # Every TCP port that waits for somebody, as the kernel writes it; 0100007F is this machine only.
    ask "awk '\$4 == \"0A\" { print \$2 }' /proc/net/tcp /proc/net/tcp6" > "$work/open"
    grep -q ':1C85' "$work/open" || { fail "could not look at the ports"; return 1; }
    grep -vE '^(0100007F|0000000000000000FFFF00000100007F|00000000000000000000000001000000):|^\s*$' "$work/open" && { fail "a TCP port is open"; return 1; }
    local print; print=$(ask "$api/disks" | sed -n 's/.*"fingerprint":"\([0-9a-f]*\)".*/\1/p')
    ask "$api/install -d '{\"disk\":\"/dev/vda\",\"fingerprint\":\"$print\",\"language\":\"ru\",\"timezone\":\"Europe/Moscow\"}'"
    for _ in $(seq 150); do state=$(ask "$api/install"); [[ $state == *working* ]] || break; sleep 3; done
    [[ $state == *'"done"'* ]] || { fail "install: $state"; return 1; }
    ask 'systemctl poweroff' 5; wait $qemu

    start
    up || { shot disk; fail "did not start from the disk"; return 1; }
    shot disk
    [[ $(ask "$api/status") == *'"language":"ru","live":false'* ]] || { fail "$(ask "$api/status")"; return 1; }
    [ "$(ask 'systemctl --failed --no-legend | wc -l')" = 0 ] || { ask 'systemctl --failed --no-pager'; fail "something failed"; return 1; }
    ask 'systemd-analyze; free -m | head -2'
    kill $qemu; wait $qemu 2>/dev/null
    rm -rf "$work"
    echo "PASS $kind"
}
one bios & a=$!
one uefi & b=$!
wait $a; x=$?; wait $b; y=$?
exit $((x + y))
