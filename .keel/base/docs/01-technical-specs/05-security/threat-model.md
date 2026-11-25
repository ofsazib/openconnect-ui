# Threat model — OpenConnect UI

One page, written at `/keel-init` and updated by any task that adds an entry point, a data store,
an integration or a role. The reviewer checks a `security_sensitive` task against it.

## Assets

<What must not leak, be changed or be lost: e.g. credentials, personal data, money, tenant data.>

## Actors and trust boundaries

<Anonymous visitor, signed-in user per role, admin, other tenant, integration/webhook sender, operator.
Where data crosses a boundary: browser/app → API, API → database, API → third parties, jobs.>

## Entry points

<Public routes, admin routes, webhooks, file uploads, deep links, queues, CLIs.>

## Top threats (STRIDE) and the control for each

| Threat | Where | Control (invariant, standard or test) |
|---|---|---|
| Spoofing | sign-in, tokens | <…> |
| Tampering | inputs, uploads | validate-at-boundary |
| Repudiation | admin actions | <audit trail?> |
| Information disclosure | logs, errors, other tenants | no-pii-in-logs |
| Denial of service | public endpoints | <…> |
| Elevation of privilege | every entry point | authz-deny-by-default |

## Accepted risks

<Each with a reason and an owner, or "none".>
