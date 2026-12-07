//! Data-only Wii AV encoder contract from C libogc 7d4b8b3e video.c:
//! 2248–2314, 2513–2522. No GPIO/I²C backend or hardware writes are enabled.
//!
//! Physical enablement requires a bounded serialized bus worker (not VI IRQ),
//! STOP/release on faults, and supervised analog/connector qualification.

type Write = (u8, &'static [u8]);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Output {
    tv_standard: u32,
    component: bool,
}

impl Output {
    const fn selector(self) -> &'static [u8] {
        match (self.tv_standard, self.component) {
            (1 | 5, false) => &[0x02],
            (1 | 5, true) => &[0x22],
            (2, false) => &[0x01],
            (2, true) => &[0x21],
            (_, false) => &[0x00],
            (_, true) => &[0x20],
        }
    }

    const fn eurgb60_filter(self) -> &'static [u8] {
        if self.tv_standard == 5 { &[1] } else { &[0] }
    }
}

const GAMMA: &[u8] = &[
    0x10, 0, 0x10, 0, 0x10, 0, 0x10, 0, 0x10, 0, 0x10, 0, 0x10, 0x20, 0x40, 0x60, 0x80, 0xa0, 0xeb,
    0x10, 0, 0x20, 0, 0x40, 0, 0x60, 0, 0x80, 0, 0xa0, 0, 0xeb, 0,
];

const fn startup(output: Output) -> [Write; 15] {
    [
        (0x6a, &[1]),
        (0x65, &[3]),
        (0x01, output.selector()),
        (0x00, &[0]),
        (0x71, &[0x8e, 0x8e]),
        (0x02, &[7]),
        (0x05, &[0, 0]),
        (0x08, &[0, 0]),
        (0x7a, &[0, 0, 0, 0]),
        (0x40, &[0; 0x1a]),
        (0x0a, &[0]),
        (0x03, &[1]),
        (0x10, GAMMA),
        (0x04, &[1]),
        (0x6e, output.eurgb60_filter()),
    ]
}

fn after_mode_or_connector_change(previous: Output, current: Output) -> [Option<Write>; 2] {
    [
        (previous != current).then(|| (0x01, current.selector())),
        (previous.tv_standard != current.tv_standard).then(|| (0x6e, current.eurgb60_filter())),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eurgb60_component_startup_matches_pinned_encoder_bytes() {
        let mut wire = std::vec::Vec::new();
        for (address, bytes) in startup(Output {
            tv_standard: 5,
            component: true,
        }) {
            wire.extend([address, bytes.len() as u8]);
            wire.extend(bytes);
        }
        let golden = [
            "6a0101",
            "650103",
            "010122",
            "000100",
            "71028e8e",
            "020107",
            "05020000",
            "08020000",
            "7a0400000000",
            "401a",
            "0000000000000000000000000000000000000000000000000000",
            "0a0100",
            "030101",
            "1021",
            "1000100010001000100010001020406080a0eb10002000400060008000a000eb00",
            "040101",
            "6e0101",
        ]
        .concat();
        let actual = wire
            .iter()
            .map(|byte| std::format!("{byte:02x}"))
            .collect::<std::string::String>();
        assert_eq!(actual, golden);
    }

    #[test]
    fn idle_has_no_writes_and_connector_or_standard_changes_are_selective() {
        let ntsc = Output {
            tv_standard: 0,
            component: false,
        };
        let component = Output {
            component: true,
            ..ntsc
        };
        let pal60 = Output {
            tv_standard: 5,
            ..component
        };
        let mpal = Output {
            tv_standard: 2,
            ..component
        };
        assert_eq!(after_mode_or_connector_change(ntsc, ntsc), [None, None]);
        assert_eq!(
            after_mode_or_connector_change(ntsc, component),
            [Some((1, &[0x20][..])), None]
        );
        assert_eq!(
            after_mode_or_connector_change(component, pal60),
            [Some((1, &[0x22][..])), Some((0x6e, &[1][..]))]
        );
        assert_eq!(
            after_mode_or_connector_change(pal60, mpal),
            [Some((1, &[0x21][..])), Some((0x6e, &[0][..]))]
        );
    }
}
