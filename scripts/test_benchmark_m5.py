"""Regression checks for the Windows benchmark's handling of interrupted windows."""
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

if os.name == 'nt':
    import benchmark_m5


@unittest.skipUnless(os.name == 'nt', 'Windows benchmark')
class BenchmarkWindowTests(unittest.TestCase):
    def test_report_uses_the_session_restore_count(self):
        runner = Mock()
        sample = dict(cpu_seconds=0, working_set=1, private=1, handles=1, gdi=1, user=1)
        samples = [dict(sample, seconds=second) for second in (2, 32, 33)]
        frame = {'frame_counters': {'dropped': 0}, 'new_frames': 0}
        last = dict(frame, decoder='d3d11va-copy', phase='Ready', position=1, new_frames=30)
        runner.session.side_effect = [
            ({'records': [{'ui_frames': 1}]}, samples, {}),
            ({'records': [frame, last], 'window_restores': 4}, samples, {'gpu': None}),
        ]

        _, playback = benchmark_m5.resources(runner, Path('unused.mp4'), 1, 60, 300, 30)

        self.assertEqual(playback[0]['window_restores'], 4)

    def test_incomplete_probe_keeps_samples(self):
        with TemporaryDirectory() as output:
            root = Path(output)
            session = root / 'sessions' / '001-incomplete'

            def launch(*args, **kwargs):
                probe = session / 'probe'
                probe.mkdir()
                (probe / 'report.json').write_text(
                    '{"completed_steps": 0, "expected_steps": 1}', encoding='utf-8'
                )
                return Mock(**{'poll.return_value': 0, 'wait.return_value': 0})

            runner = benchmark_m5.Runner(root / 'unused.exe', root)
            with (
                patch.object(benchmark_m5.subprocess, 'Popen', side_effect=launch),
                patch.object(benchmark_m5, 'Sampler'),
                self.assertRaisesRegex(AssertionError, 'probe incomplete'),
            ):
                runner.session('incomplete', [{'at': 1}], sample_every=1)

            self.assertEqual(json.loads((session / 'samples.json').read_text(encoding='utf-8')), [])


if __name__ == '__main__':
    unittest.main()
