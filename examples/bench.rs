use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use local_voice::abi::{
    OnlineModel, OnlineRecognizer, Recognizer, Sherpa, SpeakerExtractor, Vad, SAMPLE_RATE,
};
use local_voice::audio::{read_wav, to_target_rate, StreamResampler, TARGET_RATE};
use local_voice::chunker;
use local_voice::dictionary::Dictionary;
use local_voice::dsp::{self, HighPass, Params, Scratch as DspScratch};
use local_voice::models::{Role, Store};
use local_voice::rewrite::{self, PolishOptions};

struct CountingAlloc;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(new_size, Ordering::Relaxed);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn speech_like(seconds: f32, rate: u32) -> Vec<f32> {
    let n = (seconds * rate as f32) as usize;
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    (0..n)
        .map(|i| {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            let noise = ((state >> 11) as f32 / 9007199254740992.0) - 1.0;
            let t = i as f32 / rate as f32;
            let speech = (2.0 * std::f32::consts::PI * 300.0 * t).sin()
                * 0.08
                * (0.5 + 0.5 * (2.0 * std::f32::consts::PI * 1.5 * t).sin()).max(0.0);
            noise * 0.0005 + speech
        })
        .collect()
}

/// A long recording with alternating speech bursts and pauses, so the 28 s
/// splitter's quietest-point search has pauses to find.
fn long_recording(seconds: f32, rate: u32) -> Vec<f32> {
    let n = (seconds * rate as f32) as usize;
    let mut out = Vec::with_capacity(n);
    let mut state = 0x1234_5678_9abc_def0u64;
    let mut t = 0.0f32;
    while out.len() < n {
        let speak = ((t as u32 / 4) % 2) == 0;
        for _ in 0..(rate / 2) {
            if out.len() >= n {
                break;
            }
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            let noise = ((state >> 11) as f32 / 9007199254740992.0) - 1.0;
            let value = if speak {
                (2.0 * std::f32::consts::PI * 300.0 * t).sin() * 0.06 + noise * 0.001
            } else {
                noise * 0.0002
            };
            out.push(value);
            t += 1.0 / rate as f32;
        }
    }
    out
}

fn bench(name: &str, iters: usize, mut f: impl FnMut()) {
    f();
    ALLOCS.store(0, Ordering::Relaxed);
    BYTES.store(0, Ordering::Relaxed);
    let start = Instant::now();
    for _ in 0..iters {
        f();
    }
    let elapsed = start.elapsed();
    let allocs = ALLOCS.load(Ordering::Relaxed);
    let bytes = BYTES.load(Ordering::Relaxed);
    println!(
        "{name:<34} {:>8.3} ms/iter  {:>6.1} alloc/iter  {:>8.1} KB/iter",
        elapsed.as_secs_f64() * 1000.0 / iters as f64,
        allocs as f64 / iters as f64,
        bytes as f64 / 1024.0 / iters as f64
    );
}

fn bench_with_audio_seconds(name: &str, audio_seconds: f64, iters: usize, mut f: impl FnMut()) {
    f();
    ALLOCS.store(0, Ordering::Relaxed);
    BYTES.store(0, Ordering::Relaxed);
    let start = Instant::now();
    for _ in 0..iters {
        f();
    }
    let elapsed = start.elapsed();
    let ms = elapsed.as_secs_f64() * 1000.0 / iters as f64;
    let realtime = audio_seconds * 1000.0 / ms;
    let allocs = ALLOCS.load(Ordering::Relaxed) as f64 / iters as f64;
    println!(
        "{name:<34} {:>8.1} ms/iter  {:>6.1}x realtime  {:>6.1} alloc/iter  (audio {audio_seconds:.1}s)",
        ms, realtime, allocs
    );
}

fn store_and_long_audio() -> Option<(Store, Vec<f32>, String)> {
    let store = Store::resolve(None).ok()?;
    let path = store.home().join("long.wav");
    if path.is_file() {
        if let Ok(clip) = read_wav(&path) {
            let samples = to_target_rate(clip);
            return Some((store, samples, "long.wav".to_string()));
        }
    }
    let samples = long_recording(180.0, TARGET_RATE);
    Some((store, samples, "synthetic 180s".to_string()))
}

fn bench_long_recording() {
    let Some((_store, samples, label)) = store_and_long_audio() else {
        println!("skipping long-recording scenarios: no data directory");
        return;
    };
    let seconds = samples.len() as f64 / TARGET_RATE as f64;
    println!("-- long recording ({label}, {seconds:.1}s) --");
    bench("chunker::split long", 20, || {
        let spans = chunker::split(black_box(&samples), TARGET_RATE as usize);
        black_box(spans.len());
    });
    let spans = chunker::split(&samples, TARGET_RATE as usize);
    println!("   spans: {} (first {:?})", spans.len(), spans.first());
    let mut scratch = DspScratch::default();
    let params = Params::default();
    bench_with_audio_seconds("long split + dsp clean", seconds, 3, || {
        let spans = chunker::split(black_box(&samples), TARGET_RATE as usize);
        for span in spans {
            let window = &samples[span.start..span.end];
            dsp::process_file_with_scratch(window, TARGET_RATE, &params, &mut scratch);
            black_box(scratch.cleaned().len());
        }
    });
}

fn streaming_audio(store: &Store) -> Option<(Vec<f32>, String)> {
    for name in ["sample.wav", "long.wav"] {
        let path = store.home().join(name);
        if path.is_file() {
            if let Ok(clip) = read_wav(&path) {
                let samples = to_target_rate(clip);
                let seconds = samples.len() as f64 / TARGET_RATE as f64;
                if (3.0..=60.0).contains(&seconds) {
                    return Some((samples, name.to_string()));
                }
            }
        }
    }
    let samples = long_recording(12.0, TARGET_RATE);
    Some((samples, "synthetic 12s".to_string()))
}

fn bench_streaming_decode() {
    let Ok(store) = Store::resolve(None) else {
        println!("skipping streaming decode: no data directory");
        return;
    };
    if !store.ready_for_streaming() {
        println!("skipping streaming decode: X-ASR model not installed");
        return;
    }
    let Ok(lib_dir) = local_voice::abi::resolve_lib_dir(None) else {
        println!("skipping streaming decode: sherpa runtime not found");
        return;
    };
    let Ok(sherpa) = Sherpa::shared(&lib_dir) else {
        println!("skipping streaming decode: cannot load sherpa runtime");
        return;
    };
    let (encoder, decoder, joiner, tokens) = match (
        store.require(Role::StreamEncoder),
        store.require(Role::StreamDecoder),
        store.require(Role::StreamJoiner),
        store.require(Role::StreamTokens),
    ) {
        (Ok(a), Ok(b), Ok(c), Ok(d)) => (a, b, c, d),
        _ => {
            println!("skipping streaming decode: incomplete X-ASR model files");
            return;
        }
    };
    let Some((samples, label)) = streaming_audio(&store) else {
        return;
    };
    let seconds = samples.len() as f64 / TARGET_RATE as f64;
    println!("-- continuous streaming decode ({label}, {seconds:.1}s) --");
    let model = OnlineModel {
        encoder: &encoder,
        decoder: &decoder,
        joiner: &joiner,
        tokens: &tokens,
    };
    let threads = local_voice::pipeline::default_threads();
    let vocab = if store.ready_for_hotwords() {
        store.ensure_bpe_vocab().ok().flatten()
    } else {
        None
    };
    let mode = if vocab.is_some() {
        "modified_beam_search"
    } else {
        "greedy_search"
    };
    println!("   decoding: {mode}, threads: {threads}");
    let recognizer =
        match OnlineRecognizer::with_hotwords(&sherpa, &model, threads, vocab.as_deref(), 1.5) {
            Ok(r) => r,
            Err(error) => {
                println!("skipping streaming decode: {error:#}");
                return;
            }
        };
    let params = Params::default();
    let mut final_len = 0usize;
    let mut chunks = 0usize;
    bench_with_audio_seconds("streaming decode (filtered)", seconds, 3, || {
        let mut hp = HighPass::new(TARGET_RATE, params.high_pass_hz);
        let stream = recognizer.create_stream().expect("x-asr stream");
        let mut fed = 0usize;
        let mut chunk_count = 0usize;
        let mut filtered = Vec::new();
        while fed < samples.len() {
            // The app feeds 30 ms blocks for the first 1.6 s, then 40 ms.
            let size = if fed < TARGET_RATE as usize * 1600 / 1000 {
                TARGET_RATE as usize * 30 / 1000
            } else {
                TARGET_RATE as usize * 40 / 1000
            };
            let end = (fed + size).min(samples.len());
            hp.process_into(&samples[fed..end], &mut filtered);
            stream.accept(&filtered, TARGET_RATE as i32);
            stream.decode_ready();
            let _ = stream.text();
            fed = end;
            chunk_count += 1;
        }
        let tail = vec![0.0f32; TARGET_RATE as usize / 2];
        stream.accept(&tail, TARGET_RATE as i32);
        stream.finish();
        final_len = stream.text().chars().count();
        chunks = chunk_count;
    });
    println!("   chunks: {chunks}, final chars: {final_len}");
}

fn load_final(
    sherpa: &std::sync::Arc<Sherpa>,
    store: &Store,
    threads: i32,
) -> anyhow::Result<(Recognizer, Vad, SpeakerExtractor)> {
    let model = store.require(Role::AsrModel)?;
    let tokens = store.require(Role::AsrTokens)?;
    let vad_path = store.require(Role::Vad)?;
    let speaker_path = store.require(Role::Speaker)?;
    let recognizer = Recognizer::new(sherpa, &model, &tokens, Some("zh"), threads)?;
    let vad = Vad::new(sherpa, &vad_path, local_voice::pipeline::VAD_PARAMS)?;
    let speaker = SpeakerExtractor::new(sherpa, &speaker_path)?;
    Ok((recognizer, vad, speaker))
}

fn load_streaming(
    sherpa: &std::sync::Arc<Sherpa>,
    store: &Store,
    threads: i32,
) -> anyhow::Result<OnlineRecognizer> {
    let vocab = store.ensure_bpe_vocab().ok().flatten();
    let encoder = store.require(Role::StreamEncoder)?;
    let decoder = store.require(Role::StreamDecoder)?;
    let joiner = store.require(Role::StreamJoiner)?;
    let tokens = store.require(Role::StreamTokens)?;
    let model = OnlineModel {
        encoder: &encoder,
        decoder: &decoder,
        joiner: &joiner,
        tokens: &tokens,
    };
    OnlineRecognizer::with_hotwords(sherpa, &model, threads, vocab.as_deref(), 1.5)
}

fn bench_cold_start() {
    let Ok(store) = Store::resolve(None) else {
        println!("skipping cold start: no data directory");
        return;
    };
    let Ok(lib_dir) = local_voice::abi::resolve_lib_dir(None) else {
        println!("skipping cold start: sherpa runtime not found");
        return;
    };
    let Ok(sherpa) = Sherpa::shared(&lib_dir) else {
        println!("skipping cold start: cannot load sherpa runtime");
        return;
    };
    if !store.ready_for_dictation(true, true) {
        println!("skipping cold start: dictation models not installed");
        return;
    }
    let Ok(sample) = read_wav(&store.home().join("sample.wav")) else {
        return;
    };
    let samples = to_target_rate(sample);
    let threads = local_voice::pipeline::default_threads();
    println!("-- cold start model loading --");
    let mut min_ms = f64::MAX;
    for _ in 0..2 {
        let start = Instant::now();
        let loaded = (|| -> anyhow::Result<_> {
            let online = load_streaming(&sherpa, &store, threads)?;
            let final_parts = load_final(&sherpa, &store, threads)?;
            Ok((online, final_parts))
        })();
        if let Ok(loaded) = loaded {
            min_ms = min_ms.min(start.elapsed().as_secs_f64() * 1000.0);
            drop(loaded);
        } else {
            println!("skipping cold start: sequential load failed");
            return;
        }
    }
    println!(
        "{name:<34} {min_ms:>8.1} ms (fastest of 2 rounds)",
        name = "load sequential"
    );
    let mut best = f64::MAX;
    for round in 0..3 {
        let start = Instant::now();
        let loaded = std::thread::scope(|scope| {
            let handle = scope.spawn(|| load_streaming(&sherpa, &store, threads));
            let final_parts = load_final(&sherpa, &store, threads);
            (handle.join().expect("streaming load thread"), final_parts)
        });
        let Ok((online, (recognizer, _vad, _speaker))) =
            (|| -> anyhow::Result<_> { Ok((loaded.0?, loaded.1?)) })()
        else {
            println!("skipping cold start: parallel load failed");
            return;
        };
        best = best.min(start.elapsed().as_secs_f64() * 1000.0);
        if round == 0 {
            let offline_len = recognizer
                .transcribe(&samples, SAMPLE_RATE)
                .map(|r| r.text.chars().count())
                .unwrap_or(0);
            let stream = online.create_stream().expect("online stream");
            for chunk in samples.chunks(3_200) {
                stream.accept(chunk, SAMPLE_RATE);
                stream.decode_ready();
            }
            stream.finish();
            println!(
                "   parallel validation: offline chars={offline_len} online chars={}",
                stream.text().chars().count()
            );
        }
        drop((online, recognizer, _vad, _speaker));
    }
    println!(
        "{name:<34} {best:>8.1} ms (fastest of 3 rounds)",
        name = "load parallel"
    );
    let speedup = if best > 0.0 { min_ms / best } else { 1.0 };
    println!("   parallel speedup: {speedup:.2}x");
}

fn bench_streaming_feed_only() {
    let samples = long_recording(30.0, TARGET_RATE);
    let seconds = samples.len() as f64 / TARGET_RATE as f64;
    println!("-- streaming feed path (synthetic {seconds:.1}s) --");
    let params = Params::default();
    let mut hp = HighPass::new(TARGET_RATE, params.high_pass_hz);
    let mut filtered = Vec::new();
    let chunks: Vec<Vec<f32>> = samples
        .chunks(TARGET_RATE as usize * 40 / 1000)
        .map(|c| c.to_vec())
        .collect();
    bench_with_audio_seconds("stream filter + 40ms blocks", seconds, 100, || {
        hp = HighPass::new(TARGET_RATE, params.high_pass_hz);
        for chunk in &chunks {
            hp.process_into(black_box(chunk), &mut filtered);
            black_box(filtered.len());
        }
    });
}

fn main() {
    let clip = speech_like(5.0, TARGET_RATE);
    let params = Params::default();
    bench("dsp::process_file 5s", 1000, || {
        let out = dsp::process_file(black_box(&clip), TARGET_RATE, &params).0;
        black_box(out);
    });
    let mut scratch = DspScratch::default();
    bench("dsp::process_file scratch 5s", 1000, || {
        dsp::process_file_with_scratch(black_box(&clip), TARGET_RATE, &params, &mut scratch);
        black_box(scratch.cleaned().len());
    });
    bench("dsp::energy::analyze 5s", 3000, || {
        let a = dsp::analyze(black_box(&clip), TARGET_RATE);
        black_box(a);
    });
    let mut resampler = StreamResampler::new(48_000, TARGET_RATE);
    let raw: Vec<f32> = (0..9600).map(|i| ((i % 480) as f32) * 1e-4).collect();
    let mut out = Vec::new();
    bench("StreamResampler 10s@48k", 200, || {
        for _ in 0..100 {
            resampler.push_into(black_box(&raw), &mut out);
            black_box(out.len());
        }
    });
    let dict = Dictionary::default();
    let options = PolishOptions::default();
    let text = "今天下午三点半在会议室讨论一下这个项目的进展和下一步计划";
    bench("rewrite::polish final", 10000, || {
        let s = rewrite::polish(black_box(text), &dict, &options);
        black_box(s);
    });

    bench_long_recording();
    bench_streaming_feed_only();
    bench_streaming_decode();
    bench_cold_start();
}
