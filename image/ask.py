"""Runs a command in the shell of a test build and prints its answer: ask.py <socket> <command> <seconds>.
Not socat: that stops sending when it is done, and QEMU then hangs up before the answer."""
import os
import socket
import sys

path, command, seconds = sys.argv[1], sys.argv[2], float(sys.argv[3])
# One of its own each time, so that a late answer to an earlier command is not taken for this one.
end = "END" + os.urandom(4).hex()
said = b""
with socket.socket(socket.AF_UNIX) as serial:
    serial.settimeout(seconds)
    try:
        serial.connect(path)
        serial.sendall(f"echo; echo S{end}; {command}; echo; echo {end}\n".encode())
        while f"\n{end}".encode() not in said:
            part = serial.recv(4096)
            if not part:
                break
            said += part
    except OSError:
        pass
text = said.decode(errors="replace").replace("\r", "")
if f"\nS{end}\n" in text:
    print(text.split(f"\nS{end}\n", 1)[1].split(f"\n{end}")[0].strip("\n"))
