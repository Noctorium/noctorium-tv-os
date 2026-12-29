#!/bin/bash
# Starts a test build (TEST=1) in QEMU, on an old BIOS and with Secure Boot on: Noctorium must come up from the
# stick, install itself on an empty disk or on another USB stick, and come up again from there -- from the USB stick on
# two PCs that have never seen it. Signing in on the TV and the firewall are tried on the way. Pictures of the screen
# go to $2.
#   ./test.sh <file.iso> <folder for pictures>      needs qemu-system-x86, ovmf, socat, and /dev/kvm to be quick
set -uo pipefail
here=$(dirname "$(realpath "$0")") iso=$(realpath "$1") shots=$(realpath "$2")
[ -w /dev/kvm ] && fast="-enable-kvm -cpu host"

one() {
    local kind=$1 onto=$2 port=$3 work; work=$(mktemp -d)
    local name=$kind-$onto uefi=() target
    truncate -s 12G "$work/disk.img"
    if [ "$onto" = usb ]; then
        target=(-device qemu-xhci -drive "if=none,id=usb,file=$work/disk.img,format=raw" -device usb-storage,drive=usb,removable=on)
    else
        target=(-drive "file=$work/disk.img,format=raw,if=virtio")
    fi
    # A PC as it comes from the shop: with nothing kept from an earlier start.
    new() {
        uefi=()
        [ "$1" = uefi ] || return 0
        cp /usr/share/OVMF/OVMF_VARS_4M.ms.fd "$work/vars.fd"
        uefi=(-global driver=cfi.pflash01,property=secure,value=on
            -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.secboot.fd
            -drive if=pflash,format=raw,unit=1,file="$work/vars.fd")
    }
    start() {
        rm -f "$work/serial" "$work/monitor"
        # shellcheck disable=SC2086
        qemu-system-x86_64 ${fast:-} -machine q35,smm=on -smp 2 -m 2048 -display none -vga virtio \
            -nic "user,model=virtio,hostfwd=tcp:127.0.0.1:$port-:7302" \
            -audiodev none,id=a -device intel-hda -device hda-output,audiodev=a "${uefi[@]}" \
            -serial "unix:$work/serial,server=on,wait=off" -monitor "unix:$work/monitor,server=on,wait=off" \
            "${target[@]}" "$@" &
        qemu=$!
    }
    ask() { python3 "$here/ask.py" "$work/serial" "$1" "${2:-20}"; }
    api='curl -s -m 60 -H "X-Noctorium-Key: $(cat /run/noctorium-tv/key)" http://127.0.0.1:7301'
    shot() { echo "screendump $work/s.ppm" | socat - "unix:$work/monitor" > /dev/null; sleep 2; convert "$work/s.ppm" "$shots/$name-$1.png"; }
    up() {
        for _ in $(seq 90); do
            # WebKit is running, and Noctorium answers.
            [ "$(ask 'pgrep -f WPEWebProcess >/dev/null && curl -s -o /dev/null -w "%{http_code}" http://127.0.0.1:7300/tv.html')" = 200 ] && { sleep 15; return 0; }
            sleep 2
        done
        ask 'systemctl --no-pager status "noctorium-tv-*"; journalctl -b --no-pager | tail -60'
        return 1
    }
    fail() { echo "FAIL $name: $1"; kill $qemu 2>/dev/null; return 1; }
    # How many the firewall turned away after somebody on the network tried the phone's port.
    knock() { timeout 4 bash -c "exec 3<>/dev/tcp/127.0.0.1/$port; head -c1 <&3" 2>/dev/null; ask "$api/firewall" | sed -n 's/.*"blocked":\([0-9]*\).*/\1/p'; }

    new "$kind"
    start -cdrom "$iso"
    up || { shot stick; fail "did not start from the stick"; return 1; }
    shot stick
    # Every TCP port that waits for somebody, as the kernel writes it; 0100007F is this machine only.
    ask "awk '\$4 == \"0A\" { print \$2 }' /proc/net/tcp /proc/net/tcp6" > "$work/open"
    grep -q ':1C85' "$work/open" || { fail "could not look at the ports"; return 1; }
    grep -vE '^(0100007F|0000000000000000FFFF00000100007F|00000000000000000000000001000000):|^\s*$' "$work/open" && { fail "a TCP port is open"; return 1; }
    local disks print path as=inside; [ "$onto" = usb ] && as=usb
    disks=$(ask "$api/disks")
    [[ $disks == *"\"kind\":\"$as\""* ]] || { fail "the disk is not listed as $as: $disks"; return 1; }
    print=$(sed -n 's/.*"fingerprint":"\([0-9a-f]*\)".*/\1/p' <<< "$disks") path=$(sed -n 's/.*"path":"\([a-z0-9/]*\)".*/\1/p' <<< "$disks")
    ask "$api/install -d '{\"disk\":\"$path\",\"fingerprint\":\"$print\",\"language\":\"ru\",\"timezone\":\"Europe/Moscow\"}'"
    for _ in $(seq 150); do state=$(ask "$api/install"); [[ $state == *working* ]] || break; sleep 3; done
    [[ $state == *'"done"'* ]] || { fail "install: $state"; return 1; }
    ask 'systemctl poweroff' 5; wait $qemu

    new "$kind"
    start
    up || { shot disk; fail "did not start from the disk"; return 1; }
    shot disk
    [[ $(ask "$api/status") == *'"language":"ru","live":false'* ]] || { fail "$(ask "$api/status")"; return 1; }

    # The firewall: whoever knocks is turned away and counted, until the phone is let in, and again after that.
    local none some phone after
    none=$(knock); some=$(knock)
    ask "$api/firewall -d '{\"phone\":true}'" > /dev/null; phone=$(ask "$api/firewall")
    ask "nft list chain inet filter input" | grep -q 'policy drop' || { fail "the firewall is not on"; return 1; }
    [ "${some:-0}" -gt "${none:-0}" ] || { fail "nobody was turned away: $none, $some"; return 1; }
    [[ $phone == *'"phone":true'* ]] || { fail "the phone is not let in: $phone"; return 1; }
    none=$(knock); after=$(knock)
    [ "$none" = "$after" ] || { fail "the phone was turned away: $none, $after"; return 1; }
    ask "$api/firewall -d '{\"phone\":false}'" > /dev/null

    # Signing in: another page takes the screen, in WebKit's sandbox and with the remote's script in it, which leaves by
    # itself once the page is one of this computer's own; then Noctorium's page is back.
    ask "$api/signin -d '{\"service\":\"spotify\",\"url\":\"http://127.0.0.1:7300/\"}'" > /dev/null
    state=$(ask "$api/signin")
    [[ $state == *waiting* ]] || { fail "the sign-in page did not start: $state"; return 1; }
    for _ in $(seq 40); do state=$(ask "$api/signin"); [[ $state == *waiting* ]] || break; sleep 2; done
    # "none": left, and Noctorium's page, back again, has taken note already.
    [[ $state == *'"left"'* || $state == *'"none"'* ]] || { shot signin; ask 'journalctl -b -u noctorium-tv-screen --no-pager | tail -30'; fail "the sign-in page did not come and go: $state"; return 1; }
    up || { shot back; fail "Noctorium did not come back after signing in"; return 1; }
    # YouTube's own page, for the picture: it needs the internet, so nothing hangs on it.
    ask "$api/signin -d '{\"service\":\"youtube\"}'" > /dev/null; sleep 40; shot signin

    [ "$(ask 'systemctl --failed --no-legend | wc -l')" = 0 ] || { ask 'systemctl --failed --no-pager'; fail "something failed"; return 1; }
    ask 'systemd-analyze; free -m | head -2'
    if [ "$onto" = usb ]; then
        ask 'systemctl poweroff' 5; wait $qemu
        # The same USB stick on an old PC.
        new bios
        start
        up || { shot moved; fail "did not start on another PC"; return 1; }
        shot moved
    fi
    kill $qemu; wait $qemu 2>/dev/null
    rm -rf "$work"
    echo "PASS $name"
}
one bios disk 17302 & a=$!
one uefi disk 17303 & b=$!
one uefi usb 17304 & c=$!
wait $a; x=$?; wait $b; y=$?; wait $c; z=$?
exit $((x + y + z))
