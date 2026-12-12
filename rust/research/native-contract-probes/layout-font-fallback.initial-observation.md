# Initial font fallback observation

The pre-fix reproduction was observed in the review tool transcript before the media owner changed candidate selection. The first attempt to save a separate `.before.txt` ran after the release executable was rebuilt; that passing output is retained as `layout-font-fallback.repeat-after.txt`, not mislabeled as a regression.

Initial actual command: `.venv/bin/python /tmp/overlay_fallback_review.py`.

Observed original: DejaVu fallback selected; CTA font size 40, text `CTA`, position `(25,577)`, bounds `(25,585,102,615)`, background `(18,578,342,622)`.

Observed native output:

```json
{"error":{"kind":"RuntimeError","message":"Không nạp được font CTA: Unknown file format"}}
```

The same retained probe independently passes against the rebuilt release executable; see `layout-font-fallback.after.txt`.
