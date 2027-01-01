"""Files that can change a QC build, including optional Quench data."""

from pathlib import Path


def qc_sources(root: Path, folders=None):
    """Return QC sources and usual.txt, which both QX and Quench read.

    Keep the optional path even while absent so content fingerprints can
    distinguish absent, created, modified, and deleted states.
    """
    qc = root / "qc"
    if folders is None:
        paths = list(qc.rglob("*.qc"))
    else:
        paths = [path for folder in folders for path in (qc / folder).rglob("*.qc")]
    paths.append(qc / "quench" / "usual.txt")
    return sorted(set(paths))
