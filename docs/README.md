# Documentation

The [project README](../README.md) is the place to start for what the tools do.

## Using the tools

- [setup.md](setup.md): installing, permissions and drivers per system, first connection.
- [cli-reference.md](cli-reference.md): every `dmm-cli` command and option.
- [gui-reference.md](gui-reference.md): every `dmm-gui` panel, control and key.
- [supported-devices.md](supported-devices.md): the meters and cables, and how far each has been verified on hardware.

## How the code fits together

- [architecture.md](architecture.md): the crates, the path from a cable to a reading, the design decisions and a map of every module. Read it first.
- [ux-design.md](ux-design.md): the reasons behind what the GUI and the command line look like.
- [protocol.md](protocol.md): index of the wire-protocol specs, one per meter family, under [research/](research/).
- [detection-design.md](detection-design.md): how `auto` tells meters apart, and what each family is probed with.
- [capture-design.md](capture-design.md): the guided capture run a reporter uses to verify a meter, and its report.
- [layout-design.md](layout-design.md): how a window chooses the form of each part and where it goes.
- [localization-design.md](localization-design.md): what is translated, how, and what stays English.
- [keybindings-design.md](keybindings-design.md): global keys, and keys that stay the same key on any keyboard layout.
- [android-design.md](android-design.md): how the Android build fits together, and why.

## Doing the work

- [development.md](development.md): building, testing, the contributor-only tools, translations, releases and CI.
- [adding-devices.md](adding-devices.md): adding a meter, from finding its software to hardware verification.
- [CONTRIBUTING.md](../CONTRIBUTING.md): reporting a bug, sending a capture, sending a change.

## Open work

- [verification-backlog.md](verification-backlog.md): checks that need hardware or another system, and known defects. Each family's own checks are in `research/<family>/verification.md`.
- [future-improvements.md](future-improvements.md): ideas not yet built; [future-improvements-ruled-out.md](future-improvements-ruled-out.md) holds the ones set aside, with the reasons.
- [egui-upstream-opportunities.md](egui-upstream-opportunities.md): gaps found in egui, written up to file upstream.

## Research

- [research/](research/): per family, the wire protocol (`reverse-engineered-protocol.md`), how it was learned and from which sources (`reverse-engineering-approach.md`), and the open checks (`verification.md`).
- [research/new-device-candidates.md](research/new-device-candidates.md): meters looked at and not yet supported.
- [research/android-port.md](research/android-port.md): the feasibility study behind the Android build.
