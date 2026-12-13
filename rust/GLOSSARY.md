# Domain glossary

Proposed Rust names; preserve these meanings across modules.

| Original term | Meaning | Rust name |
|---|---|---|
| Source / nguồn | Licensed or user-owned source record and download origin | `SourceRecord`, `SourceUrl` |
| Clip | A local video plus its independent edit state | `Clip`, `ClipEditState` |
| Project | Ordered clips, references, settings and output directory | `ProjectDocument` |
| Current / saving / saved | Detached revisions that prevent losing edits during save | `ProjectVersions`, `ProjectSnapshot` |
| FrameContext | Source/edit/geometry identity of a captured frame | `FrameContext` |
| Mask | Normalized region on the fitted output canvas | `MaskRegion` |
| CTA | Full fitted affiliate/source text panel; never silent truncation | `CtaStyle`, `CtaLayout` |
| Video geometry | Storage size, SAR, counterclockwise rotation and display bounds/aspect | `VideoGeometry` |
| AssetRef | Verified content fingerprint and canonical local asset path | `AssetRef` |
| BatchItem / manifest | Validated local render instructions from CSV/JSON | `BatchItem`, `Manifest` |
| Render job | Persistent local queue entry with retry/recovery state | `RenderJob` |
| PublishRequest / submission | Frozen upload/schedule request and persistent deduplication identity | `PublishRequest`, `Submission` |
| Receipt | Observed remote response, including uncertain outcomes | `PublishReceipt` |
| Latest request | UI-thread generation guard rejecting obsolete completions | `LatestRequest` |
| Task / job | Bounded background operation with progress/cancel/partial-result semantics | `TaskRecord`, `TaskResult` |
| Metrics | Manual views/clicks/orders/commission using the original rounding | `Metrics` |
| Campaign report | CSV aggregation using Decimal half-up group rounding | `CampaignReport`, `CampaignResult` |
| Front door | Temporary Rust entry point with measured original-app fallback | `rust/app` |
| Lift | Proven removal of original application fallback/bindings | `app lift` |
