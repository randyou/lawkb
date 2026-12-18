# Offline embedding model packs

`lawkb` keeps the deterministic hashing embedder as a no-download baseline. A production multilingual embedding model must be shipped as a verified model pack; model weights are never downloaded implicitly during import or search.

## Pack layout

```text
model-pack/
  embedding-pack.json
  model.onnx
  tokenizer.json
```

`embedding-pack.json` records:

- manifest format version
- stable model ID and model version
- vector dimension and maximum input tokens
- preprocessing and runtime identifiers
- license
- every artifact's relative path, byte size, and SHA-256

`VerifiedEmbeddingPack::load` rejects missing files, symlinks, path traversal, wrong sizes, wrong hashes, duplicate paths, zero dimensions, and incomplete metadata. It derives both a pack-file fingerprint and an embedding identity used in index-generation metadata.

Example:

```json
{
  "format_version": 1,
  "id": "replace-with-selected-model",
  "version": "pinned-version",
  "dimension": 384,
  "max_input_tokens": 512,
  "preprocessing": "declared-preprocessor-v1",
  "runtime": "onnx-cpu",
  "license": "declared-model-license",
  "files": [
    {
      "path": "model.onnx",
      "sha256": "<64 lowercase hex characters>",
      "size": 1
    }
  ]
}
```

## Remaining integration gate

The default workspace does not add an ONNX runtime dependency merely to compile. The next implementation step must select and pin one multilingual model, run the model in the worker, and compare its acceptance-split results with the synthetic hashing baseline. Until that is built and measured, `VAL-03` and `ING-03` remain partial.

