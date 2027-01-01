"""Files that can change a QC build, including optional Quench data."""

import hashlib
import shutil
from pathlib import Path

JS_SOURCE = Path("target/js/full.qc")


def stage_js(root, tree):
    """Copy the generated frontend without carrying the importer's build tree."""
    source = root / JS_SOURCE
    if source.is_file():
        dest = tree / JS_SOURCE
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)


def qc_sources(root: Path, folders=None):
    """Return QC sources, any generated frontend and usual.txt, which both QX and Quench read.
    Keep the optional path even while absent so content fingerprints can
    distinguish absent, created, modified, and deleted states.
    """
    qc = root / "qc"
    if folders is None:
        paths = list(qc.rglob("*.qc")) + [root / JS_SOURCE]
    else:
        paths = [path for folder in folders for path in (qc / folder).rglob("*.qc")]
    paths.append(qc / "quench" / "usual.txt")
    return sorted(set(paths))


def source_fingerprint(root: Path, paths):
    """Hash path names and contents, representing a missing optional input too."""
    digest = hashlib.sha256()
    for path in sorted(set(paths)):
        name = str(path.relative_to(root)).encode()
        digest.update(len(name).to_bytes(4, "little"))
        digest.update(name)
        if path.is_file():
            data = path.read_bytes()
            digest.update(b"\x01")
            digest.update(len(data).to_bytes(8, "little"))
            digest.update(data)
        else:
            digest.update(b"\x00")
    return digest.hexdigest()


def stage_generated(root: Path, destination: Path):
    """Copy generated QC input needed by a staged build, or say how to create it."""
    generated_qc(root)
    stage_js(root, destination)
    return destination / JS_SOURCE


def generated_qc(root: Path):
    """Return the generated JS QC input or explain how to prepare it."""
    source = root / JS_SOURCE
    if not source.is_file():
        raise FileNotFoundError(f"{source} is missing; run tests/run.sh prepare first")
    return source
