# VeloNotch

VeloNotch is a native Windows 11 smart notch and dock written in Rust. It uses
Windows graphics and desktop APIs instead of embedding a browser runtime.

## Requirements

- Windows 11, 64-bit
- Rust stable with the `x86_64-pc-windows-msvc` target
- Visual Studio Build Tools with the **Desktop development with C++** workload
  and a Windows SDK

Install Rust from [rustup.rs](https://rustup.rs/) if it is not already installed.
The Rust installer can also be installed with `winget install Rustlang.Rustup`.

## Build

Open PowerShell in the project directory and run:

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc
```

The executable is written to
`target\x86_64-pc-windows-msvc\release\velonotch.exe`.

Alternatively, run `build-windows.bat` from File Explorer or a terminal. It
builds the release executable and copies it to the project directory as
`velonotch.exe`.

## Run

Run `velonotch.exe`. Windows displays a User Account Control (UAC) prompt because
VeloNotch requests administrator privileges. If you decline, some features that
need elevation may not be available.

VeloNotch reads `velonotch.toml` from the same directory as the executable. If
the file is missing, it creates a default configuration on first launch. Keep
the file beside the executable and make sure the directory is writable if you
want configuration changes to persist. The included configuration enables
launch at sign-in by default; this can be changed in the app's settings or in
`velonotch.toml`.

The desktop Calendar widget and the notch's Calendar tab show Malaysian public
holidays from the [Malaysia Holiday API](https://malaysia-holiday.dydxsoft.my/api/docs).
Holiday data is fetched in the background and refreshed periodically; no API key
is required. The Calendar tab's small calendar button opens a separate 3-by-4
year view with holidays highlighted; hovering a marked date shows its holiday
and applicable states. The yearly view's arrows switch between this year and
next year.

## GitHub Actions

The workflow in `.github/workflows/build-windows.yml` builds the Windows x64
release when code is pushed to `main` or `master`, and can also be started
manually from the Actions tab. It uploads a ZIP as a workflow artifact. When a
GitHub Release is published, the workflow attaches the ZIP to that release.
