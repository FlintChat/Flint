# Release tooling and service checks, 2027-01-01

Earlier main analyses showed no imported hits for these Python tools. The
additional offline suites run within the existing CI helper measurement. No
compilation or installer execution is needed on the hosted Linux runner.
The Android transfer suite already runs in Test Evidence. On pull requests
it contributes to the scanner run when the transfer implementation changes.

## Local measurements

* Windows, 39 packaging tests passed, including the Inno compiler template
  check with output disabled. build-windows-installer.py reached 261/265
  statements, package-arch.py 83/84, installer-sign-callback.py 66/85.
  All release operations used temporary fixtures and process doubles.
* The DDNS unit tests passed 28 cases on Windows with a temporary fcntl
  namespace for imports. Coverage.py measured 110/118 statements and 33/34
  branches in watch.py. The checks cover stale observations, retry windows,
  service state, failed persistence and recovery. No production service ran.
* Android transfer and publisher tests passed 21 cases in a local Windows
  probe using an empty pwd import namespace. One pre-existing privileged
  activation case stayed skipped. The new cases check exact bytes, pinned
  package identity, immutable rollback, readback, short inputs and cleanup.
* Four tests exercise the shell's selection logic for unaffected, changed,
  full and manual runs. The subprocess boundary uses a temporary working
  directory. These tests inspect routing and do not supply coverage hits
  to the scanner.

The local measurements do not establish the hosted or post-merge result.

## Summary

Add 59 offline regression cases across Android release planning and transfer, DDNS recovery, Windows installer integrity, Arch packaging and coverage selection. Exercise the existing scripts without publishing, contacting production or changing identity policy. Run affected suites during the existing CI helper collection and all offline suites on main. Keep the existing Test Evidence transfer checks.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m coverage run --branch --include=screenshare/scripts/build-windows-installer.py,screenshare/scripts/installer-sign-callback.py,screenshare/scripts/package-arch.py -m unittest screenshare/scripts/test_windows_installer.py screenshare/scripts/test_package_arch.py",
      "environment": "Python 3.13.17, Coverage.py 7.18.1, installed Inno compiler with output disabled",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "E:/Temp/flint-installer04.log (39 passed)"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest scripts.tests.test_sonar_release_tools",
      "environment": "Python 3.13, Git Bash ahead of WSL on PATH",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "4 passing shell selection tests"
    },
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "actionlint .github/workflows/sonarqube.yml",
      "environment": "actionlint 1.7.12",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "local console, exit 0"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "integration",
      "command": "python3 -m unittest discover -s deploy/livekit-ddns -p test_watch.py && python3 -m unittest screenshare/android/scripts/test_publish_android.py screenshare/android/scripts/test_transfer_update.py",
      "environment": "Unprivileged Linux CI",
      "result": "NOT RUN",
      "source": "self-reported",
      "artifact": "none locally",
      "reason": "No Linux container engine on this workstation. Await Linux CI on the PR head."
    }
  ],
  "limitations": [
    "The local Windows import probes for DDNS and Android used isolated import namespaces for fcntl and pwd. No real Unix ownership change, signed release, SSH, server or DNS request was attempted.",
    "The privileged Linux activation fixture and native Windows-only compiler probe retain their original conditions. The standard Linux runner cannot exercise these two platform-specific paths."
  ]
}
```
