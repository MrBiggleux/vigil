//! Temperatures on Windows, without administrator rights:
//! - the ACPI thermal zones, through their performance counters;
//! - the graphics cards' own sensor (`D3DKMTQueryAdapterInfo`, the source of
//!   Task Manager's "GPU temperature"), with their fan speed;
//! - the disks (`IOCTL_STORAGE_QUERY_PROPERTY`, StorageDeviceTemperatureProperty):
//!   NVMe and most recent SATA drives;
//! - LibreHardwareMonitor's (or OpenHardwareMonitor's) sensors when it runs:
//!   processor package and cores, motherboard, memory.
//!
//! Each source is best-effort: one that fails adds nothing.

use std::collections::HashMap;

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTERINFO,
    D3DKMT_ADAPTERREGISTRYINFO, D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2,
    D3DKMT_QUERYADAPTERINFO, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_ADAPTERREGISTRYINFO,
};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, StorageDeviceTemperatureProperty,
    IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
    STORAGE_TEMPERATURE_DATA_DESCRIPTOR, STORAGE_TEMPERATURE_INFO,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use super::{kind_of, Kind, Sensor, Source};
use crate::inventory::windows::{f, s, Wmi};

pub fn read() -> (Vec<Sensor>, bool) {
    let mut sensors = Vec::new();
    let (monitor, found) = hardware_monitor();
    sensors.extend(monitor);
    sensors.extend(zones());
    sensors.extend(gpus());
    sensors.extend(disks());
    (sensors, found)
}

// ---------- ACPI thermal zones ----------

fn zones() -> Vec<Sensor> {
    let wmi = Wmi {
        cimv2: wmi::WMIConnection::new().ok(),
    };
    wmi.query(
        "SELECT Name, Temperature, HighPrecisionTemperature FROM Win32_PerfFormattedData_Counters_ThermalZoneInformation",
    )
    .iter()
    .filter_map(|r| {
        // Tenths of a kelvin, else kelvins.
        let kelvin = f(r, "HighPrecisionTemperature")
            .filter(|v| *v > 0.0)
            .map(|v| v / 10.0)
            .or_else(|| f(r, "Temperature"))?;
        let celsius = (kelvin - 273.15) as f32;
        // "\_TZ.TZ00" → "TZ00".
        let name = s(r, "Name");
        let short = name.rsplit(['.', '\\']).next().unwrap_or(&name).to_owned();
        let kind = match kind_of(&short) {
            Kind::Other | Kind::Cpu => {
                // Zone names are cryptic ("CPUZ", "TZ00", "THM0"): one named
                // after the processor is still the board's view of it.
                Kind::Machine
            }
            k => k,
        };
        Some(Sensor {
            id: format!("zone:{short}"),
            kind,
            label: crate::tr!(
                format!("Thermal zone {short}"),
                format!("Zone thermique {short}")
            ),
            celsius,
            warning: None,
            critical: None,
            fan_rpm: None,
            source: Source::ThermalZone,
        })
    })
    .collect()
}

// ---------- Graphics cards ----------

fn wide(s: &[u16]) -> String {
    let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end]).trim().to_owned()
}

fn gpus() -> Vec<Sensor> {
    let mut out = Vec::new();
    unsafe {
        let mut e = D3DKMT_ENUMADAPTERS2::default();
        if D3DKMTEnumAdapters2(&mut e) != 0 || e.NumAdapters == 0 {
            return out;
        }
        let mut adapters = vec![D3DKMT_ADAPTERINFO::default(); e.NumAdapters as usize];
        e.pAdapters = adapters.as_mut_ptr();
        if D3DKMTEnumAdapters2(&mut e) != 0 {
            return out;
        }
        adapters.truncate(e.NumAdapters as usize);
        for a in &adapters {
            let mut name = D3DKMT_ADAPTERREGISTRYINFO::default();
            let mut q = D3DKMT_QUERYADAPTERINFO {
                hAdapter: a.hAdapter,
                Type: KMTQAITYPE_ADAPTERREGISTRYINFO,
                pPrivateDriverData: (&mut name as *mut D3DKMT_ADAPTERREGISTRYINFO).cast(),
                PrivateDriverDataSize: size_of::<D3DKMT_ADAPTERREGISTRYINFO>() as u32,
            };
            let label = if D3DKMTQueryAdapterInfo(&mut q) == 0 {
                wide(&name.AdapterString)
            } else {
                String::new()
            };
            let mut perf = D3DKMT_ADAPTER_PERFDATA::default();
            let mut q = D3DKMT_QUERYADAPTERINFO {
                hAdapter: a.hAdapter,
                Type: KMTQAITYPE_ADAPTERPERFDATA,
                pPrivateDriverData: (&mut perf as *mut D3DKMT_ADAPTER_PERFDATA).cast(),
                PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
            };
            let ok = D3DKMTQueryAdapterInfo(&mut q) == 0;
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                hAdapter: a.hAdapter,
            });
            // Tenths of a degree; 0 when the driver doesn't report it
            // (integrated graphics, the "Basic Render Driver").
            if !ok || perf.Temperature == 0 || label.contains("Basic Render") {
                continue;
            }
            let label = if label.is_empty() {
                "GPU".to_owned()
            } else {
                label
            };
            out.push(Sensor {
                id: format!("gpu:{label}"),
                kind: Kind::Gpu,
                label,
                celsius: perf.Temperature as f32 / 10.0,
                warning: None,
                critical: None,
                fan_rpm: (perf.FanRPM > 0).then_some(perf.FanRPM),
                source: Source::GraphicsDriver,
            });
        }
    }
    out
}

// ---------- Disks ----------

/// The model name and temperature of `\\.\PhysicalDriveN`, opened without any
/// access right (which any user may do for these queries).
fn disk(index: u32) -> Option<Option<Sensor>> {
    let path: Vec<u16> = format!("\\\\.\\PhysicalDrive{index}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        let h = CreateFileW(
            path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return None; // no such drive
        }
        let query = |id| STORAGE_PROPERTY_QUERY {
            PropertyId: id,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        let mut buf = vec![0u8; 1024];
        let mut got = 0u32;
        let q = query(StorageDeviceProperty);
        let model = if DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&q as *const STORAGE_PROPERTY_QUERY).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut got,
            std::ptr::null_mut(),
        ) != 0
            && got as usize >= size_of::<STORAGE_DEVICE_DESCRIPTOR>()
        {
            let d = std::ptr::read_unaligned(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR);
            let off = d.ProductIdOffset as usize;
            if off > 0 && off < got as usize {
                let end = buf[off..got as usize]
                    .iter()
                    .position(|b| *b == 0)
                    .map_or(got as usize, |p| off + p);
                String::from_utf8_lossy(&buf[off..end]).trim().to_owned()
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let q = query(StorageDeviceTemperatureProperty);
        buf.iter_mut().for_each(|b| *b = 0);
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&q as *const STORAGE_PROPERTY_QUERY).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut got,
            std::ptr::null_mut(),
        ) != 0;
        CloseHandle(h);
        if !ok || (got as usize) < size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() {
            return Some(None); // a drive, but no temperature (USB sticks, old drives)
        }
        let d =
            std::ptr::read_unaligned(buf.as_ptr() as *const STORAGE_TEMPERATURE_DATA_DESCRIPTOR);
        // The first entry is the drive's composite temperature (whole °C).
        let info: STORAGE_TEMPERATURE_INFO = d.TemperatureInfo[0];
        if d.InfoCount == 0 {
            return Some(None);
        }
        let threshold = |t: i16| (t > 0 && t < 150).then_some(t as f32);
        let label = if model.is_empty() {
            format!("Disk {index}")
        } else {
            model
        };
        Some(Some(Sensor {
            id: format!("disk:{index}:{label}"),
            kind: Kind::Disk,
            label,
            celsius: info.Temperature as f32,
            warning: threshold(d.WarningTemperature),
            critical: threshold(d.CriticalTemperature),
            fan_rpm: None,
            source: Source::Disk,
        }))
    }
}

fn disks() -> Vec<Sensor> {
    let mut out = Vec::new();
    let mut misses = 0;
    for i in 0..32 {
        match disk(i) {
            Some(Some(s)) => out.push(s),
            Some(None) => {}
            // Drive numbers can have gaps (a removed USB drive).
            None => {
                misses += 1;
                if misses >= 4 {
                    break;
                }
            }
        }
    }
    out
}

// ---------- LibreHardwareMonitor ----------

fn hardware_monitor() -> (Vec<Sensor>, bool) {
    for ns in ["ROOT\\LibreHardwareMonitor", "ROOT\\OpenHardwareMonitor"] {
        let hardware = Wmi::query_ns(ns, "SELECT Identifier, Name FROM Hardware");
        if hardware.is_empty() {
            continue;
        }
        let names: HashMap<String, String> = hardware
            .iter()
            .map(|r| (s(r, "Identifier"), s(r, "Name")))
            .collect();
        let sensors = Wmi::query_ns(
            ns,
            "SELECT Identifier, Name, Value, Parent FROM Sensor WHERE SensorType = 'Temperature'",
        )
        .iter()
        .filter_map(|r| {
            let id = s(r, "Identifier");
            let parent = s(r, "Parent");
            let kind = if id.contains("cpu") {
                Kind::Cpu
            } else if id.contains("gpu") {
                Kind::Gpu
            } else if id.contains("nvme") || id.contains("hdd") || id.contains("ssd") {
                Kind::Disk
            } else if id.contains("lpc") || id.contains("motherboard") || id.contains("mainboard") {
                Kind::Machine
            } else if id.contains("ram") || id.contains("memory") {
                Kind::Memory
            } else if id.contains("battery") {
                Kind::Battery
            } else {
                kind_of(&s(r, "Name"))
            };
            let device = names.get(&parent).cloned().unwrap_or_default();
            let name = s(r, "Name");
            let label = match kind {
                // "Intel Core i7-1365U" — "CPU Package" chosen in dedup().
                Kind::Cpu => format!("{device} ({name})"),
                _ if device.is_empty() => name,
                _ => format!("{device} — {name}"),
            };
            Some(Sensor {
                id: format!("lhm:{id}"),
                kind,
                label,
                celsius: f(r, "Value")? as f32,
                warning: None,
                critical: None,
                fan_rpm: None,
                source: Source::HardwareMonitor,
            })
        })
        .collect();
        return (sensors, true);
    }
    (Vec::new(), false)
}
