#!/usr/bin/env python3
"""Builds and signs the app packages in kernel/store.

    python3 tools/apps/make-store.py path/to/signing.key

The key is 32 random bytes and is created on first use. Keep it out of git:
anyone who has it can make packages that every NovaOS trusts.
Needs: GNU as and objcopy, and the Python 'cryptography' package.
"""
import os, subprocess, sys, tempfile, struct
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives import serialization as s

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
# name: (version, description, text printed, seconds between lines)
APPS = {
    "fortune": (1, "One line of good advice", ["Measure twice, cut once."], 0),
    "pomodoro": (1, "A short focus timer", ["focus for 10 seconds", "...", "break time"], 5),
    "banner": (1, "Prints the NovaOS banner", ["+--------+", "| NovaOS |", "+--------+"], 0),
}

def source(lines, pause):
    out, data = [".intel_syntax noprefix"], []
    for i, line in enumerate(lines):
        text = (line + "\n").encode()
        if i and pause:
            out += [f"mov rdi, {pause * 100}", "mov rax, 2", "int 0x80"]
        out += [f"lea rdi, [rip + s{i}]", f"mov rsi, {len(text)}", "mov rax, 1", "int 0x80"]
        data.append(f"s{i}: .byte " + ",".join(str(b) for b in text))
    return "\n".join(out + ["xor rax, rax", "int 0x80"] + data) + "\n"

def assemble(text):
    with tempfile.TemporaryDirectory() as d:
        src, obj, raw = (os.path.join(d, n) for n in ("a.s", "a.o", "a.bin"))
        open(src, "w").write(text)
        subprocess.run(["as", "--64", "-o", obj, src], check=True)
        subprocess.run(["objcopy", "-O", "binary", "-j", ".text", obj, raw], check=True)
        return open(raw, "rb").read()

def package(key, name, version, about, code):
    body = f"NPKG1\n{name}\n{version}\n{about}\n".encode() + struct.pack("<I", len(code)) + code
    return body + key.sign(body)

def load_key(path):
    if not os.path.exists(path):
        with open(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "wb") as f:
            f.write(os.urandom(32))
    return Ed25519PrivateKey.from_private_bytes(open(path, "rb").read())

if __name__ == "__main__":
    key = load_key(sys.argv[1])
    store = os.path.join(ROOT, "kernel", "store")
    for name, (version, about, lines, pause) in APPS.items():
        pkg = package(key, name, version, about, assemble(source(lines, pause)))
        open(os.path.join(store, name + ".npkg"), "wb").write(pkg)
        print(name, version, len(pkg), "bytes")
    public = key.public_key().public_bytes(s.Encoding.Raw, s.PublicFormat.Raw)
    open(os.path.join(store, "public.key"), "wb").write(public)
