# Security Policy

## Supported Versions

The following versions of Pyra are currently supported with security and stability updates.

| Version        | Supported          |
| -------------- | ------------------ |
| >= 0.0.1-beta  | :white_check_mark: |
| < 0.0.1-beta   | :x:                |



## Reporting a Vulnerability

If you discover a security vulnerability, privacy issue, or any behavior that could negatively affect users or the application, please report it responsibly.

### Before Reporting
Please make sure that:
- The issue is reproducible
- You are using the latest supported version of Pyra
- The issue is not caused by external tools, modified builds, or unsupported environments

### How to Report
You can report vulnerabilities through:
- GitHub Issues (for non-sensitive reports)
- Private contact channels (`hamzabellouchcontact@gmail.com`) for sensitive vulnerabilities or exploit details

When reporting, please include:
- Operating system, architecture, and version (Windows / Linux / macOS)
- Pyra version and build type (`portable` or `installer`)
- Steps to reproduce the issue
- Screenshots or logs if available
- A clear explanation of the impact

### Response Policy
Security reports are reviewed as quickly as possible.  
If the issue is confirmed:
- The vulnerability will be investigated and patched
- A fix may be included in the next stable or beta release
- Credit may be given to the reporter if desired

If the report is invalid, incomplete, or not reproducible, it may be closed without action.



## Security Notes

Pyra runs locally on the user's desktop using native OS APIs and Tauri v2, without external backend servers or telemetry services.

Key system components used by Pyra include:
- **Media controls & audio metering:** Windows SMTC & WASAPI Loopback (in-memory only, never recorded), MPRIS on Linux, and AppleScript/native media integration on macOS
- **Local tools:** Native screenshot, screen color picker, and built-in OCR (such as Windows OCR)
- **Update checker:** User-initiated requests to GitHub Releases (`https://api.github.com/repos/hamzabellouch/pyra/releases/latest`) using the OS `curl` (or `wget` fallback on Unix)

Users are strongly encouraged to download Pyra only from the official GitHub Releases page and verify downloads using `SHA256SUMS.txt`.
