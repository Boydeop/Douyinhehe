# Audit implementation and validation

This change addresses the functional findings, performance proposals and refactoring proposals from the audit of commit 64ba7cf.

## Functional behavior

| Finding | Implementation | Regression coverage |
| --- | --- | --- |
| Inherited private MP4 metadata | Disable global, stream and chapter metadata inheritance, then write the sanitized source comment | Probe the actual exported container and streams, including an audio stream with private metadata |
| Translation and TTS callbacks | Hand off results through EditorWorkspace, retaining the originating clip and its import lifetime | Switch clips during both operations and remove/reimport the originating path |
| Subtitles after a trim | Intersect captions with the source interval and rebase their timestamps in a staged SRT | Compare actual burned output frames with an explicitly rebased reference and cover partial intersections |
| Quoted subtitle paths | Escape the option parser and filtergraph parser separately | Render and invoke FFmpeg directly with apostrophes, commas and brackets in paths |
| Recovery racing with active workers | Assign an ownership token, renew a 120-second lease every 10 seconds, recover expired leases and fence stale completion | Recover during another queue worker, expire and reclaim leases, reject stale tokens and migrate an older database |
| Preview time used as source time | Retain the preview's captured trim offset for frame extraction and trim markers, reset it when restoring or switching source | Preview-to-mask handoff and source restoration through Qt |
| Manifest deduplication after input edits | Include video and SRT content hashes in the render identity | Complete a job, modify the SRT at the same path, and import again |
| Anamorphic output | Normalize display pixels before fitting, and set square output SAR in render and extracted frames | Real crop, pad and blur exports with SAR 2:1, including pixel checks of the fitted image |
| Environment-sensitive checks | Use d=0.5 for the synthetic fixture and activate the offscreen window before checking focus | Full pytest suite and the application's UI smoke test |

## Performance and resource use

| Proposal | Implementation | Validation |
| --- | --- | --- |
| Reuse Whisper models | Cache the most recently selected model/device and hold the ASR lock while consuming lazy inference segments | Model construction count, model replacement and concurrent inference test |
| Faster preview encoding | Preview uses veryfast, final exports retain medium | Preset contract test, real render smoke test and local timing below |
| Background manifest hashing | Create and import manifests through Qt workers with file progress and cancellation checked between 1 MiB reads | Exercise the real Qt worker and cancel button, preserve an existing manifest after cancellation |
| Reuse video metadata | Cache at most 128 successful probes by resolved path, size, nanosecond mtime/ctime, inode and selected probe executable | Invalidate after modification and replacement, return independent copies to callers |
| Limit heavy workers | Separate queues with one render worker, one ASR worker and two general workers; serialize direct FFmpeg calls; limit FFmpeg and Whisper CPU threads to two | General I/O completes while render work is blocked, render callbacks remain ordered on the GUI thread |
| Close SQLite connections | Commit or roll back inside a context manager and close the connection in finally | Existing persistence tests, lease migration and concurrent queue tests |

## Structure and diagnostics

| Proposal | Implementation |
| --- | --- |
| Split MainWindow responsibilities | Download, subtitle/TTS, affiliate, publishing, batch, settings and delivery controllers own workflow coordination; MainWindow retains layout, navigation and compatible action entry points |
| Typed clip state | Immutable ClipEditState stores domain values independently of Qt widget indices; legacy dictionary callers remain supported |
| Avoid QWidget.size shadowing | Rename the output selector to output_size_combo |
| Share hashing and safe file publication | Reuse file_sha256 and atomic_write_text; text publication uses unique temporary files on the destination filesystem, flush, fsync, serialized publication and bounded retries for transient Windows sharing failures |
| Retain worker traceback | Write the full redacted traceback as bounded, correlated log records and show a short UI error; serialize in-process log writes |
| Expand checks over the integrated flows | CI installs Qt, runs the UI smoke test, checks 23 application/workflow modules with MyPy and executes the new Qt, media, recovery and runtime tests |

## Local timing

Measured on the Cloud Linux machine with Python 3.12.14, FFmpeg 7.1.5 and a four-CPU quota. The source is a five-second 720×1280 30 fps synthetic test pattern with audio. Both encoder comparisons produce the same 360×640 preview, including a blur mask, brightness adjustment and CTA. Three runs per encoder were alternated. Timing includes the render entry point and output validation.

| Operation | Median |
| --- | --- |
| Preview with medium | 0.917 seconds |
| Preview with veryfast | 0.773 seconds |
| Cold FFprobe request, ten runs | 68.063 milliseconds |
| Cached probe request, ten runs | 0.139 milliseconds |

The preview measurement is about 16% shorter for this synthetic workload. Median output sizes were 273,024 and 269,766 bytes respectively. Representative user footage and real Whisper model/device workloads still need separate measurement before making broader performance claims.

## Validation scope

Local checks cover synthetic FFmpeg exports, offscreen Qt workflows, offline OCR inference, queue persistence, cancellation, atomic file writes and worker scheduling. Whisper lifecycle tests use a deterministic model substitute. Live Douyin, Gemini, Postiz, installed Vietnamese voices and interactive Windows use require their corresponding services, credentials or platform. Windows packaging and frozen-application checks remain in the existing GitHub Actions workflow.

The local completion run passed 110 pytest tests, the 23-module MyPy command configured in CI, Ruff critical checks, compileall, application self-test, UI smoke test, render self-test and offline OCR self-test.
