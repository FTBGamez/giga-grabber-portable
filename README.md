# Giga Grabber Portable

A portable fork of [Giga Grabber](https://github.com/chanderlud/giga-grabber) that restores working-directory storage while retaining upstream download and UI features.

A fast and stable [Mega](https://mega.nz) downloader using Reqwest for HTTP and Iced for the UI. Learn more on [chanchan.dev](https://chanchan.dev/work/giga-grabber).

## Features
- Concurrent downloads with customizable concurrency budget to optimize performance across all file sizes.
- Exponential backoff & timeouts, per-file cancellation & pausing, and other quality of life features.
- A customizable downloads page: hide the columns, controls, and panels you don't need, or turn on live throughput, request, and active-download graphs.
- In the event of a crash or other failure, partial downloads can be resumed with minimal data loss. With Restore downloads on, the app also brings back the download list.
- End-to-end encryption for all downloads.
- Download speeds can exceed 70MB/s on a single worker in ideal conditions.
- Cross-platform support (Windows, macOS, and Linux).
- Simple CLI for downloading files & folders, one link at a time or from a list.
- Links to a single file or folder inside a share download only that item.
- Choose where files are saved, in the settings or with `--output`.
- Downloads continue by themselves when MEGA's bandwidth limit ends.
- Native MEGA v2 CloudRAID support with bounded-memory XOR recovery, resume, and checksum verification.
- Explicit failure for unreadable share nodes and incomplete or incorrectly sized files.
- CLI recovery rounds retry only failed files after their ordinary retry budget is exhausted.

## CLI Usage
```shell
Usage: "MEGA Downloader.exe" [OPTIONS] [URL]...

Arguments:
  [URL]...
          MEGA links to download

Options:
  -i, --input-file <FILE>
          Text file with one MEGA link per line, or - to read from standard input

  -o, --output <DIR>
          Folder to save files in, created when missing (default: downloads)

      --max-workers <MAX_WORKERS>
          Maximum number of concurrent download workers (1-10, default: 10)

      --concurrency-budget <CONCURRENCY_BUDGET>
          Concurrency budget for weighted downloads (1-100, default: 10)

      --max-retries <MAX_RETRIES>
          Maximum number of retry attempts (default: 3)

      --timeout <TIMEOUT>
          Request timeout in seconds (default: 20)

      --max-retry-delay <MAX_RETRY_DELAY>
          Maximum retry delay in seconds (default: 30)

      --min-retry-delay <MIN_RETRY_DELAY>
          Minimum retry delay in seconds (default: 10)

      --proxy-mode <PROXY_MODE>
          Proxy mode: none, single, or random (default: single for one proxy, random for several)

          Possible values:
          - none:   No proxy
          - single: Use a single proxy
          - random: Use a random proxy from the list

      --proxies <PROXIES>
          Proxy URL (can be specified multiple times for random mode)

      --proxy-file <FILE>
          Text file with one proxy per line. An address without a scheme is an HTTP proxy

      --recovery-rounds <RECOVERY_ROUNDS>
          Additional passes over failed files only (0-5, default: 1)

      --wait-for-quota
          Wait for MEGA's bandwidth limit to end and continue, which can take hours

  -h, --help
          Print help (see a summary with '-h')

  -V, --version
          Print version
```

Blank lines and lines that begin with `#` are skipped in both kinds of file.

The exit code is 0 when every file was downloaded and 1 when any link or file failed or was left unfinished.

## GUI

### Downloads in progress
![Downloads in progress with live throughput, request, and active download graphs](https://chanchan.dev/cdn-cgi/image/width=828,fit=scale-down,format=auto/images/projects/giga-grabber/downloads-graphs-v1.4.1.png)

### Customization and themes
Hide the parts of the downloads page you don't need, choose a layout preset, style the live graphs, and switch between themes.

![Switching graph styles, layout presets, and themes](https://chanchan.dev/images/projects/giga-grabber/customization-demo-v1.4.1.gif)

### Settings
![Graph settings with a live preview](https://chanchan.dev/cdn-cgi/image/width=828,fit=scale-down,format=auto/images/projects/giga-grabber/settings-graphs-v1.4.1.png)

## Where Files Are Kept
Both the GUI and CLI use the current working directory, as in Giga Grabber 1.5.0 and earlier. Launch the executable from the folder where you want its files to live.

| File or folder | Portable location |
| --- | --- |
| Settings | `config.json` |
| Saved downloads | `download-session.json` (and its lock file) |
| Logs | `giga-grabber.log` |
| Default downloads | `downloads/` |

The GUI can still use a custom download folder and the CLI still supports `--output`. Relative download paths remain relative when moving the portable folder; explicitly chosen absolute paths continue to point to their original locations. No AppData folder is required.

If upgrading from upstream 1.5.1 or later, close Giga Grabber and copy your existing config and saved session from its data directory into the launch folder. Existing absolute download paths are preserved; use the default folder or edit the config to a relative path for a relocatable setup. Older portable installs can continue using their current launch folder without migration.

## Building Releases
Open **Actions → Build Release → Run workflow**, select the main branch, and enter your own release identifier (for example `1.5.2.a` creates `v1.5.2.a`, and `portable-test` creates `portable-test`), or leave it blank to use `Cargo.toml` automatically. The release tag and asset labels are independent of the Rust package version, which stays unchanged for upstream compatibility. GitHub tests and builds the selected commit, then creates the tag and publishes the release. Tags pointing to a different commit are rejected. No local Git installation is required. Pushing a `v`-prefixed tag also remains supported. The default `personal` target profile builds Windows x86-64 (intended for Windows 10/11) and Linux x86-64 (intended for Arch Linux, Manjaro and other compatible distributions). The Linux binary is built on Ubuntu 22.04 for an older glibc baseline; it is a standalone executable, not an Arch package. Select `windows-x64` or `linux-x64` to build only one, or select `all` to restore the original seven-platform build matrix (including ARM64 and macOS). Tag-triggered releases also default to `personal`. Every selected platform runs its tests and generates build attestations before publishing a GitHub Release. Enable Actions in the fork if GitHub has disabled inherited workflows. Each Windows architecture is distributed in a ZIP containing exactly `MEGA Downloader.exe`; the x64 executable is also uploaded separately. The Rust build target retains its original name for upstream compatibility.

## NaticAi Compatibility
The downloader incorporates the transport-level recovery workarounds from NaticAi: MEGA v2 CloudRAID, verified resumption, missing-file retries and strict file-count/size error handling, in addition to upstream filename normalization, link parsing and quota handling. The CLI uses the original positional URL and working-directory layout. The separate NaticAi archive-processing and gallery routing script remains responsible for extraction and transactional commits. Its hash-pinned embedded executable must be updated separately to use this build.

## Verify Release Provenance
Release binaries include GitHub Actions build provenance. After downloading a release asset, verify it with the GitHub CLI:

```shell
gh attestation verify --owner FTBGamez <filename-or-url>
```

## Contributing
All contributions are welcome.

## Star History
<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/star-history/star-history-dark.svg">
  <img alt="Star history chart" src=".github/star-history/star-history-light.svg">
</picture>

## Warnings
- Using proxies or a VPN to bypass Mega's download limit is a violation of their [Terms of Service](https://mega.nz/terms).
- Giga Grabber can use a massive amount of bandwidth. Carefully consider the options you use.
