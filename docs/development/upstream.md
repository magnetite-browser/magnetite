# Upstream issues

Bugs in CEF or Chromium that affect Magnetite, what they cost us and how we
work around them. Once the repository is public, each gets a tracking issue
in our own tracker that links the upstream one; tick it off here when it
exists.

| Upstream | Effect in Magnetite | Workaround | Our issue |
|---|---|---|---|

None is open now. The last one, [CEF #4350](https://github.com/chromiumembedded/cef/issues/4350)
(extension popups opened 2 s late), is fixed in CEF 160.

When CEF ships a fix, update `cef` in `Cargo.toml`, check the effect is gone,
and close our issue.
