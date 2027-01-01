use windows_sys::Win32::Devices::Display::*;

#[cfg(windows)]
pub mod ccd;

// CCD may report different connector types at the sink and at the adapter.
// Each reported type must be a physical connector, even with a valid EDID.
fn connector(technology: i32) -> Option<&'static str> {
    Some(match technology {
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HD15 => "VGA",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DVI => "DVI",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI => "HDMI",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS => "LVDS",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_SDI => "SDI",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL => "DP",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED => "eDP",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_USB_TUNNEL => "DP-over-USB",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL => "Internal",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EXTERNAL => "UDI",
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED => "Embedded UDI",
        _ => return None,
    })
}

#[derive(Clone, Copy)]
struct Target {
    output: i32,
    sink: i32,
    base: Option<i32>,
    available: bool,
    forced: bool,
    monitor_path: bool,
    pci: bool,
}

impl Target {
    fn is_physical(self) -> bool {
        self.available
            && self.pci
            // A disconnected DP target can retain availability and cached EDID
            // when Windows forces the path but drops the monitor interface.
            && (!self.forced || self.monitor_path)
            && connector(self.output).is_some()
            && connector(self.sink).is_some()
            && self.base.is_none_or(|base| connector(base).is_some())
    }
}

fn pci_adapter(path: &str) -> bool {
    path.get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"\\?\PCI#"))
}

#[derive(Clone, Copy, Default)]
pub struct Screen {
    power: Option<bool>,
    // This is the last stable screen state, independent of manual RGB changes.
    pub stable: Option<bool>,
}

impl Screen {
    pub fn power_event(&mut self, value: u32) -> bool {
        self.power = match value {
            0 => Some(false),
            1 => Some(true),
            _ => return false, // Dimmed retains the previous power state.
        };
        true
    }

    pub fn is_on<E>(self, physical: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
        Ok(self.power == Some(true) && physical()?)
    }

    pub fn delay_ms(self) -> u32 {
        if self.stable == Some(true) {
            1500
        } else {
            400
        }
    }

    // None means hardware has not been initialized during this process yet.
    // dirty forces a reapply after a failed or partial hardware command.
    pub fn transition(self, on: bool, lights_on: Option<bool>, dirty: bool) -> bool {
        dirty || (self.stable != Some(on) && lights_on != Some(on))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn physical(output: i32) -> Target {
        Target {
            output,
            sink: output,
            base: Some(output),
            available: true,
            forced: false,
            monitor_path: true,
            pci: pci_adapter(r"\\?\pci#VEN_1234"),
        }
    }

    const DP: i32 = DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL;
    const HDMI: i32 = DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI;

    #[test]
    fn filters_indirect_outputs_at_every_layer() {
        let dp = physical(DP);
        for output in [
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_WIRED,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_MIRACAST,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_OTHER,
            999,
        ] {
            assert!(!Target { output, ..dp }.is_physical());
            assert!(!Target { sink: output, ..dp }.is_physical());
            assert!(!Target {
                base: Some(output),
                ..dp
            }
            .is_physical());
        }
        for path in [r"\\?\ROOT#DISPLAY", r"\\?\SWD#Display", "", "PCI"] {
            assert!(!Target {
                pci: pci_adapter(path),
                ..dp
            }
            .is_physical());
        }
        assert!(!Target {
            available: false,
            ..dp
        }
        .is_physical());
        assert!(!Target {
            forced: true,
            monitor_path: false,
            ..dp
        }
        .is_physical());
        assert!(Target { base: None, ..dp }.is_physical());
        assert!(Target { forced: true, ..dp }.is_physical());
    }

    #[test]
    fn virtual_plug_and_unplug_never_change_screen_state() {
        let mut screen = Screen::default();
        let remote = Target {
            pci: false,
            ..physical(DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_WIRED)
        };
        for real in [physical(DP), physical(HDMI)] {
            let detected = |state: Screen, paths: &[Target]| {
                state
                    .is_on(|| Ok::<_, ()>(paths.iter().any(|p| p.is_physical())))
                    .unwrap()
            };
            assert!(!detected(screen, &[real]));
            assert!(screen.power_event(1));
            assert!(!detected(screen, &[]));
            assert!(!detected(screen, &[remote]));
            assert!(detected(screen, &[real]));
            assert!(detected(screen, &[remote, real]));
            assert!(!detected(screen, &[remote]));
            assert!(!screen.power_event(2));
            assert!(detected(screen, &[real]));
            assert!(screen.power_event(0));
            assert!(!detected(screen, &[real, remote]));
            assert!(!screen.power_event(2));
            assert!(!detected(screen, &[real]));
        }
    }

    #[test]
    fn only_edges_override_manual_control_and_only_when_needed() {
        let mut screen = Screen::default();
        assert!(screen.transition(false, None, false));
        assert!(screen.transition(true, None, false));
        assert!(screen.transition(false, Some(true), false));
        assert!(!screen.transition(false, Some(false), false));
        screen.stable = Some(true);
        assert_eq!(screen.delay_ms(), 1500);
        assert!(!screen.transition(true, Some(false), false));
        assert!(!screen.transition(false, Some(false), false));
        assert!(screen.transition(false, Some(true), false));
        screen.stable = Some(false);
        assert_eq!(screen.delay_ms(), 400);
        assert!(!screen.transition(false, Some(true), false));
        assert!(screen.transition(true, Some(false), false));
        assert!(!screen.transition(true, Some(true), false));
    }

    #[test]
    fn partial_power_failure_reapplies_once_when_screen_returns() {
        for on in [true, false] {
            let screen = Screen {
                stable: Some(on),
                ..Screen::default()
            };
            assert!(screen.transition(on, Some(on), true));
            assert!(screen.transition(on, None, true));
            assert!(!screen.transition(on, Some(on), false));
        }
    }

    #[test]
    fn excluded_paths_stay_ignored_without_base_info() {
        let path = Target {
            base: None,
            ..physical(DP)
        };
        let non_pci = Target { pci: false, ..path };
        let disconnected = Target {
            forced: true,
            monitor_path: false,
            ..path
        };
        let indirect = Target {
            sink: DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_WIRED,
            ..path
        };
        assert!(!non_pci.is_physical());
        assert!(!disconnected.is_physical());
        assert!(!indirect.is_physical());
    }
}
