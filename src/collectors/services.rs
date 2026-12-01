use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceScope {
    System,
    User,
}

impl ServiceScope {
    pub fn label(&self) -> &'static str {
        match self {
            ServiceScope::System => "System",
            ServiceScope::User => "User",
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ServiceInfo {
    pub name: String,
    pub load_state: String,
    pub active_state: String,
    pub sub_state: String,
    pub description: String,
}

#[derive(Default)]
struct SharedServices {
    system: Vec<ServiceInfo>,
    user: Vec<ServiceInfo>,
}

pub struct ServiceCollector {
    shared: Arc<Mutex<SharedServices>>,
    pub system_services: Vec<ServiceInfo>,
    pub user_services: Vec<ServiceInfo>,
}

impl ServiceCollector {
    pub fn new() -> Self {
        let shared = Arc::new(Mutex::new(SharedServices::default()));
        let shared_bg = Arc::clone(&shared);

        // Background poller so systemctl never slows down startup or rendering
        thread::spawn(move || loop {
            let sys = fetch_services(ServiceScope::System);
            let usr = fetch_services(ServiceScope::User);
            if let Ok(mut g) = shared_bg.lock() {
                g.system = sys;
                g.user = usr;
            }
            thread::sleep(Duration::from_secs(6));
        });

        Self {
            shared,
            system_services: Vec::new(),
            user_services: Vec::new(),
        }
    }

    pub fn update(&mut self) {
        if let Ok(g) = self.shared.lock() {
            if !g.system.is_empty() {
                self.system_services = g.system.clone();
            }
            if !g.user.is_empty() {
                self.user_services = g.user.clone();
            }
        }
    }

    pub fn force_refresh(&self) {
        let shared_bg = Arc::clone(&self.shared);
        thread::spawn(move || {
            let sys = fetch_services(ServiceScope::System);
            let usr = fetch_services(ServiceScope::User);
            if let Ok(mut g) = shared_bg.lock() {
                g.system = sys;
                g.user = usr;
            }
        });
    }

    pub fn list(&self, scope: ServiceScope) -> &[ServiceInfo] {
        match scope {
            ServiceScope::System => &self.system_services,
            ServiceScope::User => &self.user_services,
        }
    }
}

fn fetch_services(scope: ServiceScope) -> Vec<ServiceInfo> {
    let mut cmd = Command::new("systemctl");
    if scope == ServiceScope::User {
        cmd.arg("--user");
    }
    cmd.args([
        "list-units",
        "--type=service",
        "--all",
        "--no-pager",
        "--no-legend",
        "--plain",
    ]);

    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut list = Vec::new();

    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else { continue };
        let Some(load_state) = parts.next() else { continue };
        let Some(active_state) = parts.next() else { continue };
        let Some(sub_state) = parts.next() else { continue };
        let description: String = parts.collect::<Vec<&str>>().join(" ");

        list.push(ServiceInfo {
            name: name.strip_suffix(".service").unwrap_or(name).to_string(),
            load_state: load_state.to_string(),
            active_state: active_state.to_string(),
            sub_state: sub_state.to_string(),
            description,
        });
    }

    // Running services first, then failed, then others
    list.sort_by(|a, b| {
        service_rank(a)
            .cmp(&service_rank(b))
            .then(a.name.cmp(&b.name))
    });

    list
}

fn service_rank(s: &ServiceInfo) -> u8 {
    match s.sub_state.as_str() {
        "running" => 0,
        "failed" => 1,
        "exited" => 2,
        _ => 3,
    }
}

pub fn query_service_status(name: &str, scope: ServiceScope) -> String {
    let mut cmd = Command::new("systemctl");
    if scope == ServiceScope::User {
        cmd.arg("--user");
    }
    cmd.args(["status", &format!("{}.service", name), "--no-pager", "-n", "12"]);
    match cmd.output() {
        Ok(out) => {
            let mut s = String::from_utf8_lossy(&out.stdout).to_string();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.trim().is_empty() {
                s.push('\n');
                s.push_str(&err);
            }
            if s.trim().is_empty() {
                "No status output available.".to_string()
            } else {
                s
            }
        }
        Err(e) => format!("Failed to invoke systemctl: {}", e),
    }
}

pub fn run_service_action(name: &str, scope: ServiceScope, action: &str) -> Result<String, String> {
    if scope == ServiceScope::System {
        return Err("System services require root (run `sudo systemctl` or switch to User services with 'u').".to_string());
    }
    let out = Command::new("systemctl")
        .args(["--user", action, &format!("{}.service", name)])
        .output()
        .map_err(|e| format!("Failed to run systemctl: {}", e))?;

    if out.status.success() {
        Ok(format!("Successfully ran `{}` on {}", action, name))
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("systemctl {} failed", action)
        } else {
            err
        })
    }
}
