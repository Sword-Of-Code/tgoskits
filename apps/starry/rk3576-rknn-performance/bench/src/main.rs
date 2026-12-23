//! Runs one RKNN model in a single process and reports latency, throughput,
//! output hash and per-run timing, so single and concurrent runs compare.

use std::{
    env,
    ffi::{CString, c_char, c_int, c_void},
    mem::size_of,
    path::PathBuf,
    process::exit,
    slice,
};

type Context = u64;

const SUCC: i32 = 0;
const QUERY_IN_OUT_NUM: c_int = 0;
const QUERY_INPUT_ATTR: c_int = 1;
const QUERY_OUTPUT_ATTR: c_int = 2;
const QUERY_PERF_RUN: c_int = 4;
const QUERY_SDK_VERSION: c_int = 5;
const CLOCK_MONOTONIC: c_int = 1;
const RTLD_NOW: c_int = 2;

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

unsafe extern "C" {
    fn clock_gettime(clock: c_int, tp: *mut Timespec) -> c_int;
}

type Init = unsafe extern "C" fn(*mut Context, *mut c_void, u32, u32, *mut c_void) -> i32;
type SetCoreMask = unsafe extern "C" fn(Context, c_int) -> i32;
type Query = unsafe extern "C" fn(Context, c_int, *mut c_void, u32) -> i32;
type InputsSet = unsafe extern "C" fn(Context, u32, *mut Input) -> i32;
type Run = unsafe extern "C" fn(Context, *mut c_void) -> i32;
type OutputsGet = unsafe extern "C" fn(Context, u32, *mut Output, *mut c_void) -> i32;
type OutputsRelease = unsafe extern "C" fn(Context, u32, *mut Output) -> i32;
type Destroy = unsafe extern "C" fn(Context) -> i32;

struct Runtime {
    init: Init,
    set_core_mask: SetCoreMask,
    query: Query,
    inputs_set: InputsSet,
    run: Run,
    outputs_get: OutputsGet,
    outputs_release: OutputsRelease,
    destroy: Destroy,
}

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}

#[repr(C)]
struct InputOutputNum {
    n_input: u32,
    n_output: u32,
}

/// Mirrors `rknn_tensor_attr` of RKNN-Toolkit2 v2.3.2.
#[repr(C)]
#[derive(Debug)]
struct TensorAttr {
    index: u32,
    n_dims: u32,
    dims: [u32; 16],
    name: [u8; 256],
    n_elems: u32,
    size: u32,
    fmt: u32,
    dtype: u32,
    qnt_type: u32,
    fl: i8,
    zp: i32,
    scale: f32,
    w_stride: u32,
    size_with_stride: u32,
    pass_through: u8,
    h_stride: u32,
}

#[repr(C)]
#[derive(Debug)]
struct Input {
    index: u32,
    buf: *mut c_void,
    size: u32,
    pass_through: u8,
    dtype: u32,
    fmt: u32,
}

#[repr(C)]
#[derive(Debug)]
struct Output {
    want_float: u8,
    is_prealloc: u8,
    index: u32,
    buf: *mut c_void,
    size: u32,
}

#[repr(C)]
struct PerfRun {
    run_duration: i64,
}

#[repr(C)]
struct SdkVersion {
    api_version: [u8; 256],
    drv_version: [u8; 256],
}

struct Args {
    model: PathBuf,
    lib: String,
    runs: usize,
    warmup: usize,
    core: c_int,
    expect: Option<String>,
    label: String,
    trace: bool,
}

/// One inference; times are CLOCK_MONOTONIC nanoseconds shared by all processes.
struct Sample {
    start: u64,
    submitted: u64,
    done: u64,
    end: u64,
    npu: u64,
    hash: u64,
    /// Status of `rknn_run` when the driver did not accept the submit.
    error: Option<i32>,
}

/// Returns an all-zero C struct, valid for the integer-only types above.
fn zeroed<T>() -> T {
    // SAFETY: every field accepts zero as a value.
    unsafe { std::mem::zeroed() }
}

/// Reads CLOCK_MONOTONIC.
fn now() -> u64 {
    let mut ts: Timespec = zeroed();
    // SAFETY: writes the timespec pointed to by `tp` only.
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// Maps the `--core` option to an `rknn_core_mask`.
fn core_mask(name: &str) -> Result<c_int, String> {
    match name {
        "auto" => Ok(0),
        "0" => Ok(1),
        "1" => Ok(2),
        "0+1" => Ok(3),
        "all" => Ok(0xffff),
        _ => Err(format!("invalid --core `{name}`")),
    }
}

/// Parses `<model> [--lib P] [--runs N] [--warmup N] [--core C] [--expect H]
/// [--label L] [--trace]`.
fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        model: PathBuf::new(),
        lib: env::var("RKNN_RUNTIME_LIB").unwrap_or_else(|_| "librknnrt.so".into()),
        runs: 50,
        warmup: 5,
        core: core_mask("auto")?,
        expect: None,
        label: String::new(),
        trace: false,
    };
    let argv: Vec<String> = env::args().skip(1).collect();
    let mut index = 0;
    while index < argv.len() {
        let option = argv[index].as_str();
        let mut value = || {
            index += 1;
            argv.get(index)
                .cloned()
                .ok_or_else(|| format!("{option} needs a value"))
        };
        match option {
            "--lib" => args.lib = value()?,
            "--runs" => args.runs = value()?.parse().map_err(|e| format!("--runs: {e}"))?,
            "--warmup" => args.warmup = value()?.parse().map_err(|e| format!("--warmup: {e}"))?,
            "--core" => args.core = core_mask(&value()?)?,
            "--expect" => args.expect = Some(value()?),
            "--label" => args.label = value()?,
            "--trace" => args.trace = true,
            _ if args.model.as_os_str().is_empty() => args.model = PathBuf::from(option),
            _ => return Err(format!("unexpected argument `{option}`")),
        }
        index += 1;
    }
    if args.model.as_os_str().is_empty() || args.runs == 0 {
        return Err("usage: rknn-bench <model.rknn> [--lib P] [--runs N]".into());
    }
    if args.label.is_empty() {
        args.label = args
            .model
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into();
    }
    Ok(args)
}

/// Turns a non-zero RKNN status into the error produced by `detail`.
fn check(status: i32, detail: impl FnOnce() -> String) -> Result<(), String> {
    if status == SUCC {
        Ok(())
    } else {
        Err(detail())
    }
}

/// Resolves one RKNN entry point from the opened runtime.
fn symbol<T>(handle: *mut c_void, name: &str) -> Result<T, String> {
    let name = CString::new(name).expect("symbol name");
    // SAFETY: the symbol exists in the runtime or the null result is reported.
    let address = unsafe { dlsym(handle, name.as_ptr()) };
    if address.is_null() {
        return Err(format!("runtime is missing {}", name.to_string_lossy()));
    }
    // SAFETY: a function pointer has the size and bits of the returned address.
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&address) })
}

/// Decodes a NUL-terminated fixed-size C string.
fn c_str(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into()
}

/// Fills one input tensor with a fixed byte pattern derived from its size.
fn fixed_input(size: usize) -> Vec<u8> {
    (0..size)
        .map(|i| (i.wrapping_mul(131).wrapping_add(7)) as u8)
        .collect()
}

/// FNV-1a over the bytes, starting from `hash`.
fn fnv(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, &byte| {
        (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3)
    })
}

/// Nearest-rank percentile of nanosecond samples.
fn percentile(values: &[u64], rank: f64) -> u64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted[((rank * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len()) - 1]
}

/// Mean of nanosecond samples, or 0 when there are none.
fn mean(values: impl Iterator<Item = u64>) -> u64 {
    let (sum, count) = values.fold((0u64, 0u64), |(sum, count), value| (sum + value, count + 1));
    sum / count.max(1)
}

/// Microseconds of a nanosecond value, for printing.
fn us(nanos: u64) -> f64 {
    nanos as f64 / 1000.0
}

impl Runtime {
    /// Opens the RKNN runtime and resolves the entry points.
    fn load(path: &str) -> Result<Runtime, String> {
        let c_path = CString::new(path).map_err(|error| error.to_string())?;
        // SAFETY: the path is a valid C string.
        let handle = unsafe { dlopen(c_path.as_ptr(), RTLD_NOW) };
        if handle.is_null() {
            return Err(format!("cannot load {path}"));
        }
        Ok(Runtime {
            init: symbol(handle, "rknn_init")?,
            set_core_mask: symbol(handle, "rknn_set_core_mask")?,
            query: symbol(handle, "rknn_query")?,
            inputs_set: symbol(handle, "rknn_inputs_set")?,
            run: symbol(handle, "rknn_run")?,
            outputs_get: symbol(handle, "rknn_outputs_get")?,
            outputs_release: symbol(handle, "rknn_outputs_release")?,
            destroy: symbol(handle, "rknn_destroy")?,
        })
    }

    /// Calls `rknn_query` into one C struct and checks the status.
    fn query<T>(&self, ctx: Context, cmd: c_int, info: &mut T) -> Result<(), String> {
        // SAFETY: `info` is a valid struct and its size is passed along.
        let status = unsafe {
            (self.query)(
                ctx,
                cmd,
                info as *mut T as *mut c_void,
                size_of::<T>() as u32,
            )
        };
        check(status, || format!("rknn_query {cmd} failed: {status}"))
    }

    /// Runs one inference and returns its timeline.
    fn infer(
        &self,
        ctx: Context,
        inputs: &mut [Input],
        outputs: &mut [Output],
    ) -> Result<Sample, String> {
        let start = now();
        // SAFETY: the arrays match the tensor counts reported by the runtime.
        let status = unsafe { (self.inputs_set)(ctx, inputs.len() as u32, inputs.as_mut_ptr()) };
        check(status, || {
            format!("rknn_inputs_set failed: {status} {inputs:?}")
        })?;
        let submitted = now();
        // SAFETY: a null extend selects the blocking mode.
        let status = unsafe { (self.run)(ctx, std::ptr::null_mut()) };
        let done = now();
        let mut sample = Sample {
            start,
            submitted,
            done,
            end: done,
            npu: 0,
            hash: 0,
            error: None,
        };
        if status != SUCC {
            sample.error = Some(status);
            return Ok(sample);
        }
        // SAFETY: the outputs are initialized for `rknn_outputs_get`.
        let status = unsafe {
            (self.outputs_get)(
                ctx,
                outputs.len() as u32,
                outputs.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        check(status, || {
            format!("rknn_outputs_get failed: {status} {outputs:?}")
        })?;
        let mut hash = 0xcbf2_9ce4_8422_2325;
        for output in outputs.iter() {
            if output.buf.is_null() || output.size == 0 {
                return Err(format!("empty output {outputs:?}"));
            }
            // SAFETY: a successful call fills `size` readable bytes at `buf`.
            hash = fnv(hash, unsafe {
                slice::from_raw_parts(output.buf.cast::<u8>(), output.size as usize)
            });
        }
        // SAFETY: the outputs were returned by `rknn_outputs_get`.
        let status =
            unsafe { (self.outputs_release)(ctx, outputs.len() as u32, outputs.as_mut_ptr()) };
        check(status, || format!("rknn_outputs_release failed: {status}"))?;
        sample.end = now();
        for output in outputs.iter_mut() {
            output.buf = std::ptr::null_mut();
            output.size = 0;
        }
        let mut perf: PerfRun = zeroed();
        self.query(ctx, QUERY_PERF_RUN, &mut perf)?;
        sample.npu = perf.run_duration.max(0) as u64 * 1000;
        sample.hash = hash;
        Ok(sample)
    }
}

/// Queries one tensor and returns its attribute.
fn tensor(rt: &Runtime, ctx: Context, cmd: c_int, index: u32) -> Result<TensorAttr, String> {
    let mut attr: TensorAttr = zeroed();
    attr.index = index;
    rt.query(ctx, cmd, &mut attr)?;
    let kind = if cmd == QUERY_INPUT_ATTR {
        "input"
    } else {
        "output"
    };
    println!(
        "tensor {kind} index={} name={} dims={:?} size={} type={} fmt={} qnt={} zp={} scale={}",
        attr.index,
        c_str(&attr.name),
        &attr.dims[..attr.n_dims.min(16) as usize],
        attr.size,
        attr.dtype,
        attr.fmt,
        attr.qnt_type,
        attr.zp,
        attr.scale
    );
    Ok(attr)
}

/// Prints the summary of one measured process.
fn report(args: &Args, core_status: i32, samples: &[Sample], input_hash: u64) {
    let ok: Vec<&Sample> = samples
        .iter()
        .filter(|sample| sample.error.is_none())
        .collect();
    let busy = samples.len() - ok.len();
    let latency: Vec<u64> = ok.iter().map(|sample| sample.end - sample.start).collect();
    let span = ok.last().map(|last| last.end).unwrap_or(0)
        - ok.first().map(|first| first.start).unwrap_or(0);
    let reference = ok.first().map(|sample| sample.hash).unwrap_or(0);
    let drift = ok.iter().filter(|sample| sample.hash != reference).count();
    let verdict = match &args.expect {
        Some(expected) if ok.is_empty() || expected != &format!("{reference:016x}") => "no",
        Some(_) => "yes",
        None => "n/a",
    };
    println!(
        "label={} core={} core_status={core_status}",
        args.label, args.core
    );
    println!(
        "runs={} throughput={:.1}/s",
        samples.len(),
        ok.len() as f64 / (span as f64 / 1e9).max(f64::EPSILON)
    );
    println!(
        "latency_us p50={:.1} p95={:.1} max={:.1}",
        us(percentile(&latency, 0.50)),
        us(percentile(&latency, 0.95)),
        us(latency.iter().max().copied().unwrap_or(0))
    );
    println!(
        "calls_us run={:.1} get={:.1} npu={:.1}",
        us(mean(
            samples.iter().map(|sample| sample.done - sample.submitted)
        )),
        us(mean(samples.iter().map(|sample| sample.end - sample.done))),
        us(mean(ok.iter().map(|sample| sample.npu)))
    );
    println!(
        "busy_returns={busy} drift={drift} input_hash={input_hash:016x} \
         output_hash={reference:016x} match={verdict}"
    );
}

/// Loads the model, runs warm-up and measured inferences, and prints the report.
fn bench(args: &Args) -> Result<(), String> {
    let runtime = Runtime::load(&args.lib)?;
    let model =
        CString::new(args.model.to_string_lossy().as_bytes()).map_err(|error| error.to_string())?;
    let mut ctx: Context = 0;
    // SAFETY: a zero size passes the model path itself to the runtime.
    let status = unsafe {
        (runtime.init)(
            &mut ctx,
            model.as_ptr() as *mut c_void,
            0,
            0,
            std::ptr::null_mut(),
        )
    };
    check(status, || format!("rknn_init failed: {status}"))?;
    let result = measure(&runtime, ctx, args);
    // SAFETY: the context is valid until it is destroyed here.
    unsafe { (runtime.destroy)(ctx) };
    result
}

/// Queries the tensors, pins the NPU core and collects the timed samples.
fn measure(rt: &Runtime, ctx: Context, args: &Args) -> Result<(), String> {
    let mut version: SdkVersion = zeroed();
    rt.query(ctx, QUERY_SDK_VERSION, &mut version)?;
    println!(
        "sdk api={} driver={}",
        c_str(&version.api_version),
        c_str(&version.drv_version)
    );
    // SAFETY: the mask is one of the constants accepted by the runtime.
    let core_status = unsafe { (rt.set_core_mask)(ctx, args.core) };

    let mut count: InputOutputNum = zeroed();
    rt.query(ctx, QUERY_IN_OUT_NUM, &mut count)?;
    let mut buffers = Vec::new();
    let mut inputs = Vec::new();
    for index in 0..count.n_input {
        let attr = tensor(rt, ctx, QUERY_INPUT_ATTR, index)?;
        if attr.size == 0 {
            return Err(format!("empty input {attr:?}"));
        }
        let mut buffer = fixed_input(attr.size as usize);
        inputs.push(Input {
            index: attr.index,
            buf: buffer.as_mut_ptr().cast(),
            size: attr.size,
            pass_through: 0,
            dtype: attr.dtype,
            fmt: attr.fmt,
        });
        buffers.push(buffer);
    }
    let mut outputs = Vec::new();
    for index in 0..count.n_output {
        tensor(rt, ctx, QUERY_OUTPUT_ATTR, index)?;
        outputs.push(Output {
            want_float: 0,
            is_prealloc: 0,
            index,
            buf: std::ptr::null_mut(),
            size: 0,
        });
    }
    let input_hash = inputs.iter().fold(0xcbf2_9ce4_8422_2325, |hash, input| {
        // SAFETY: each buffer holds `size` bytes for the whole run.
        fnv(hash, unsafe {
            slice::from_raw_parts(input.buf.cast::<u8>(), input.size as usize)
        })
    });

    for _ in 0..args.warmup {
        rt.infer(ctx, &mut inputs, &mut outputs)?;
    }
    let mut samples = Vec::with_capacity(args.runs);
    for _ in 0..args.runs {
        let sample = rt.infer(ctx, &mut inputs, &mut outputs)?;
        if args.trace {
            println!(
                "trace {} {} {} {} {} {} {}",
                args.label,
                sample.start,
                sample.submitted,
                sample.done,
                sample.end,
                sample.npu,
                sample.hash
            );
        }
        samples.push(sample);
    }
    report(args, core_status, &samples, input_hash);
    Ok(())
}

fn main() {
    if let Err(error) = parse_args().and_then(|args| bench(&args)) {
        eprintln!("rknn-bench: {error}");
        exit(1);
    }
}
