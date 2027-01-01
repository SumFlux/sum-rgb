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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Dirty {
    #[default]
    Clean,
    Manual,
    Auto,
}

#[derive(Clone, Copy, Default)]
pub struct Screen {
    power: Option<bool>,
    // This is the last stable screen state, independent of manual RGB changes.
    pub stable: Option<bool>,
    dirty: Dirty,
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

    pub fn finish_power(&mut self, ok: bool) {
        self.dirty = if ok { Dirty::Clean } else { Dirty::Manual };
    }

    pub fn finish_partial(&mut self, ok: bool) {
        if !ok && self.dirty == Dirty::Clean {
            self.dirty = Dirty::Manual;
        }
    }

    pub fn is_dirty(self) -> bool {
        self.dirty != Dirty::Clean
    }

    // An unchanged screen preserves manual lighting unless an automatic write failed.
    pub fn sync<E>(
        &mut self,
        on: bool,
        initial: bool,
        read_lights: impl FnOnce() -> Result<bool, E>,
        apply_power: impl FnOnce(bool) -> Result<(), E>,
    ) -> Result<Option<bool>, E> {
        if !initial && self.dirty != Dirty::Auto && self.stable == Some(on) {
            return Ok(None);
        }
        let write = initial || self.dirty != Dirty::Clean || read_lights()? != on;
        // Remember the observed screen even if writing the lights fails.
        self.stable = Some(on);
        if write {
            let result = apply_power(on);
            self.dirty = if result.is_ok() {
                Dirty::Clean
            } else {
                Dirty::Auto
            };
            result?;
        }
        Ok(Some(on))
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

    fn assert_ignored(screen: &mut Screen, on: bool) {
        let result = screen.sync::<()>(
            on,
            false,
            || panic!("unexpected read"),
            |_| panic!("unexpected write"),
        );
        assert_eq!(result, Ok(None));
    }

    fn assert_write(screen: &mut Screen, on: bool, initial: bool, lights: bool) {
        let mut written = None;
        let result = screen.sync::<()>(
            on,
            initial,
            || Ok(lights),
            |power| {
                written = Some(power);
                Ok(())
            },
        );
        assert_eq!(result, Ok(Some(on)));
        assert_eq!(written, Some(on));
        assert_eq!(screen.stable, Some(on));
        assert!(!screen.is_dirty());
    }

    #[test]
    fn only_edges_override_manual_control_and_only_when_needed() {
        for on in [false, true] {
            let mut screen = Screen::default();
            assert_write(&mut screen, on, true, on);
            assert_eq!(screen.delay_ms(), if on { 1500 } else { 400 });
            assert_ignored(&mut screen, on);
            let result = screen.sync::<()>(!on, false, || Ok(!on), |_| panic!("already matches"));
            assert_eq!(result, Ok(Some(!on)));
            assert_ignored(&mut screen, !on);
            assert_write(&mut screen, on, false, !on);
        }
    }

    #[test]
    fn manual_recovery_preserves_the_next_edge_after_auto_failure() {
        for on in [false, true] {
            let mut screen = Screen {
                stable: Some(!on),
                ..Screen::default()
            };
            assert_eq!(
                screen.sync(on, false, || Ok(!on), |_| Err("write")),
                Err("write")
            );
            assert_eq!(screen.stable, Some(on));
            assert_eq!(screen.dirty, Dirty::Auto);
            screen.finish_power(true);
            assert!(!screen.is_dirty());
            assert_ignored(&mut screen, on);
            assert_write(&mut screen, !on, false, on);
        }
    }

    #[test]
    fn failed_startup_does_not_override_manual_recovery() {
        for on in [false, true] {
            let mut screen = Screen::default();
            assert_eq!(
                screen.sync(on, true, || panic!("unexpected read"), |_| Err(())),
                Err(())
            );
            assert_eq!(screen.stable, Some(on));
            screen.finish_power(true);
            assert_ignored(&mut screen, on);
            assert_write(&mut screen, !on, false, on);
        }
    }

    #[test]
    fn auto_failure_retries_once_on_unchanged_or_reversed_screen() {
        for on in [false, true] {
            let mut screen = Screen {
                stable: Some(!on),
                ..Screen::default()
            };
            assert_eq!(screen.sync(on, false, || Ok(!on), |_| Err(())), Err(()));
            screen.finish_partial(false);
            screen.finish_partial(true);
            assert_eq!(screen.dirty, Dirty::Auto);
            for next in [on, !on] {
                let mut retry = screen;
                assert_write(&mut retry, next, false, !on);
                assert_ignored(&mut retry, next);
            }
        }
    }

    #[test]
    fn manual_failures_ignore_virtual_notifications_until_the_next_edge() {
        for on in [false, true] {
            let mut screen = Screen {
                stable: Some(on),
                ..Screen::default()
            };
            let manual_lights = !on;
            screen.finish_power(true);
            screen.finish_partial(false);
            assert_eq!(screen.dirty, Dirty::Manual);
            assert_ignored(&mut screen, on);
            assert!(screen.is_dirty());
            screen.finish_partial(true);
            assert_write(&mut screen, !on, false, manual_lights);

            screen.finish_power(false);
            assert_ignored(&mut screen, !on);
            assert!(screen.is_dirty());
            assert_write(&mut screen, on, false, on);
        }
    }

    #[test]
    fn failed_config_read_preserves_the_pending_edge() {
        let mut screen = Screen {
            stable: Some(false),
            ..Screen::default()
        };
        let result = screen.sync(true, false, || Err("read"), |_| panic!("unexpected write"));
        assert_eq!(result, Err("read"));
        assert_eq!(screen.stable, Some(false));
        assert_write(&mut screen, true, false, false);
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
