pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
pub mod network;

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::model::{SystemSnapshot, UpdateSpeed};
use crate::util::read_trimmed;

use cpu::CpuCollector;
use disk::DiskCollector;
use gpu::GpuCollector;
use memory::MemoryCollector;
use network::NetworkCollector;

pub enum CollectorCmd {
    SetSpeed(UpdateSpeed),
    RefreshNow,
    Shutdown,
}

pub struct SystemCollector {
    hostname: String,
    kernel: String,
    cpu: CpuCollector,
    memory: MemoryCollector,
    disk: DiskCollector,
    network: NetworkCollector,
    gpu: GpuCollector,
}

impl SystemCollector {
    pub fn new() -> Self {
        let hostname = read_trimmed("/proc/sys/kernel/hostname")
            .unwrap_or_else(|| "localhost".to_string());
        let kernel = read_trimmed("/proc/sys/kernel/osrelease")
            .unwrap_or_else(|| "linux".to_string());

        Self {
            hostname,
            kernel,
            cpu: CpuCollector::new(),
            memory: MemoryCollector::new(),
            disk: DiskCollector::new(),
            network: NetworkCollector::new(),
            gpu: GpuCollector::new(),
        }
    }

    pub fn sample(&mut self) -> SystemSnapshot {
        let now = Instant::now();
        SystemSnapshot {
            hostname: self.hostname.clone(),
            kernel: self.kernel.clone(),
            cpu: self.cpu.sample(),
            memory: self.memory.sample(),
            disks: self.disk.sample(now),
            networks: self.network.sample(now),
            gpus: self.gpu.sample(),
        }
    }
}

pub fn spawn_collector_thread(
    initial_speed: UpdateSpeed,
) -> (Receiver<SystemSnapshot>, Sender<CollectorCmd>) {
    let (snap_tx, snap_rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel();

    thread::spawn(move || {
        let mut collector = SystemCollector::new();
        // Brief pause after priming deltas so the very first visible sample has real CPU/disk/net deltas
        thread::sleep(Duration::from_millis(120));
        let first = collector.sample();
        if snap_tx.send(first).is_err() {
            return;
        }

        let mut speed = initial_speed;
        loop {
            let timeout = speed
                .millis()
                .map(Duration::from_millis)
                .unwrap_or_else(|| Duration::from_secs(3600));

            match cmd_rx.recv_timeout(timeout) {
                Ok(CollectorCmd::SetSpeed(new_speed)) => {
                    speed = new_speed;
                    continue;
                }
                Ok(CollectorCmd::RefreshNow) => {
                    let snap = collector.sample();
                    if snap_tx.send(snap).is_err() {
                        break;
                    }
                }
                Ok(CollectorCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if speed != UpdateSpeed::Paused {
                        let snap = collector.sample();
                        if snap_tx.send(snap).is_err() {
                            break;
                        }
                    }
                }
            }
        }
    });

    (snap_rx, cmd_tx)
}
