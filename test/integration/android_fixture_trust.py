"""Verify the packaged trust boundary for the disposable Android GUI fixture."""
import argparse
import re
import ssl
import subprocess
import zipfile
from pathlib import Path


def inspect_apk(aapt2, apk, certificate, acceptance):
    def dump(*args):
        return subprocess.check_output(
            [aapt2, "dump", *args], encoding="utf-8", errors="replace"
        )

    package = re.search(r"^package: name='([^']+)'", dump("badging", apk), re.M)
    expected = "com.aliasagent.mobile.acceptance" if acceptance else "com.aliasagent.mobile"
    assert package and package[1] == expected, f"Unexpected package ID in {apk.name}"
    manifest = dump("xmltree", apk, "--file", "AndroidManifest.xml")
    assert ("android:networkSecurityConfig" in manifest) == acceptance, apk.name
    with zipfile.ZipFile(apk) as archive:
        matches = [
            entry.filename for entry in archive.infolist()
            if entry.file_size == len(certificate) and archive.read(entry) == certificate
        ]
        assert len(matches) == int(acceptance), (apk.name, matches)
        if acceptance:
            policy = dump("xmltree", apk, "--file", "res/xml/fixture_network_security.xml")
            assert "aliasagent-fixture.cpolar.cn" in policy
            assert "includeSubdomains=false" in policy
            assert "cleartextTrafficPermitted=false" in policy
            assert policy.count("E: domain (") == 1
    print(f"{apk.name}: {expected}, fixture CA copies={len(matches)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("aapt2", "ca", "acceptance", "debug", "release"):
        parser.add_argument("--" + option, type=Path, required=True)
    args = parser.parse_args()
    cert = ssl.PEM_cert_to_DER_cert(args.ca.read_text(encoding="ascii"))
    for name in ("acceptance", "debug", "release"):
        inspect_apk(args.aapt2, getattr(args, name), cert, name == "acceptance")
