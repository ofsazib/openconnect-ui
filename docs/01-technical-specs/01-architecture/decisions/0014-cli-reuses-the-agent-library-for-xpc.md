# 14. The ocui CLI reuses the Agent library for its Helper link

- Status: accepted
- Date: 2026-11-30

The ocui CLI (crates/cli) depends on the agent library and reaches the Helper through runtime::link::HelperEndpoint, so libxpc's unsafe stays in one module per shipped binary. Rejected: a second platform/xpc.rs in crates/cli; ocui as a second [[bin]] of the agent package. Revisit trigger: the agent library's dependencies make ocui's build or binary size a problem.
