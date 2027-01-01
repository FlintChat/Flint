Baseline on ab67ead2, Sonar main run 53046300267. Overall 55.1%, lines 57.5%, branches 39.9%, new code 95.3%, 23,567 uncovered lines and 5,327 uncovered conditions. Native LLVM report absent from scanner arguments.

## Summary

Test the Android feed receiver with isolated files, failure recovery and immutable receipts. Run these tests under existing Linux coverage collection. Exercise PR and main selection, align the backend checkout with the scanned SHA and require Android reports on main. Pass the native LLVM report independently of the compile database mode.

## Test Evidence

```json
{
  "version": 1,
  "tests": [
    {
      "platform": "Windows",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m unittest scripts.tests.test_coverage_triggers scripts.tests.test_resolve_sonar_coverage scripts.tests.test_sonar_coverage_helpers scripts.tests.test_sonar_cfamily_scope",
      "environment": "Python 3.13, Git Bash on PATH",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "22 tests in local console"
    },
    {
      "platform": "Linux",
      "kind": "automated",
      "area": "infrastructure",
      "command": "python -m coverage run --branch -m unittest test_native_publish && python -m coverage report native-publish.py",
      "environment": "Isolated Linux temporary directory, cryptography 41.0.7",
      "result": "PASS",
      "source": "self-reported",
      "artifact": "11 tests, 93% combined local statement and branch coverage"
    }
  ],
  "limitations": [
    "External APK verification mocked in receiver tests. No publication or production credentials. Main dashboard must be verified after merge."
  ]
}
```
