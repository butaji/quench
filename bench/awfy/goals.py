"""Specialize each goal to a QC function of a candidate's signed saving."""

# Input units are ms, KiB and bytes. Double units preserve half-ns medians.
TARGETS = {"start-ns": (10**6, 3), "run-ns": (10**6, 2), "rss-bytes": (1024, 3)}


def goal(gaps, name, mode, metric, measured, reference):
    if metric == "file-bytes":
        need = measured - reference + 1
    else:
        unit, quarters = TARGETS[metric]
        delta = 4 * round(2 * unit * measured) - quarters * round(2 * unit * reference)
        need = (delta + 7) // 8
    gaps.append(f"(def ({name}-{mode}-{metric} saved) (max 0 (- {need} saved)))")
    return need <= 0
