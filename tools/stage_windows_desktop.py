"""Stage an unsigned Windows desktop executable with longPathAware before packaging."""
import argparse
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import xml.etree.ElementTree as ET

from check_windows_desktop_manifest import (
    V3, WS16, check_brand_icon, inspect_manifest, read_manifest, read_pe_stack_reserve,
)



def resolve_mt(explicit=None):
    """Locate the Windows SDK manifest tool without changing the process PATH."""
    if explicit:
        result = shutil.which(str(explicit))
        if result:
            return result
        raise FileNotFoundError(f"Windows SDK mt.exe not found: {explicit}")
    result = shutil.which("mt.exe")
    if result:
        return result
    fxc = os.environ.get("GPUI_FXC_PATH")
    if fxc:
        sibling = Path(fxc).with_name("mt.exe")
        if sibling.is_file():
            return str(sibling.resolve())
    for name in ("ProgramFiles(x86)", "ProgramFiles"):
        root = os.environ.get(name)
        if not root:
            continue
        bin_dir = Path(root) / "Windows Kits" / "10" / "bin"
        versions = sorted(
            (p for p in bin_dir.glob("10.*/x64/mt.exe") if p.is_file()),
            key=lambda p: tuple(int(n) for n in p.parents[1].name.split(".")
                                if n.isdecimal()),
            reverse=True,
        )
        if versions:
            return str(versions[0].resolve())
    raise FileNotFoundError("Windows SDK mt.exe not found; use --windows-mt or --mt")


def enable_long_paths(data):
    errors, _ = inspect_manifest(data)
    if errors:
        raise ValueError(", ".join(errors))
    root = ET.fromstring(data)
    settings, = root.findall(f".//{{{V3}}}windowsSettings")
    tag = f"{{{WS16}}}longPathAware"
    nodes = settings.findall(tag)
    if not nodes:
        ET.SubElement(settings, tag).text = "true"
    elif len(nodes) != 1 or (nodes[0].text or "").strip() != "true":
        raise ValueError("Conflicting longPathAware declaration")
    return ET.tostring(root, encoding="utf-8", xml_declaration=True)


def stage(source, destination, mt):
    if destination.exists():
        raise FileExistsError(destination)
    stack = read_pe_stack_reserve(source)
    with source.open("rb") as stream:
        stream.seek(60)
        optional = int.from_bytes(stream.read(4), "little") + 24
        stream.seek(optional)
        magic, = struct.unpack("<H", stream.read(2))
        # Certificate Table is data directory 4 in PE32 and PE32+.
        stream.seek(optional + (112 if magic == 0x20B else 96) + 4 * 8)
        if stream.read(8) != bytes(8):
            raise ValueError("Only unsigned builds may be staged")
    data = enable_long_paths(read_manifest(source))
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        exe = Path(tmp) / "lawkb-desktop.exe"
        xml = Path(tmp) / "app.manifest"
        xml.write_bytes(data)
        shutil.copyfile(source, exe)
        subprocess.run([mt, "-nologo", "-manifest", xml, f"-outputresource:{exe};#1"],
                       check=True)
        errors, warnings = inspect_manifest(read_manifest(exe))
        if errors or warnings or read_pe_stack_reserve(exe) != stack:
            raise ValueError(f"Invalid staged manifest or stack: {errors} {warnings}")
        exe.rename(destination)



def prepare_for_packaging(source, destination, ico, mt=None):
    """Stage only the target desktop PE before signing and calculating checksums.

    If the source already satisfies the manifest contract, keep its bytes (and
    any existing signature) intact. The staging path rejects signed inputs that
    need changes. The caller must supply a fresh destination.
    """
    if destination.exists():
        raise FileExistsError(destination)
    check_brand_icon(source, ico)
    stack = read_pe_stack_reserve(source)
    if stack < 16 * 1024 * 1024:
        raise ValueError("Desktop PE stack reserve is below 16 MiB")
    before = read_manifest(source)
    try:
        errors, warnings = inspect_manifest(before)
        if errors or any("longPathAware" not in w for w in warnings):
            raise ValueError(f"Unsupported desktop manifest: {errors} {warnings}")
        # Also validate uniqueness for an already-correct longPathAware entry.
        enable_long_paths(before)
    except ET.ParseError as exc:
        raise ValueError(f"Malformed Windows desktop manifest: {exc}") from exc
    if warnings:
        # stage() checks the signature and the resulting PE. No source mutation.
        stage(source, destination, resolve_mt(mt))
    else:
        shutil.copy2(source, destination)
    check_brand_icon(destination, ico)
    errors, warnings = inspect_manifest(read_manifest(destination))
    if errors or warnings or read_pe_stack_reserve(destination) != stack:
        raise ValueError(f"Invalid packaged desktop manifest or stack: {errors} {warnings}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--mt", help="Windows SDK manifest tool (auto-detected by default)")
    args = parser.parse_args()
    stage(args.source, args.destination, resolve_mt(args.mt))
