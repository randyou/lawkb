# Claim direction development probes

This fictional club rulebook and its 32 probes are available for tuning.
They contain no real legislation. Keep these results separate from independent
acceptance scores. Each article has a supported query and at least one
unsupported query. A request for a provision that grants, bans or requires
an action needs affirmative support for that particular claim. An open
question can be answered by a provision that denies the action.

Run from the repository root with an extracted community package:

```powershell
python tools/test_claim_direction_dev.py --package $package
python tools/test_claim_direction_dev.py --package $package --cli $cli --policy $policy
```

The script creates a temporary workspace, imports the rulebook and checks
the BGE fingerprint. A supported case requires sufficient evidence and the
correct first article. An unsupported case requires insufficient evidence
even if related articles appear. The article column for those cases identifies
the distractor, not a required result. Use `--output` to record a JSON
report. Any failed probe produces exit code 1.

The Windows community.3 baseline passed 14 of 15 supported cases and none
of the 17 unsupported cases. The sole supported miss, `room-open`, ranked
the right article first but marked evidence insufficient.
