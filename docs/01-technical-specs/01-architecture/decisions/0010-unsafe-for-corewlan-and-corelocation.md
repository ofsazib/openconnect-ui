# 10. `unsafe` also for CoreWLAN and CoreLocation

- Status: accepted
- Date: 2026-11-30

## Context

Trusted networks (task 023, FR-AUTO-003) need the current Wi-Fi name (`CWWiFiClient` →
`CWInterface.ssid`), its change events (`CWEventDelegate`), the Location authorization
(`CLLocationManager.authorizationStatus`, `requestWhenInUseAuthorization`) and its change events
(`CLLocationManagerDelegate`). objc2-core-wlan and objc2-core-location 0.3.2 expose these methods
as `unsafe fn`, and a delegate class is declared with `define_class!` and an `unsafe impl` of its
protocol.

## Decision

`unsafe` is also allowed in `crates/agent/src/platform/wifi.rs`: one-call blocks, each with a
`// SAFETY:` comment, for those methods, and the two delegate classes, whose methods only call
`SystemSink::send`. Rejected: polling the SSID on a timer (a timer that runs while nothing
changes, and it still needs the same `unsafe` calls); the dynamic store's
`State:/Network/Interface/<if>/AirPort` key (macOS 14+ redacts the SSID there without Location
access, and the authorization would still need CoreLocation); third-party wrapper crates.

## Consequences

- ADR 0006's module list, as ADRs 0007 and 0009 extended it, now reads "in
  `platform/login_item.rs`, `platform/power.rs`, `platform/ifstats.rs` and `platform/wifi.rs`
  only"; their decisions are otherwise unchanged.
- **Revisit trigger:** objc2-core-wlan / objc2-core-location mark these methods safe (drop the
  `unsafe`).
