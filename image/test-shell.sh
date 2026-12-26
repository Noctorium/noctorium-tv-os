#!/bin/bash
# For our own tests, never in a released file: a shell on the serial port. $1 is the system's folder.
unit=$1/etc/systemd/system/test-shell.service
cat > "$unit" <<'E'
[Service]
ExecStart=/bin/bash -c 'tty=/dev/ttyS0; grep -q ttyAMA0 /proc/cmdline && tty=/dev/ttyAMA0; stty -F $tty raw -echo 115200; echo TEST SHELL > $tty; exec bash < $tty > $tty 2>&1'
Restart=always
KillSignal=SIGKILL
E
ln -s ../test-shell.service "$1/etc/systemd/system/multi-user.target.wants/"
