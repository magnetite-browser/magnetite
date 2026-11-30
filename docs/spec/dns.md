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
- Both are settings of Chromium's whole program, not of a profile: every
  profile, the private space included, looks up the same way.

## Clearing the cache

Settings → Network → "Clear DNS cache" → "Clear now", with either choice
above. It forgets every address Chromium has looked up, in every profile,
and closes Chromium's open connections: an open connection keeps the
address it was made to. Every site is looked up again with its next
request. A request under way at that moment fails, so a page that is
loading may need a reload. The system's own cache is left as it is.

Chromium has no call that empties its cache of addresses, but it empties it
whenever its DNS configuration changes: the button changes the Secure DNS
mode for a moment and sets it back.

## Not built yet

- A DNS over HTTPS server of the user's choice.

Code: `crates/engine/src/dns.rs`.
