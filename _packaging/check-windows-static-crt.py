#!/usr/bin/env python3
"""Check that Windows programs do not need the Visual C++ Redistributable.

Usage: check-windows-static-crt.py PROGRAM.exe [PROGRAM.exe ...]

The Windows programs are built with `-C target-feature=+crt-static` (see
`.cargo/config.toml`), which links the Microsoft C runtime into each program.
A program built without it imports `VCRUNTIME140.dll`, which is not part of
Windows: it is installed by the "Microsoft Visual C++ Redistributable", and on
a machine without that the program does not start.

This reads the import table of each given program and fails if it names a DLL
of the C or C++ runtime. It uses only the Python standard library and does not
run the programs, so it works on any platform.
"""

import struct
import sys

# DLLs of the Microsoft C and C++ runtime, lower case. The first group comes
# with the Visual C++ Redistributable. The second (the "Universal CRT") is part
# of Windows 10 and later, but a statically linked program imports none of it
# either, so its presence shows that the static runtime was not used.
RUNTIME_DLL_PREFIXES = (
    "vcruntime",
    "msvcp",
    "concrt",
    "vcomp",
    "api-ms-win-crt-",
    "ucrtbase",
)

IMPORT_DIRECTORY = 1
DELAY_IMPORT_DIRECTORY = 13


class NotPortableExecutable(Exception):
    pass


def imported_dlls(data):
    """Return the names of the DLLs in the import tables of a PE image."""
    if data[:2] != b"MZ":
        raise NotPortableExecutable("no MZ header")
    (pe_offset,) = struct.unpack_from("<I", data, 0x3C)
    if data[pe_offset : pe_offset + 4] != b"PE\0\0":
        raise NotPortableExecutable("no PE signature")
    coff = pe_offset + 4
    (n_sections,) = struct.unpack_from("<H", data, coff + 2)
    (optional_size,) = struct.unpack_from("<H", data, coff + 16)
    optional = coff + 20
    (magic,) = struct.unpack_from("<H", data, optional)
    if magic == 0x20B:  # PE32+ (64-bit)
        directories = optional + 112
    elif magic == 0x10B:  # PE32 (32-bit)
        directories = optional + 96
    else:
        raise NotPortableExecutable(f"unknown optional header magic {magic:#x}")
    (n_directories,) = struct.unpack_from("<I", data, directories - 4)

    sections = []
    for i in range(n_sections):
        entry = optional + optional_size + 40 * i
        virtual_size, virtual_address, raw_size, raw_offset = struct.unpack_from(
            "<IIII", data, entry + 8
        )
        sections.append((virtual_address, max(virtual_size, raw_size), raw_offset))

    def file_offset(rva):
        for virtual_address, size, raw_offset in sections:
            if virtual_address <= rva < virtual_address + size:
                return rva - virtual_address + raw_offset
        raise NotPortableExecutable(f"address {rva:#x} is in no section")

    def name_at(rva):
        start = file_offset(rva)
        return data[start : data.index(b"\0", start)].decode("ascii")

    def directory(index):
        if index >= n_directories:
            return 0
        (rva,) = struct.unpack_from("<I", data, directories + 8 * index)
        return rva

    names = []
    # Import descriptors are 20 bytes with the name in the fourth field; delay
    # import descriptors are 32 bytes with the name in the second. Both tables
    # end with an all-zero descriptor.
    for index, size, name_field in (
        (IMPORT_DIRECTORY, 20, 12),
        (DELAY_IMPORT_DIRECTORY, 32, 4),
    ):
        rva = directory(index)
        if rva == 0:
            continue
        descriptor = file_offset(rva)
        while any(data[descriptor : descriptor + size]):
            (name_rva,) = struct.unpack_from("<I", data, descriptor + name_field)
            names.append(name_at(name_rva))
            descriptor += size
    return names


def main(paths):
    if not paths:
        print(__doc__, file=sys.stderr)
        return 2
    status = 0
    found_runtime = False
    for path in paths:
        with open(path, "rb") as f:
            data = f.read()
        try:
            names = imported_dlls(data)
        except (NotPortableExecutable, struct.error, ValueError) as err:
            print(f"ERROR: {path}: cannot read the import table: {err}")
            status = 1
            continue
        runtime = sorted(
            name for name in names if name.lower().startswith(RUNTIME_DLL_PREFIXES)
        )
        if runtime:
            print(f"ERROR: {path} imports the C runtime from {', '.join(runtime)}")
            status = 1
            found_runtime = True
        else:
            print(f"OK: {path} ({len(names)} imported DLLs, none of the C runtime)")
    if found_runtime:
        print(
            "\nA program above was not linked with the static C runtime. Check"
            " that `-C target-feature=+crt-static` in .cargo/config.toml is in"
            " effect: a RUSTFLAGS environment variable replaces it."
        )
    return status


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
