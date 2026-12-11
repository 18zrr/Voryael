"""Provision a NEW 1 MiB USB profile image; print the explicit installer ID."""
import secrets
import sys
from pathlib import Path

if __name__ == "__main__":
    identifier = secrets.token_hex(8)
    with Path(sys.argv[1]).open("xb") as file:
        file.write(b"VSETUSB1" + identifier.encode())
        file.truncate(1 << 20)
    print(identifier)
