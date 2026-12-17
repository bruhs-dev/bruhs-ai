use serde_json::{json, Value};
use std::{mem::MaybeUninit, time::Duration};

pub(super) struct CpuClock {
    thread: std::thread::ThreadId,
    thread_cpu: Duration,
    process_cpu: Duration,
    resources: Resources,
}

fn duration(value: libc::timeval) -> Duration {
    Duration::new(
        u64::try_from(value.tv_sec).expect("nonnegative CPU seconds"),
        u32::try_from(value.tv_usec).expect("nonnegative CPU microseconds") * 1_000,
    )
}

impl CpuClock {
    pub(super) fn read() -> Self {
        let mut thread = MaybeUninit::<libc::timespec>::uninit();
        // SAFETY: the synchronous call receives writable timespec storage.
        let status =
            unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, thread.as_mut_ptr()) };
        assert_eq!(status, 0);
        // SAFETY: successful clock_gettime initialized the timespec fields.
        let thread = unsafe { thread.assume_init() };
        let mut usage = MaybeUninit::<libc::rusage>::uninit();
        // SAFETY: the synchronous call receives writable rusage storage.
        let status = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
        assert_eq!(status, 0);
        // SAFETY: successful getrusage initialized the rusage fields we read.
        let usage = unsafe { usage.assume_init() };
        Self {
            thread: std::thread::current().id(),
            resources: Resources::read(),
            thread_cpu: Duration::new(
                u64::try_from(thread.tv_sec).expect("CPU seconds"),
                u32::try_from(thread.tv_nsec).expect("CPU nanoseconds"),
            ),
            process_cpu: duration(usage.ru_utime) + duration(usage.ru_stime),
        }
    }

    pub(super) fn since(&self, before: &Self) -> Value {
        assert_eq!(self.thread, before.thread);
        json!({
            "physical_footprint_bytes":self.resources.footprint,
            "energy_nj":delta(self.resources.energy, before.resources.energy),
            "gpu_utilisation_delta_raw":delta(self.resources.gpu, before.resources.gpu),
            "thread_cpu_ms":self.thread_cpu.checked_sub(before.thread_cpu).expect("monotonic CPU").as_secs_f64()*1_000.0,
            "process_cpu_ms":self.process_cpu.checked_sub(before.process_cpu).expect("monotonic process CPU").as_secs_f64()*1_000.0,
        })
    }
}

#[repr(C)]
struct RusageInfoV6 {
    prefix: libc::rusage_info_v4,
    flags_and_performance_cores: [u64; 5],
    energy_nj: u64,
    tail: [u64; 15],
}
const _: () = assert!(std::mem::size_of::<RusageInfoV6>() == 464);
const _: () = assert!(std::mem::offset_of!(RusageInfoV6, energy_nj) == 42 * 8);

#[derive(Default)]
struct Resources {
    footprint: Option<u64>,
    energy: Option<u64>,
    gpu: Option<u64>,
}

impl Resources {
    fn read() -> Self {
        let mut data = Self::default();
        let mut usage = MaybeUninit::<RusageInfoV6>::zeroed();
        // SAFETY: Flavor 6 writes a full rusage_info_v6 into the caller's
        // aligned buffer. No read on older kernels that reject this flavor.
        if unsafe { libc::proc_pid_rusage(libc::getpid(), 6, usage.as_mut_ptr().cast()) } == 0 {
            // SAFETY: All fields are integer counters initialized above.
            let u = unsafe { usage.assume_init() };
            data.footprint = Some(u.prefix.ri_phys_footprint);
            data.energy = Some(u.energy_nj);
        }
        const TASK_POWER_INFO_V2: u32 = 26;
        let mut power = [0_u64; 13];
        let mut count = 26;
        #[expect(
            deprecated,
            reason = "libc recommends mach2 for this single benchmark-only call"
        )]
        // SAFETY: The self task port is valid for this process. The output
        // buffer holds count natural_t values, including the ARM extension.
        let status = unsafe {
            libc::task_info(
                libc::mach_task_self(),
                TASK_POWER_INFO_V2,
                power.as_mut_ptr().cast(),
                &mut count,
            )
        };
        if status == 0 && count >= 14 {
            data.gpu = Some(power[6]);
        }
        data
    }
}

fn delta(after: Option<u64>, before: Option<u64>) -> Option<u64> {
    after?.checked_sub(before?)
}
