"""Synthetic table checks. No measurements in this file come from hardware."""

import io
import unittest

from field_report import HEADER, report


def row(**changes):
    trial = dict(desktop="gnome-wayland", device="watch", environment="wall", mode="preview",
                 scenario="stay", stable=1, actions=0, confirmed=0, unexpected_resumes=0,
                 unexpected_reopens=0)
    trial.update(changes)
    return ",".join(str(trial.get(key, "")) for key in HEADER)


def evaluate(*lines):
    return report(io.StringIO("\n".join([",".join(HEADER), *lines])))


class FieldReport(unittest.TestCase):
    def test_preview_and_confirmed_locks_have_different_denominators(self):
        armed, preview = evaluate(
            row(actions=1, action_ms=10000),
            row(),
            row(mode="armed", actions=2, confirmed=1, confirm_ms=120),
            row(mode="armed", actions=1, unexpected_resumes=1, unexpected_reopens=1),
            row(mode="armed"),
        )
        self.assertEqual((armed["trials"], armed["false_request_trials"],
                          armed["false_lock_trials"]), (3, 2, 1))
        self.assertEqual(armed["duplicate_actions"], 1)
        self.assertEqual(armed["unconfirmed_requests"], 2)
        self.assertEqual(armed["unexpected_resumes"], 1)
        self.assertEqual(armed["unexpected_reopens"], 1)
        self.assertEqual((preview["trials"], preview["false_preview_trials"]), (2, 1))
        self.assertNotIn("false_lock_trials", preview)
        self.assertIsNone(preview["samples"]["confirm_ms"]["median"])

    def test_missed_departure_is_distinct_from_unconfirmed_lock(self):
        departed, silent = evaluate(
            row(mode="armed", scenario="depart"),
            row(mode="armed", scenario="depart", actions=1),
            row(mode="armed", scenario="silence", actions=1, confirmed=1),
        )
        self.assertEqual(departed["missed_request_trials"], 1)
        self.assertEqual(departed["trials_without_confirmed_lock"], 2)
        self.assertEqual(silent["trials_without_confirmed_lock"], 0)
        self.assertEqual(evaluate(row(scenario="depart"))[0]["missed_preview_trials"], 1)

    def test_identity_failures_and_missing_readings_are_preserved(self):
        trials = evaluate(row(scenario="identify", stable=0), row(scenario="identify"),
                          row(desktop="macos"), row(device="phone"), row(environment="open"))
        self.assertEqual(len(trials), 4)
        identity = next(t for t in trials if t["scenario"] == "identify")
        self.assertEqual((identity["trials"], identity["stable_trials"]), (2, 1))
        self.assertEqual(identity["samples"]["desk_dbm"], {"n": 0, "median": None, "p95": None})

    def test_median_and_nearest_rank_skip_unknown_samples_and_keep_zero(self):
        values = [row(idle_seconds=60, cpu_pct=n, desk_dbm=-45) for n in range(20)]
        summary, = evaluate(*values, row())
        self.assertEqual(summary["samples"]["cpu_pct"], {"n": 20, "median": 9.5, "p95": 18})
        self.assertEqual(summary["samples"]["desk_dbm"]["median"], -45)

    def test_reject_identifiers_and_invalid_combinations(self):
        for bad in (row(device="private-name"), row() + ",private-name", row(stable=0),
                    row(actions=1, confirmed=1), row(mode="armed", confirmed=1),
                    row(mode="armed", desktop="macos"), row(scenario="identify", actions=1),
                    row(action_ms=10), row(confirm_ms=1), row(reacquire_ms=-1),
                    row(desk_dbm=-128), row(cpu_pct=3), row(idle_seconds=60, power_mw="NaN")):
            with self.subTest(bad=bad), self.assertRaises(ValueError) as caught:
                evaluate(bad)
            self.assertNotIn("private-name", str(caught.exception))
        with self.assertRaises(ValueError):
            report(io.StringIO(",".join(HEADER) + ",address\n"))
        with self.assertRaises(ValueError):
            evaluate()
