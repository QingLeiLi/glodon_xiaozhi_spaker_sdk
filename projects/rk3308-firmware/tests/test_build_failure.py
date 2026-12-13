"""One regression: an SDK hook failure must stop the logged build before audit."""
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]


class BuildFailureTest(unittest.TestCase):
    def test_hook_exit_code_survives_logging_and_skips_audit(self):
        source = (ROOT / 'device/rockchip/common/scripts/build.sh').read_text()
        function = source.split('run_hooks()\n', 1)[1].split('# Run build hook scripts', 1)[0]
        with tempfile.TemporaryDirectory() as directory:
            temp = Path(directory)
            hooks = temp / 'hooks'
            hooks.mkdir()
            hook = hooks / '01-loader.sh'
            hook.write_text('#!/bin/bash\necho "loader failed"\nexit 37\n')
            hook.chmod(0o755)
            (temp / 'chip').mkdir()
            driver = temp / 'build.sh'
            driver.write_text('hook_check() { return 0; }\n'
                              'err_handler() { exit "$1"; }\n'
                              'RK_CHIP_DIR="$1/chip"\n'
                              'run_hooks()\n' + function + '\nrun_hooks "$1/hooks" build all\n')
            result = subprocess.run(['bash', '-c',
                'set -euo pipefail; bash "$1/build.sh" "$1" 2>&1 | tee "$1/build.log"; '
                'touch "$1/audit-ran"', 'test', str(temp)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 37, result.stdout + result.stderr)
            self.assertFalse((temp / 'audit-ran').exists())
            self.assertIn('loader failed', (temp / 'build.log').read_text())


if __name__ == '__main__':
    unittest.main()
