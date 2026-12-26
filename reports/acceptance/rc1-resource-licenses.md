# RC1 model and runtime notice review

2026-12-21 · Community build `9dbfc74` · **Evidence collected. Redistribution approval pending.**

The [community.3 download audit](community-release-0.1.0-community.3.md)
identifies the hosted inputs. The [notice supplement](../../docs/licenses/bge-onnxruntime-1.31.0.md)
contains model attribution, MIT terms, and the complete Microsoft license
and third-party notices. This review covers the selected model and native
runtime. It does not certify the full Rust dependency graph or legal datasets.

See the [community.7 resource audit](rc1-license-audit.md) for updated attribution, source availability and approval records. This community.3 report is historical.

## Model

The [BAAI base model card](https://huggingface.co/BAAI/bge-small-zh-v1.5)
and [Qdrant conversion at 46fbe35](https://huggingface.co/Qdrant/bge-small-zh-v1.5/tree/46fbe35fd4374a00fee7de77dfddaeb6dd6a2c59)
both identify MIT. The shipped bytes come from Qdrant. The pinned tree
contains no separate license file. Its short README supplies license metadata.
The [FlagEmbedding code license](https://github.com/FlagOpen/FlagEmbedding/blob/master/LICENSE)
names a code copyright holder. We have no evidence that this line also
identifies the holder for the model export or tokenizer.

All five files in each downloaded Windows ZIP, macOS tar and Linux tar
matched the byte lengths and SHA-256 pins in
[`BGE_FILES`](../../tools/prepare_linux_release_resources.py).
The only filename change was `model_optimized.onnx` to `model.onnx`.

| Packaged file | SHA-256 |
|---|---|
| model.onnx | `1294ea4b6331115a353d81f96b85e8c8d7fdcc284453d5b2fab5b016230aad38` |
| config.json | `9088751d39abbf86ec3d19ffca92ad62ad19075f7e59712e6c71217fa125d1d3` |
| special_tokens_map.json | `b6d346be366a7d1d48332dbc9fdf3bf8960b5d879522b7799ddba59e76237ee3` |
| tokenizer.json | `48cea5d44424912a6fd1ea647bf4fe50b55ab8b1e5879c3275f80e339e8fae26` |
| tokenizer_config.json | `e6f3b96db926a37d4039995fbf5ad17de158dfb8f6343d607e4dbaad18d75f5a` |

## ONNX Runtime CPU

The three archives matched the [Microsoft release](https://github.com/microsoft/onnxruntime/releases/tag/v1.31.0)
asset digests returned by the [release API](https://api.github.com/repos/microsoft/onnxruntime/releases/tags/v1.31.0)
and the three resource preparation scripts.

| Original archive | SHA-256 |
|---|---|
| onnxruntime-win-x64-1.31.0.zip | `3958d8a44984160692c1b4ffd0de3cb48f8c39f9d34bb31e433db06e30b82195` |
| onnxruntime-osx-arm64-1.31.0.tgz | `1031b36dd3bdaa8d976a6130d9cf2a05e9be320b93ae804f8427b91dc3432afc` |
| onnxruntime-linux-x64-1.31.0.tgz | `cc5c72baf5ae5c8238a6841f0897227be2d02826b9cf98eaf02fdefaeeb03a57` |

All three archives report commit `402979ac1bef89dcd55add41eaa7277c407599eb`.
After converting CRLF to LF, the original UTF-8 text hashes agree across platforms.

| Archive member | LF-normalized SHA-256 |
|---|---|
| [LICENSE](https://github.com/microsoft/onnxruntime/blob/v1.31.0/LICENSE) | `2f07c72751aed99790b8a4869cf2311df85a860b22ded05fa22803587a48922c` |
| [ThirdPartyNotices.txt](https://github.com/microsoft/onnxruntime/blob/v1.31.0/ThirdPartyNotices.txt) | `143764b952fdb1a7c69ce653bfba74a7744d6a8a573bfb73e235fba356c83de3` |

## Before public distribution

1. Record the reviewer's decision on the model, conversion and tokenizer
   attribution, including whether further upstream notices are needed.
   The supplement avoids assigning the code copyright line to these assets.
2. Review the bundled third-party terms for any applicable additional
   obligations. Record the reviewer, date, scope and disposition.
3. Verify the final release packages include the supplement. The original
   community.3 build predates it. Compare the two enclosed Microsoft texts
   with the normalized hashes above. Recheck the sources if a pin changes.
