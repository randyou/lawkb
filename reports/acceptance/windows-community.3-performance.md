# Windows x64 community.3 process and desktop profile

On 2026-12-21 we tested the [hosted ZIP from run 50739804917](https://github.com/randyou/lawkb/actions/runs/50739804917)
on Windows 11 build 26100 with 20 logical processors and 16,126 MiB RAM.
The ZIP SHA-256 was `f7bc7cfbfe67c8a40f5490031fe3f72b783812298e33755361d1015d76c8506d`.
See [raw samples and model fingerprint](windows-community.3-performance.json).

| Measurement | Observed |
|---|---:|
| Import and index, five blocks | 910.60 ms |
| Import process tree, maximum sampled RSS | 254.38 MiB |
| GPUI start to window-open log | 2,727.76 ms |
| First CLI search | 723.06 ms |
| Next 50 CLI searches, p50 / p95 | 692.03 / 855.11 ms |
| CLI search process tree, maximum sampled RSS | 274.65 MiB |
| Desktop lifetime observed after opening | 120.11 s |
| Desktop process tree, maximum sampled RSS | 81.45 MiB |

The expected passage ranked first on 51 of 51 searches, with a dense hit,
hybrid mode and sufficient evidence each time. Every query launched a fresh
CLI and worker against the same index, with the GPUI desktop open separately.
The desktop stayed alive until the harness stopped it. We did not interact
with its search UI. This short run cannot establish long-term memory stability.

The percentile calculation uses nearest ranks after excluding the first
query. CLI timings include process start and worker initialization. Compare
the [persistent-worker benchmark](desktop-steady-bge-release.md) only within
its own workload. RSS sampling sums resident bytes across each process tree,
which may double-count shared pages or miss short peaks. CLI sampling waits
25 ms between observations. Desktop sampling occurs after each search and
then every second until the observation period ends.

## Reproduce

From the repository root, with Python 3.13, a working graphical session and
an extracted, verified package containing `bin` and `release-manifest.json`:

```sh
python -m pip install --only-binary=:all: psutil==7.1.3
python tools/profile_portable_release.py PATH_TO_PACKAGE --output metrics.json
```

Use the manual [rc-profile workflow](../../.github/workflows/rc-profile.yml)
to repeat this on hosted Windows, macOS arm64 and Linux x64. Dispatch on
`main` using the numeric ID of a successful manual `community-release` run
on the same commit. The workflow checks source identity and archive hashes,
verifies the package and uploads source metadata and raw metrics per platform.
The Linux job runs Xvfb with software rendering. Physical display, GPU and
multi-hour tests remain separate.
