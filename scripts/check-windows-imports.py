#!/usr/bin/env python3
"""check-windows-imports.py EXE...: fail if a Windows binary needs a DLL of
Microsoft's Visual C++ runtime. A clean Windows doesn't have it, so the program
wouldn't start there; CI runners have it, so running the program doesn't show it.
"""

import re
import struct
import sys

RUNTIME = re.compile(r"(vcruntime|msvcp|msvcr|concrt|vcomp|ucrtbase|api-ms-win-crt)", re.I)


def imports(data):
    """The names of the DLLs `data` (a 64-bit PE file) imports, delay-loaded too."""
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[:2] != b"MZ" or data[pe : pe + 4] != b"PE\0\0":
        raise ValueError("not a Windows program")
    count, opt_size = struct.unpack_from("<H12xH", data, pe + 6)
    opt = pe + 24
    if struct.unpack_from("<H", data, opt)[0] != 0x20B:
        raise ValueError("not a 64-bit program")
    sections = [
        struct.unpack_from("<4I", data, opt + opt_size + 40 * i + 8) for i in range(count)
    ]

    def offset(rva):
        for size, start, raw_size, raw in sections:
            if start <= rva < start + max(size, raw_size):
                return raw + rva - start
        raise ValueError(f"address {rva:#x} is in no section")

    names = []
    # (data directory, size of an entry, where the DLL's name is in it)
    for directory, entry, name_at in ((1, 20, 12), (13, 32, 4)):
        rva = struct.unpack_from("<I", data, opt + 112 + 8 * directory)[0]
        if not rva:
            continue
        at = offset(rva)
        while name := struct.unpack_from("<I", data, at + name_at)[0]:
            start = offset(name)
            names.append(data[start : data.index(b"\0", start)].decode("ascii"))
            at += entry
    return names


def main(paths):
    if not paths:
        sys.exit(__doc__)
    failed = False
    for path in paths:
        with open(path, "rb") as f:
            names = imports(f.read())
        if not names:
            sys.exit(f"::error::{path}: found no imports at all")
        needed = [n for n in names if RUNTIME.match(n)]
        if needed:
            failed = True
            print(f"::error::{path} needs {', '.join(needed)}, which a clean Windows doesn't have")
        else:
            print(f"{path}: {len(names)} DLLs, none of the Visual C++ runtime")
    sys.exit(failed)


if __name__ == "__main__":
    main(sys.argv[1:])
