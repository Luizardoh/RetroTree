# XF40H measurement context

The physical observations concern an XF40H with Rockchip RK3326 and ARM64, running ROCKNIX/AURKNIX. The initial hardware validation documented AURKNIX, Cortex-A35, glibc 2.40, Linux 6.12.79, SDL2 2.32.10, Sway/Wayland, and a 720×720 display. These details were recorded for that initial build and are not assumed for every later measurement.

The initial report is available in [ROCKNIX.md](../../../docs/ROCKNIX.md) and [PROGRESS.md](../../../PROGRESS.md). Later values were supplied in the historical measurement summary. Exact dates, filesystem details, and measured binary hashes were not supplied for these observations and are left blank in the CSVs. The Alpha 6 functional release commit is recorded in PROGRESS.md as `0f6b506bf594aac90b61746c461bc913f2ed2280`; the measured binary was not independently identified by hash.

The first functional version is retained under its reported name. Its exact version is unknown. The Alpha 4 and Alpha 5 memory observations lack a documented workload and measurement procedure. The Alpha 6 memory reading was reported as `VmRSS: 65220 kB`, `VmHWM: 65220 kB`, `VmSwap: 0 kB`, and `Threads: 2`.
