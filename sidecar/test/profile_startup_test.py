"""Run with python sidecar/test/profile_startup_test.py <path to sidecar.dll>."""
import ctypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def first_call(dll):
    with os.add_dll_directory(str(dll.parent)):
        lib = ctypes.CDLL(str(dll))
        lib.create_context.argtypes = [ctypes.c_char_p]
        lib.create_context.restype = ctypes.c_char_p
        result = json.loads(lib.create_context(b""))
        assert result["code"] == "empty_context", result


def check_profiles(dll):
    with tempfile.TemporaryDirectory(prefix="aliasagent-native-") as folder:
        home = Path(folder)
        daily = home / ".aliasagent" / "logs"
        daily.mkdir(parents=True)
        original = daily / "sidecar.log"
        original.write_bytes(b"daily sentinel")
        for name in ("dev", "test"):
            root = home / ("独立 " + name)
            env = dict(os.environ, USERPROFILE=str(home), ALIASAGENT_PROFILE=name,
                       ALIASAGENT_DATA_ROOT=str(root))
            subprocess.run([sys.executable, __file__, str(dll), "--child"],
                           check=True, env=env, cwd=home)
            log = root / "logs" / "sidecar.log"
            assert "empty context name" in log.read_text(encoding="utf-8"), log
            assert original.read_bytes() == b"daily sentinel"
            assert list(daily.iterdir()) == [original]
            print(f"{name}: first native error in profile log; daily sentinel intact")


if __name__ == "__main__":
    dll = Path(sys.argv[1]).resolve(strict=True)
    if "--child" in sys.argv:
        first_call(dll)
    else:
        check_profiles(dll)
