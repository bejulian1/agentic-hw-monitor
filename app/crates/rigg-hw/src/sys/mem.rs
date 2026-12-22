//! Minne fra `/proc/meminfo`. Brukt = MemTotal − MemAvailable (som `free`).
//! `Shmem` står for seg, fordi den ligger i `Cached` men ikke kan frigjøres.

use crate::PreadFile;
use rigg_core::model::MemSample;
use std::path::Path;

pub struct Mem {
    file: Option<PreadFile>,
}

pub fn parse(text: &str) -> MemSample {
    // Ett gjennomløp: den første lesbare verdien for hver nøkkel gjelder.
    const KEYS: [&str; 15] = [
        "MemTotal", "MemFree", "MemAvailable", "Buffers", "Cached", "SwapTotal", "SwapFree", "AnonPages", "Shmem",
        "SReclaimable", "SUnreclaim", "KernelStack", "PageTables", "SecPageTables", "Percpu",
    ];
    let mut values = [None::<f64>; KEYS.len()];
    for (key, rest) in text.lines().filter_map(|l| l.split_once(':')) {
        if let Some(i) = KEYS.iter().position(|k| *k == key)
            && values[i].is_none()
        {
            values[i] = rest.split_whitespace().next().and_then(|v| v.parse().ok());
        }
    }
    let get = |k: &str| KEYS.iter().position(|key| *key == k).and_then(|i| values[i]);
    let total = get("MemTotal");
    let avail = get("MemAvailable");
    let swap_t = get("SwapTotal");
    let swap_f = get("SwapFree");
    MemSample {
        total_kb: total,
        available_kb: avail,
        used_kb: total.zip(avail).map(|(t, a)| t - a),
        free_kb: get("MemFree"),
        buffers_kb: get("Buffers"),
        cached_kb: get("Cached"),
        shmem_kb: get("Shmem"),
        sreclaimable_kb: get("SReclaimable"),
        swap_total_kb: swap_t,
        swap_used_kb: swap_t.zip(swap_f).map(|(t, f)| t - f),
        anon_kb: get("AnonPages"),
        kernel_kb: get("SUnreclaim").zip(get("KernelStack")).zip(get("PageTables")).map(|((a, b), c)| {
            a + b + c + get("Percpu").unwrap_or(0.0) + get("SecPageTables").unwrap_or(0.0)
        }),
    }
}

impl Mem {
    pub fn new(root: &Path) -> Mem {
        Mem { file: PreadFile::open(&root.join("proc/meminfo")).ok() }
    }

    pub fn sample(&mut self) -> MemSample {
        self.file.as_mut().and_then(|f| f.read_once().ok().map(parse)).unwrap_or_default()
    }
}
