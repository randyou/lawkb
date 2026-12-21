# Search evidence development probes

These fictional archive rules cover three boundaries. The title matcher must
leave everyday uses of “法律适用” in the subject of a question. A location
answer must be supported for the requested activity. A candidate that discusses
the topic provides no evidence for a claim about a different actor or action
or for a requested detail absent from the text.

Run with an extracted BGE-enabled community package. The CLI override makes
it possible to use the same worker, model and runtime with two CLI builds.

```powershell
python tools/test_claim_direction_dev.py --package $package --fixtures wave32-development --cli $cli --policy $policy --output $report
```

The runner requires the BGE fingerprint and a fresh workspace. A supported
query must return sufficient evidence and rank the expected article first.
An unsupported query must return insufficient evidence with its related
article still present in the candidate list.

The 21 cases include paired location and floor questions. They also test
whether a clause allowing comments while excluding voters answers an open
question, rejects a claim of voting permission, and supports the separate
permission to comment.

The appointment actor/action and missing map location/fee cases are
diagnostics for broader evidence support. The report retains their expected
judgments and shows each failure. The runner returns exit code 1 if any
probe fails, including a diagnostic. Review the individual results for a
change limited to title recognition, locations or claim direction.
