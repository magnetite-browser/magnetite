# DNS

Where website addresses are looked up.

## The setting

Settings → Network → "Use the system's DNS". Off at first. Not synced:
networks differ from device to device.

While it is off, Magnetite looks up addresses as Chromium does by default:
with Chromium's own DNS client, which asks the system's DNS servers itself,
and with Secure DNS in Chromium's "automatic" mode, which switches to DNS
over HTTPS by itself where the system's DNS server is one that offers it.

While it is on, both are left out and every lookup goes to the system's
resolver, as in other apps. What the system does with names then counts
for Magnetite too: its cache, VPNs, the hosts file, resolvers for single
domains and DNS profiles.

- The switch counts at once: Chromium forgets the addresses it has looked
  up when it changes.
- Chromium keeps an address the system answered for up to a minute, and
  forgets them all whenever the network or the system's DNS settings
  change. It cannot be told not to keep them.
- Encrypted Client Hello is off while it is on: it needs the HTTPS records
  only Chromium's own lookups ask for.
- Both are settings of Chromium's whole program, not of a profile: every
  profile, the private space included, looks up the same way.
- Turning it off sets both back to Chromium's own values. Magnetite touches
  them only when the switch changes, so a Secure DNS mode chosen on
  Chromium's settings page (`chrome://settings/security`) stays while the
  switch is off. While it is on, Magnetite sets them again at every start.

## Clearing the cache

Settings → Network → "Clear DNS cache" → "Clear now", with either choice
above. It forgets every address Chromium has looked up, in every profile,
so every site is looked up again when it next connects. The system's own
cache is left as it is.

- A connection that is already open keeps the address it was made to until
  it closes. Magnetite does not close them: that would cancel downloads
  too.
- The button says "Cleared", or "Not cleared" when Chromium refused the
  change.

Chromium has no call that empties its cache of addresses, but it empties it
whenever its DNS configuration changes: the button changes the Secure DNS
mode for a moment and puts back the one that was there. For that moment
lookups follow the other mode. Where Chromium keeps Secure DNS off whatever
the mode (a Windows computer joined to a domain, a computer with machine-wide
browser policies), nothing changes and the cache stays; the button cannot
tell.

## Not built yet

- A DNS over HTTPS server of the user's choice.
- Emptying the cache, and closing only the connections not in use, with
  Chromium's own calls: CEF offers neither, so it needs a change to
  Magnetite's CEF. It would also work where Secure DNS is kept off.

Code: `crates/engine/src/dns.rs`.
