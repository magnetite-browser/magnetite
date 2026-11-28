# Security policy

Security fixes land on the main branch and ship with the next release.
Older releases get no fixes of their own: the newest release is the one to
run. Magnetite looks for it by itself (Settings → About). The released macOS
app, and a Magnetite put there by the Windows installer, install the update.
Any other copy (the Linux tarball, the Windows zip, a build of your own) is
pointed to the release page for a download by hand. A Magnetite installed
from the rpm or deb updates with the system's packages.

## Reporting a vulnerability

Report it privately, not in a public issue:

- **Mail: [security@magnetitebrowser.org](mailto:security@magnetitebrowser.org)**,
  or the repository's "Report a vulnerability" page (Security tab, Advisories).

Please include the affected part (browser, sync server, sync protocol,
importer), the version or commit you tested, steps to reproduce, and the
impact. We will acknowledge the report, keep you updated, and credit you in
the fix unless you prefer not to be named. Please give us a reasonable time
to fix the issue before you disclose it.

## Scope

- In scope: Magnetite's own code: the app, the importers, and the sync
  server with its protocol and cryptography (repository
  magnetite-browser/magnetite-sync).
- Chromium and CEF bugs: report them upstream
  ([Chromium](https://issues.chromium.org),
  [CEF](https://github.com/chromiumembedded/cef/issues)). Magnetite pins a CEF
  version, so upstream fixes reach Magnetite when we update CEF. How soon
  that happens, and where to see the Chromium version of a release:
  `docs/design/security.md`, "Chromium's security fixes". Tell us if a
  release we pin is affected.
- Out of scope: issues that need a development-only switch, such as
  `MAGNETITE_DEVTOOLS_PORT` (ignored by release builds) or `--mock-keychain`.

The rules Magnetite's own code follows are in `docs/design/security.md`.
