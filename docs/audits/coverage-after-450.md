# Coverage checkpoint after [#450](https://github.com/FlintChat/Flint/pull/450)

Main revision `bd2a15dcd76f545e68d087200b261d3d711aae77`.
[Sonar run 53071326875](https://github.com/FlintChat/Flint/actions/runs/53071326875/job/164339272031)
ran for 20m13s, including producer waits. The previous scan took 15m41s.
This elapsed difference includes runner availability and cold caches.

| Sonar main | ab67ead2 | bd2a15dc |
| --- | ---: | ---: |
| Overall | 55.1% | 55.4% |
| Line | 57.5% | 57.9% |
| Branch | 39.9% | 40.2% |
| New code | 95.3% | 90.7% |
| Missed lines | 23567/55468 | 23407/55547 |
| Missed conditions | 5327/8867 | 5338/8933 |
| Gate | OK | OK |

The older overall number omitted the LLVM report. The change includes 239
more covered lines and 55 more covered conditions, plus a larger denominator.
Seven new publisher tests and four coverage selection tests were added.

## Evidence

All three artifact heads match the main revision. SonarQube MCP and public REST
agree on the project counters. File counters sum to the project totals. REST
revision checked before and after paging the file and directory results.

| Producer | Artifact ID | Import |
| --- | ---: | --- |
| [Backend](https://github.com/FlintChat/Flint/actions/runs/53071326922) | 18373568694 | Python Cobertura backend XML plus scanner-side CI helper XML |
| [Android](https://github.com/FlintChat/Flint/actions/runs/53071326983) | 18374510569 | JaCoCo importer logged two reports |
| [ScreenShare](https://github.com/FlintChat/Flint/actions/runs/53071326984) | 18373887821 | Rust LCOV and C++ llvm-cov |

Scanner excerpts:

```text
Parsing report '/home/runner/work/Flint/Flint/.sonar/backend-coverage.xml'
Parsing report '/home/runner/work/Flint/Flint/.sonar/ci-python-coverage.xml'
Importing 2 report(s).
Sensor Rust LCOV Coverage [rustenterprise] (done)
CFamily analysis configuration mode: AutoConfig
Parsing /home/runner/work/Flint/Flint/.sonar/native-file-drop.llvm-cov.txt
```

CFamily used AutoConfig for this change, which has a smaller rule set than the
compilation database mode. The LLVM importer now maps 15/16 lines and 6/8
conditions to screenshare/tests/native_file_drop.cpp, overall 87.5%. Previously
Sonar showed 0/13 even though the producer had recorded hits.

## Scope and next work

| Language | Covered lines | Covered conditions |
| --- | ---: | ---: |
| Rust | 21559/34069 | unavailable |
| Kotlin | 1791/6903 | 1608/6547 |
| Java | 0/127 | 0/104 |
| Python | 8775/13793 | 1981/2274 |
| C++ | 15/16 | 6/8 |
| PowerShell | 0/506 | unavailable |
| JavaScript | 0/133 | unavailable |

No separately imported runtime reports for PowerShell or JavaScript. Their
zeroes are scanner counters. Rust branch data is unavailable on stable LCOV.

Android 24.8%, screenshare/src 64.2%, update-helper 38.3%, update-core 72.5%,
release-tool 62.0%, server 79.5% (orbitchat 94.1%), deploy 50.8%, scripts
38.8%, .github/scripts 29.8%. Largest missed line counts include rtc.rs 1397,
backend.rs 1220, FlintModel.kt 1199, chat.rs 823, update-helper/process.rs 774,
ChatScreen.kt 680 and OtherScreens.kt 664. Threshold 65% remains open.

Next in review: [Android #451](https://github.com/FlintChat/Flint/pull/451)
and [Python #452](https://github.com/FlintChat/Flint/pull/452). Compare only
verified main analyses after each merge.
