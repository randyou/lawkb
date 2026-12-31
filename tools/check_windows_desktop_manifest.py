"""Read embedded Windows EXE manifests as data, without launching the program."""
from __future__ import annotations

import argparse
import ctypes
from pathlib import Path
import sys
import struct
import xml.etree.ElementTree as ET

V1 = "urn:schemas-microsoft-com:asm.v1"
V3 = "urn:schemas-microsoft-com:asm.v3"
WS05 = "http://schemas.microsoft.com/SMI/2005/WindowsSettings"
WS16 = "http://schemas.microsoft.com/SMI/2016/WindowsSettings"
WS20 = "http://schemas.microsoft.com/SMI/2020/WindowsSettings"
COMPAT = "urn:schemas-microsoft-com:compatibility.v1"
WIN10 = "{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"


def read_pe_stack_reserve(path: Path) -> int:
    """Read an EXE's stack reserve directly from the PE32/PE32+ optional header."""
    with path.open("rb") as stream:
        dos = stream.read(64)
        if len(dos) != 64 or dos[:2] != b"MZ":
            raise ValueError("Invalid DOS header")
        offset = struct.unpack_from("<I", dos, 0x3C)[0]
        stream.seek(offset)
        coff = stream.read(24)
        if len(coff) != 24 or coff[:4] != b"PE\0\0":
            raise ValueError("Invalid PE signature")
        optional_size = struct.unpack_from("<H", coff, 20)[0]
        optional = stream.read(optional_size)
        if len(optional) != optional_size or optional_size < 76:
            raise ValueError("Missing PE optional header")
        magic = struct.unpack_from("<H", optional, 0)[0]
        if magic == 0x20B and optional_size >= 80:
            return struct.unpack_from("<Q", optional, 72)[0]
        if magic == 0x10B:
            return struct.unpack_from("<I", optional, 72)[0]
        raise ValueError("Unsupported PE optional header")


def read_manifest(path: Path) -> bytes:
    return read_resource(path, 1, 24)


def read_resource(path: Path, resource_id: int, kind: int) -> bytes:
    if sys.platform != "win32":
        raise RuntimeError("Reading the executable resource requires Windows")
    from ctypes import wintypes as w
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.LoadLibraryExW.argtypes = (w.LPCWSTR, w.HANDLE, w.DWORD)
    kernel.LoadLibraryExW.restype = w.HMODULE
    kernel.FindResourceW.argtypes = (w.HMODULE, ctypes.c_void_p, ctypes.c_void_p)
    kernel.FindResourceW.restype = w.HANDLE
    kernel.LoadResource.argtypes = (w.HMODULE, w.HANDLE)
    kernel.LoadResource.restype = w.HANDLE
    kernel.LockResource.argtypes = (w.HANDLE,)
    kernel.LockResource.restype = ctypes.c_void_p
    kernel.SizeofResource.argtypes = (w.HMODULE, w.HANDLE)
    kernel.SizeofResource.restype = w.DWORD
    kernel.FreeLibrary.argtypes = (w.HMODULE,)
    kernel.FreeLibrary.restype = w.BOOL
    # LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE. No entry point.
    image = kernel.LoadLibraryExW(str(path.resolve(strict=True)), None, 0x2 | 0x20)
    if not image:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        res = kernel.FindResourceW(image, resource_id, kind)
        if not res:
            raise ValueError(f"Missing Windows resource type={kind} id={resource_id}")
        handle = kernel.LoadResource(image, res)
        size = kernel.SizeofResource(image, res)
        address = kernel.LockResource(handle) if handle else None
        if not address or not size or size > 1024 * 1024:
            raise RuntimeError("Invalid PE resource")
        return ctypes.string_at(address, size)
    finally:
        kernel.FreeLibrary(image)


def check_brand_icon(path: Path, ico: Path) -> int:
    """Compare the GPUI window icon group and each RT_ICON to the source ICO."""
    source = ico.read_bytes()
    group = read_resource(path, 1, 14)  # RT_GROUP_ICON used by GPUI
    if len(source) < 6 or source[:4] != b"\x00\x00\x01\x00" or group[:6] != source[:6]:
        raise ValueError("LawKB icon group header mismatch")
    count, = struct.unpack_from("<H", source, 4)
    if not count or len(group) != 6 + 14 * count or len(source) < 6 + 16 * count:
        raise ValueError("Invalid LawKB icon directory")
    for index in range(count):
        g, s = 6 + 14 * index, 6 + 16 * index
        if group[g:g + 12] != source[s:s + 12]:
            raise ValueError(f"LawKB icon layer {index} metadata mismatch")
        resource_id, = struct.unpack_from("<H", group, g + 12)
        size, offset = struct.unpack_from("<II", source, s + 8)
        if (not size or offset < 6 + 16 * count or offset + size > len(source)
                or read_resource(path, resource_id, 3) != source[offset:offset + size]):
            raise ValueError(f"LawKB icon layer {index} content mismatch")
    return count


def inspect_manifest(data: bytes) -> tuple[list[str], list[str]]:
    root = ET.fromstring(data)
    errors = []
    warnings = []

    def check(condition, message):
        if not condition:
            errors.append(message)

    def text(ns, name):
        node = root.find(f".//{{{ns}}}{name}")
        return (node.text or "").strip() if node is not None else None

    check(root.tag == f"{{{V1}}}assembly", "Expected a Win32 assembly manifest")
    privilege = [e for e in root.iter() if e.tag.rsplit("}", 1)[-1] == "requestedExecutionLevel"]
    check(len(privilege) == 1 and privilege[0].get("level") == "asInvoker"
          and privilege[0].get("uiAccess") == "false", "Expected asInvoker / uiAccess=false")
    check(text(WS05, "dpiAware") == "true/pm", "Missing legacy per-monitor DPI declaration")
    check(text(WS16, "dpiAwareness") == "PerMonitorV2", "Missing PerMonitorV2 declaration")
    check(any(
        e.get("name") == "Microsoft.Windows.Common-Controls"
        and e.get("version") == "6.0.0.0"
        for e in root.findall(f".//{{{V1}}}assemblyIdentity")
    ), "Missing Common-Controls v6")
    check(any(e.get("Id", "").lower() == WIN10 for e in root.findall(f".//{{{COMPAT}}}supportedOS")),
          "Missing Windows 10 compatibility declaration")
    if text(WS20, "heapType") != "SegmentHeap":
        warnings.append("SegmentHeap not declared")
    if text(WS16, "longPathAware") != "true":
        warnings.append("longPathAware not declared; test long Windows workspace paths before release")
    return errors, warnings


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--require-long-path", action="store_true",
                        help="Also fail if longPathAware is missing")
    parser.add_argument("--min-stack-reserve-mib", type=int, default=0,
                        help="Also check the desktop PE stack reserve in MiB")
    args = parser.parse_args()
    ico = Path(__file__).resolve().parents[1] / "assets/brand/lawkb.ico"
    try:
        layers = check_brand_icon(args.executable, ico)
    except (OSError, ValueError, RuntimeError) as exc:
        print(f"FAIL: {exc}", file=sys.stderr)
        return 1
    print(f"PASS: LawKB EXE icon ({layers} layers)")
    reserve = read_pe_stack_reserve(args.executable)
    print(f"PE stack reserve: {reserve} bytes")
    if reserve < args.min_stack_reserve_mib * 1024 * 1024:
        print("FAIL: desktop stack reserve is below required size", file=sys.stderr)
        return 1
    errors, warnings = inspect_manifest(read_manifest(args.executable))
    for message in warnings:
        print(f"WARNING: {message}")
    for message in errors:
        print(f"FAIL: {message}", file=sys.stderr)
    if errors or (args.require_long_path and any("longPathAware" in w for w in warnings)):
        return 1
    print("PASS: embedded Windows desktop manifest (DPI, privileges, compatibility, Common-Controls)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
