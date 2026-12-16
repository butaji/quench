"""The four standalone gates. Store elapsed times in seconds and peak RSS in KiB."""
import math
from statistics import median

COUNTS = dict(compile=7, startup=31, rss=9, runtime=15)
TARGETS = dict(compile=1, startup=.75, rss=.25, speed=2)


def medians(samples):
    result = []
    for key, count in COUNTS.items():
        values = samples[key]
        if len(values) != count or any(not math.isfinite(v) or v <= 0 for v in values):
            raise ValueError(f'invalid samples for {key}')
        result.append(median(values))
    return result


def ratios(raw, reference):
    values = [q / c for q, c in zip(raw, reference, strict=True)]
    values[-1] = 1 / values[-1]
    return dict(zip(TARGETS, values, strict=True))


def score(result):
    return [result[k] >= goal if k == 'speed' else result[k] <= goal for k, goal in TARGETS.items()]
