# macOS memory benchmark

Sampled on December 5, 2026 on an Apple Silicon Mac (`Mac16,10`, 16 GiB, macOS 15.8.3). Each row is the median of five physical-footprint readings from macOS `footprint`, in MiB.

| Application | Workload | Median | Range |
| --- | --- | ---: | ---: |
| Trend Wave 0.2.11 | One window, AAC playback from the local library | 30.2 | 30.2–30.3 |
| Trend Wave 0.2.10 | Same local AAC playback | 28.6 | 28.5–28.6 |
| Google Chrome 158.0.8127.108 | Clean profile, one page playing the same AAC file via localhost | 260.8 | 257.7–266.6 |

Both players used the same four-minute synthetic AAC file. Chrome totals sum the browser and its live child processes, including renderers, the GPU process and utilities. The Trend Wave rows are one process each. These are separate short samples from one machine. They describe file playback on macOS and do not measure Spotify, YouTube, or Windows memory use.

The disk-backed audio change in 0.2.11 targets a different workload from the table: playing or importing online audio. Older versions could keep a full download of up to 48 MiB per request in the process heap. The new path copies bounded downloads to temporary files and decodes from those files. The benchmark above does not quantify the savings for long network downloads. A separate inspection of a previously used 0.2.10 window on this Mac reported 53.9 MiB, including about 16 MiB in IOSurface allocations. That session was not the controlled playback sample.

## Reproduce

1. Create a four-minute synthetic AAC file. Open it as a saved track in Trend Wave or through a minimal local page with an HTML audio element in a clean browser profile.
   ```sh
   ffmpeg -f lavfi -i 'sine=frequency=440:sample_rate=44100:duration=240' \
     -af volume=0 -c:a aac -b:a 128k bench.m4a
   ```
2. Start playback, keep one application window open and take five physical-footprint samples while it plays. Add the live helper processes to the browser samples.
   ```sh
   footprint --noCategories --format bytes APP_PID
   ```
3. Divide bytes by 1,048,576 and report the median. Record software versions and whether extensions, additional tabs, downloads, or other workloads were active.
