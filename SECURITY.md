# Security policy

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Use GitHub's
[private vulnerability reporting](../../security/advisories/new) for this repository
and include steps to reproduce, the affected version and the impact you see.

You can expect an acknowledgement within a few days. Fixes are released as a new version
and credited to the reporter unless you prefer otherwise.

## Scope

In scope: the Starlight application code in this repository (IPC between pages and the
browser, downloads handling, file access, the blocking logic, local data handling).

Out of scope: vulnerabilities in the WebView2 / Chromium engine (report them to Microsoft),
in Windows, or in websites you visit.

## Supported versions

Only the latest release receives security fixes.
