pub mod cpu;
pub mod disks;
pub mod gpu;
pub mod memory;
pub mod network;
pub mod processes;
pub mod services;

use cpu::CpuCollector;
use disks::DiskCollector;
use gpu::GpuCollector;
use memory::MemoryCollector;
use network::NetworkCollector;
use processes::ProcessCollector;
use services::ServiceCollector;

pub struct SystemCollector {
    pub cpu: CpuCollector,
    pub memory: MemoryCollector,
    pub disks: DiskCollector,
    pub network: NetworkCollector,
    pub gpu: GpuCollector,
    pub processes: ProcessCollector,
    pub services: ServiceCollector,
}

impl SystemCollector {
    pub fn new() -> Self {
        Self {
            cpu: CpuCollector::new(),
            memory: MemoryCollector::new(),
            disks: DiskCollector::new(),
            network: NetworkCollector::new(),
            gpu: GpuCollector::new(),
            processes: ProcessCollector::new(),
            services: ServiceCollector::new(),
        }
    }

    pub fn update(&mut self) {
        self.memory.update();
        self.gpu.update();
        self.processes
            .update(self.memory.metrics.total_bytes, &self.gpu.pid_vram);
        self.cpu
            .update(self.processes.processes.len(), self.processes.total_threads);
        self.disks.update();
        self.network.update();
        self.services.update();
    }
}
