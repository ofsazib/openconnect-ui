# 031 — process and wording fixes, round 4

Review: [031-log-rev-r4.md](031-log-rev-r4.md) (scoped, FAIL on `[wording]` findings only). Reviewed HEAD c1e1b59.

## Wording edits applied (exact replacement text from the review)

| finding | file                                                     | change                                                                                                                                                                                                                          |
| ------- | -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1      | task doc §8 Known limit 22                               | `Fix Round 4 P6 / P7 (2776 rows)` → `Fix Round 4 P6 / P7 (2623 and 98 rows; the file has 2777)`                                                                                                                                 |
| F2      | `docs/01-technical-specs/05-security/threat-model.md:55` | `and the bytes after a non-printable byte that ends a passing run are` → ``and bytes holding no `/` that continue a passing run past a non-printable byte (`/tmp\x01evil`) are``                                                |
| F2      | task doc §8 Known limit 18                               | ``the bytes after a run that passes (`/tmp\x01evil` passes by libopenconnect's `/tmp` row)`` → ``bytes holding no `/` after a run that passes (`/tmp\x01evil` passes by libopenconnect's `/tmp` row; `/tmp\x01/x` is refused)`` |

## Claims list (`node scripts/claims-scan.mjs`, exit 0) for the changed lines

| line                                                                          | cleared by                                                                                                 |
| ----------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| threat-model.md:55-56 (bytes holding no `/` after a passing run are not seen) | review r4 F2 probe: `"/var/tmp\x01/x"` exits 1 on `/x`, four sibling shapes refused; `/tmp\x01evil` passes |
| task doc :164 (KL18)                                                          | same probe (review r4 F2)                                                                                  |
| task doc :168 (KL22 row counts)                                               | review r4 F1 count: 2777 rows = 56 at 92b0e43 + 2721 new; 2623 P6 + 98 P7                                  |

## Notes recorded as Known limits (guard / secret notes are never accepted silently)

- N1 (defer, guard) → task doc Known limit 23; needs a task.
- N2 (accept, guard) → Known limit 24.
- N3 (accept, secret) → Known limit 25.
- N4 (accept) — `nosemgrep args-os` at `cli.rs:196` is justified (argv[0] only names the program in clap's messages).
