# Benchmarks

The scaffold has no capture, render or inference workflow to measure. Add a reproducible benchmark recipe alongside the first implementation of each workload. Record the method before collecting a baseline. Use synthetic screenshots and mock inference for repeatable measurements. Measure live inference separately with the provider, region and network conditions documented and a known request budget.

| Workflow | Record |
| --- | --- |
| Cold and warm startup | Time to ready, idle CPU and memory, executable and bundle bytes |
| Capture, encode and buffer | Timing by frame size, peak memory with ten shots, duplicate and eviction costs |
| Mock stream and overlay | Time to first panel update, scroll and paint latency, idle and active CPU, GPU use where measurable |
| Long session | 50 show/hide cycles, memory trend, focus and capture error counts, teardown behavior |

Record raw values and units and summarize the median and p95. Report p99 only with enough samples to support it. Include throughput and errors where applicable. Label RSS as RSS and use OS memory-footprint metrics for physical memory when available. Record cache state, warm-up, hardware, OS, build, inputs and tool and dependency versions. Compare equivalent workloads on equivalent hardware and disclose limitations. Estimates belong in the narrative, separate from measured results.

Use `benchmarks/local/` for unreviewed local output. Store reviewed run data as JSON under `benchmarks/results/` using [the result schema](results/schema.json) and attach a short summary. Store an approved comparable reference in `benchmarks/baselines/` once a baseline exists. Use the [experiment index](experiments/README.md) to track substantial investigations, including unsuccessful ones.
