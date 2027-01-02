"""The Windows installer removes the program of the former command line (UPD-051, UPD-S21). That the
database is left alone is the installer's own: its folder is not the program's."""

import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

TAURI = Path(__file__).resolve().parents[2] / "src-tauri"


class WindowsInstaller(unittest.TestCase):
    def setUp(self):
        config = json.loads((TAURI / "tauri.windows.conf.json").read_text(encoding="utf-8"))
        self.bundle = config["bundle"]
        self.hooks = TAURI / self.bundle["windows"]["nsis"]["installerHooks"]

    def test_upd_s21_an_installation_removes_the_former_program(self):
        self.assertNotIn("externalBin", self.bundle)
        after_install = self.hooks.read_text(encoding="utf-8").split("!macro NSIS_HOOK_POSTINSTALL")[1]
        self.assertIn('Delete "$INSTDIR\\folioneer-cli.exe"', after_install.split("!macroend")[0])

    @unittest.skipUnless(shutil.which("makensis"), "makensis is not installed")
    def test_upd_051_the_hook_compiles(self):
        with tempfile.TemporaryDirectory() as folder:
            script = Path(folder, "installer.nsi")
            script.write_text(
                f'!include "{self.hooks}"\nName "t"\nOutFile "{folder}/t.exe"\nInstallDir "$TEMP"\n'
                "Section\n!insertmacro NSIS_HOOK_POSTINSTALL\nSectionEnd\n",
                encoding="utf-8",
            )
            run = subprocess.run(["makensis", "-WX", script], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)


if __name__ == "__main__":
    unittest.main()
