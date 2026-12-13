# Developer helper characterization

Both original runs were executed on 2026-12-11 using the unchanged repository
`.venv/bin/python`, with separate scratch `--output-dir` values under
`/workspace/scratch/devtools-original/` and
`/workspace/scratch/devtools-original-second/`. All three commands exited 0 in
both runs. Original source hashes:

```
15a65aa26e28212ccd4f5c9b81d905b734f3e51763c0c190ee2246d75a80a2f9  scripts/benchmark_history_discovery.py
23cfd6998d87fce0c32e4ad2e8dc388d3ad040e990e4b3195aaf01e614d5fe8a  scripts/benchmark_overlay_queries.py
0a77b5bbbbcbf277009c15f3e2d34b3d3be32b4700bcfa84b10c26737bda6ee5  scripts/benchmark_task_resources.py
e63710651e6c5eeee9d54f5037670b46d1ae427f085eef5407fd11c6854c4a22  scripts/ci_check.py
```

The snapshots retain original measured timings/memory rather than substituting
expected numbers. They characterize result keys, sample counts and stable
workload quantities. Native tests execute fresh native workloads and compare
those contracts. They do not compare the engines' timing, memory, heartbeat,
font-load or progress-signal numbers for equality and are not described as an
exact rust-anything replay gate. Neither the original sources nor the existing
application/unit recordings were edited.
