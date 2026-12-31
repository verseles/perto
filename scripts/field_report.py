"""Summarize manually recorded field trials offline, without radio or desktop access."""

import argparse
import csv
import json
import math
from pathlib import Path
import re
from statistics import median

GROUP = {
    "desktop": {"windows", "macos", "gnome-wayland", "kde-wayland", "gnome-x11", "kde-x11"},
    "device": {"watch", "phone"},
    "environment": {"open", "wall", "interference"},
    "mode": {"preview", "armed"},
    "scenario": {"identify", "stay", "depart", "silence"},
}
COUNTS = ("stable", "actions", "confirmed", "unexpected_resumes", "unexpected_reopens")
SAMPLES = ("desk_dbm", "away_dbm", "action_ms", "confirm_ms", "reacquire_ms",
           "idle_seconds", "cpu_pct", "rss_mib", "power_mw")
HEADER = [*GROUP, *COUNTS, *SAMPLES]


def require(valid, message):
    if not valid:
        raise ValueError(message)


def parse(row):
    require(len(row) == len(HEADER), "wrong number of fields")
    values = dict(zip(HEADER, row))
    for key, choices in GROUP.items():
        require(values[key] in choices, f"invalid {key}")
    for name in COUNTS:
        require(re.fullmatch(r"[0-9]{1,5}", values[name]), f"invalid {name}")
        values[name] = int(values[name])
    for name in SAMPLES:
        token = values[name]
        if not token:
            values[name] = None
            continue
        require(re.fullmatch(r"-?[0-9]{1,9}(\.[0-9]{1,4})?", token), f"invalid {name}")
        value = float(token)
        require(-127 <= value <= 20 if name.endswith("_dbm") else value >= 0, f"invalid {name}")
        values[name] = value

    armed = values["mode"] == "armed"
    scenario = values["scenario"]
    if scenario == "identify":
        require(not armed and not values["actions"] and values["stable"] in (0, 1),
                "identification is read-only")
    else:
        require(values["stable"] == 1, "use identify for unsupported devices")
    require(not armed or values["desktop"] != "macos", "macOS is preview-only")
    require(values["confirmed"] <= values["actions"], "more confirmations than requests")
    require(armed or not values["confirmed"], "previews cannot confirm locks")
    require(values["actions"] or values["action_ms"] is None, "action time without action")
    require(values["confirmed"] or values["confirm_ms"] is None, "confirmation time without lock")
    if any(values[name] is not None for name in ("idle_seconds", "cpu_pct", "rss_mib", "power_mw")):
        require(scenario == "stay" and (values["idle_seconds"] or 0) > 0,
                "idle data needs a timed stay trial")
    return values


def distribution(samples):
    samples = sorted(value for value in samples if value is not None)
    if not samples:
        return {"n": 0, "median": None, "p95": None}
    return {"n": len(samples), "median": median(samples),
            "p95": samples[math.ceil(0.95 * len(samples)) - 1]}


def summarize(key, trials):
    group = dict(zip(GROUP, key))
    armed = group["mode"] == "armed"
    acted = sum(t["actions"] > 0 for t in trials)
    confirmed = sum(t["confirmed"] > 0 for t in trials)
    result = dict(group, trials=len(trials), stable_trials=sum(t["stable"] for t in trials),
                  duplicate_actions=sum(max(0, t["actions"] - 1) for t in trials),
                  unexpected_resumes=sum(t["unexpected_resumes"] for t in trials),
                  unexpected_reopens=sum(t["unexpected_reopens"] for t in trials))
    if armed:
        result.update(confirmed_trials=confirmed, unconfirmed_requests=sum(
            t["actions"] - t["confirmed"] for t in trials))
    if group["scenario"] == "stay":
        result["false_request_trials" if armed else "false_preview_trials"] = acted
        if armed:
            result["false_lock_trials"] = confirmed
    elif group["scenario"] in ("depart", "silence"):
        result["missed_request_trials" if armed else "missed_preview_trials"] = len(trials) - acted
        if armed:
            result["trials_without_confirmed_lock"] = len(trials) - confirmed
    result["samples"] = {name: distribution(t[name] for t in trials) for name in SAMPLES}
    return result


def report(stream):
    reader = csv.reader(stream, strict=True)
    require(next(reader, None) == HEADER, "use the exact template header, without extra columns")
    groups = {}
    for line, row in enumerate(reader, 2):
        try:
            trial = parse(row)
        except ValueError as error:
            raise ValueError(f"record {line}, {error}") from None
        key = tuple(trial[name] for name in GROUP)
        groups.setdefault(key, []).append(trial)
    require(groups, "no field trials recorded")
    return [summarize(key, groups[key]) for key in sorted(groups)]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--template", action="store_true", help="Print the blank CSV header")
    inputs.add_argument("--input", type=Path, help="Read the completed local CSV")
    args = parser.parse_args()
    if args.template:
        print(",".join(HEADER))
    else:
        try:
            with args.input.open(encoding="utf-8-sig", newline="") as stream:
                print(json.dumps(report(stream), indent=2, allow_nan=False))
        except (csv.Error, OSError, UnicodeError):
            parser.error("cannot read the UTF-8 CSV file")
        except ValueError as error:
            parser.error(str(error))
