"""Stage an unsigned Windows desktop executable with longPathAware before packaging."""
import argparse
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import xml.etree.ElementTree as ET

from check_windows_desktop_manifest import (
    V3, WS16, inspect_manifest, read_manifest, read_pe_stack_reserve,
)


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


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--mt", default="mt.exe", help="Windows SDK manifest tool")
    args = parser.parse_args()
    stage(args.source, args.destination, args.mt)
