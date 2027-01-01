"""Files that can change a QC build, including optional Quench data."""

from pathlib import Path
import shutil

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
