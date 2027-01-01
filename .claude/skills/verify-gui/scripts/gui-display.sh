#!/usr/bin/env bash
# Drive dmm-gui on a private Xvfb display for headless visual checks.
#
# Never touches the live desktop: every child process gets DISPLAY=:N with
# WAYLAND_DISPLAY removed, so winit cannot pick the Wayland backend and open a
# window on the user's screen. The caller's own DISPLAY/WAYLAND_DISPLAY are
# never modified.
set -euo pipefail
# Byte semantics for every [0-9] below: digit ranges are locale-collated, so
# under a UTF-8 locale Arabic-Indic digits and '²' pass an ASCII-looking class.
export LC_ALL=C

# No /tmp fallback: a predictable, world-writable path could be pre-planted.
STATE="${VERIFY_GUI_STATE:-${XDG_RUNTIME_DIR:?verify-gui needs XDG_RUNTIME_DIR}/verify-gui}"
# A relative XDG_CONFIG_HOME is ignored by the app, which then reads the
# user's real settings.json.
case "$STATE" in /*) ;; *) echo "gui-display: VERIFY_GUI_STATE must be absolute" >&2; exit 1 ;; esac
CONFIG="$STATE/config" # private XDG_CONFIG_HOME so the user's settings.json is untouched
LOG="$STATE/gui.log"
# Root window WxHxDEPTH. 'start' reuses a running Xvfb, so change this only
# after a 'stop'. The default holds the default dmm-gui window at 1x with margin.
GEOMETRY="${VERIFY_GUI_GEOMETRY:-1600x1000x24}"
DISPLAY_MIN=99          # :0 and :1 belong to the user's real session
DISPLAY_MAX=110         # give up rather than wander into unknown displays
XVFB_TRIES=50           # x 0.1s = 5s for the X server to accept clients
WINDOW_TIMEOUT=20       # seconds for the window to map (cold debug start)
FIRST_FRAMES=3          # seconds, at most, for the device to connect or fail
FIRST_SAMPLES=0.5       # seconds after the connect for the first samples to draw
SETTLE_POLL=0.2         # seconds between the captures settle compares
INPUT_TIMEOUT=10        # seconds any one xdotool key or type chain may take
CHORD_HOLD=0.3          # seconds: longer than one egui frame, shorter than key repeat
RESIZE_TIMEOUT=5        # seconds: --sync hangs if the app resizes back before the first poll
GUI_EXIT_TRIES=30       # x 0.1s = 3s to exit on SIGTERM before SIGKILL
MIN_PNG_BYTES=1024      # smaller means a truncated or failed capture
MIN_COLORS=100          # a real frame has many colours; a flat fill has one

die() { echo "verify-gui: $*" >&2; exit 1; }

require() {
	local t missing=()
	for t in "$@"; do command -v "$t" >/dev/null 2>&1 || missing+=("$t"); done
	((${#missing[@]} == 0)) ||
		die "missing tool(s): ${missing[*]} — ask the user to run: sudo apt install xvfb xdotool imagemagick python3-pil"
}

state_get() { if [ -f "$STATE/$1" ]; then cat "$STATE/$1"; fi; }
# A pid read from a state file is data: it must be a positive integer (never
# -1 or 0, which would signal every process) and, where we kill, still be the
# program we started rather than a reused pid.
alive() { [[ "${1:-}" =~ ^[1-9][0-9]*$ ]] && kill -0 "$1" 2>/dev/null; }
alive_as() { alive "${1:-}" && [ "$(cat "/proc/$1/comm" 2>/dev/null)" = "$2" ]; }

need_display() {
	local d
	d="$(state_get display)"
	[ -n "$d" ] && alive_as "$(state_get xvfb.pid)" Xvfb || die "no private display — run 'start' first"
	# Only a display this script could have started: a tampered state file must
	# never point input or capture at the user's real session.
	[[ "$d" =~ ^:[0-9]+$ ]] && ((${d#:} >= DISPLAY_MIN && ${d#:} <= DISPLAY_MAX)) || die "refusing display '$d'"
	echo "$d"
}

need_wid() {
	local w
	w="$(state_get wid)"
	[ -n "$w" ] && alive_as "$(state_get gui.pid)" dmm-gui || die "no running dmm-gui — run 'run' first"
	# The id reaches xdotool as an argument: a tampered state file must not smuggle flags.
	[[ "$w" =~ ^[0-9]+$ ]] || die "refusing window id '$w'"
	echo "$w"
}

# Run a command against the private display only.
onx() {
	local d
	d="$(need_display)" || exit 1 # a die inside the substitution must not leave DISPLAY empty
	env -u WAYLAND_DISPLAY DISPLAY="$d" "$@"
}

kill_gui() {
	local pid i
	pid="$(state_get gui.pid)"
	if alive_as "$pid" dmm-gui; then
		kill "$pid" 2>/dev/null || true
		for ((i = 0; i < GUI_EXIT_TRIES; i++)); do
			alive_as "$pid" dmm-gui || break
			sleep 0.1
		done
		alive_as "$pid" dmm-gui && kill -9 "$pid" 2>/dev/null || true
	fi
	rm -f "$STATE/gui.pid" "$STATE/wid"
}

cmd_start() {
	require Xvfb xdotool
	# Bounded to five digits per axis: a typo must not ask Xvfb for gigabytes.
	[[ "$GEOMETRY" =~ ^[1-9][0-9]{0,4}x[1-9][0-9]{0,4}x(8|16|24)$ ]] ||
		die "VERIFY_GUI_GEOMETRY must be WxHxDEPTH with depth 8, 16 or 24 (got '$GEOMETRY')"
	mkdir -p -m 700 "$STATE"
	[ -O "$STATE" ] && [ ! -L "$STATE" ] || die "state dir $STATE is not ours"
	chmod 700 "$STATE"
	mkdir -p -m 700 "$CONFIG"
	local disp pid n i
	disp="$(state_get display)"
	pid="$(state_get xvfb.pid)"
	if [ -n "$disp" ] && alive_as "$pid" Xvfb; then
		echo "reusing private display $disp (Xvfb pid $pid)"
		return 0
	fi
	# Xvfb itself claims the display: a second 'start' in the same moment, with
	# a state dir of its own, loses it and takes the next one. Ours is up once
	# it has written its number. -displayfd leaves out the lock file, so a
	# display in use shows by its socket.
	for ((n = DISPLAY_MIN; n <= DISPLAY_MAX; n++)); do
		[ ! -e "/tmp/.X$n-lock" ] && [ ! -e "/tmp/.X11-unix/X$n" ] || continue
		disp=":$n"
		rm -f "$STATE/display" "$STATE/xvfb.pid" "$STATE/xvfb.ready"
		env -u WAYLAND_DISPLAY Xvfb "$disp" -displayfd 3 -screen 0 "$GEOMETRY" -nolisten tcp \
			3>"$STATE/xvfb.ready" >"$STATE/xvfb.log" 2>&1 &
		pid=$!
		echo "$pid" >"$STATE/xvfb.pid" # at once, so 'stop' finds it if this is interrupted
		for ((i = 0; i < XVFB_TRIES; i++)); do
			if [ "$(state_get xvfb.ready)" = "$n" ]; then
				echo "$disp" >"$STATE/display"
				echo "started private display $disp (Xvfb pid $pid, ${GEOMETRY%x*})"
				return 0
			fi
			alive "$pid" || continue 2
			sleep 0.1
		done
		kill "$pid" 2>/dev/null || true
		rm -f "$STATE/xvfb.pid"
		die "Xvfb on $disp did not come up; see $STATE/xvfb.log"
	done
	rm -f "$STATE/xvfb.pid"
	die "no display between :$DISPLAY_MIN and :$DISPLAY_MAX could be started; see $STATE/xvfb.log"
}

cmd_run() {
	require xdotool cargo
	local root disp pid wid i dev="" replay=0 scenario=0
	root="${CLAUDE_PROJECT_DIR:-$(git rev-parse --show-toplevel)}"
	[ -f "$root/Cargo.toml" ] || die "no Cargo.toml in $root"
	local script_dir
	script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
	[ -x "$script_dir/blocked-browser.sh" ] || die "missing $script_dir/blocked-browser.sh"
	# webbrowser splits $BROWSER on ':' and whitespace; a path containing either
	# would silently fall through to xdg-open and the user's real browser.
	case "$script_dir" in *[:[:space:]]*) die "skill path must not contain ':' or spaces: $script_dir" ;; esac
	local args=("$@")
	for ((i = 0; i < ${#args[@]}; i++)); do
		case "${args[i]}" in
		--device) dev="${args[i + 1]:-}" ;;
		--device=*) dev="${args[i]#--device=}" ;;
		# A recording names its own meter and opens no cable, so it neither
		# takes the --device mock default nor counts as hardware; nor does an
		# imported file, which opens no meter at all.
		--replay | --replay=* | --import | --import=*) replay=1 ;;
		# Opens no hardware and scans no radio whatever --device says: a
		# simulated meter aside, every Connect fails, and the scan's devices
		# are made up.
		--bluetooth-scenario | --bluetooth-scenario=*) scenario=1 ;;
		esac
	done
	# With the hardware grant and no --device, the app opens what settings.json
	# names, as a user's launch does — no "(--device)" mark on the Device row.
	# The mock-only flags then need that saved device to be simulated: the app
	# refuses them on anything else, as nothing implies the mock.
	if [ "$scenario" = 1 ]; then
		:
	elif [ -z "$dev" ] && [ "$replay" = 0 ] && [ "${VERIFY_GUI_ALLOW_HW:-0}" != 1 ]; then
		args=(--device mock ${args[@]+"${args[@]}"})
	elif [ -n "$dev" ] && [ "${VERIFY_GUI_ALLOW_HW:-0}" != 1 ]; then
		# Real meters need the user's go-ahead (CLAUDE.md); this grant is prompt-free.
		# `mock` and `mock-*` are simulated: a registry test keeps any name with
		# that prefix off every entry that needs hardware.
		case "$dev" in
		mock | mock-*) ;;
		*) die "--device $dev would open real hardware; ask the user, then set VERIFY_GUI_ALLOW_HW=1" ;;
		esac
	fi
	cmd_start
	kill_gui
	(cd "$root" && cargo build -q -p dmm-gui) || die "cargo build -p dmm-gui failed"
	disp="$(need_display)"
	# BROWSER keeps the app's hyperlinks off the user's real browser: the
	# webbrowser crate tries it before xdg-open; the stub logs the URL instead.
	# A dead session-bus address keeps the CSV save dialog (rfd, via the
	# xdg-desktop-portal) and AccessKit off the user's desktop; unsetting the
	# variable is not enough because zbus falls back to $XDG_RUNTIME_DIR/bus.
	# GDK_BACKEND=x11 pins that fallback (GTK) to DISPLAY: with WAYLAND_DISPLAY
	# unset, GTK still connects to the default wayland-0 socket, i.e. the user's
	# compositor. The log is opened for append so the stub's lines survive.
	: >"$LOG"
	env -u WAYLAND_DISPLAY DISPLAY="$disp" XDG_SESSION_TYPE=x11 LIBGL_ALWAYS_SOFTWARE=1 \
		GDK_BACKEND=x11 XDG_CONFIG_HOME="$CONFIG" XDG_DATA_HOME="$CONFIG/data" \
		RUST_LOG=dmm_gui=info BROWSER="$script_dir/blocked-browser.sh" VERIFY_GUI_LOG="$LOG" \
		DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/verify-gui-no-bus \
		"$root/target/debug/dmm-gui" "${args[@]}" >>"$LOG" 2>&1 &
	pid=$!
	echo "$pid" >"$STATE/gui.pid"
	wid="$(env -u WAYLAND_DISPLAY DISPLAY="$disp" timeout "$WINDOW_TIMEOUT" \
		xdotool search --sync --onlyvisible --pid "$pid" 2>/dev/null | head -1 || true)"
	if [ -z "$wid" ]; then
		kill_gui
		die "no window on $disp within ${WINDOW_TIMEOUT}s — dmm-gui died or drew elsewhere; log: $LOG"
	fi
	echo "$wid" >"$STATE/wid"
	# Xvfb puts the pointer mid-screen, on the graph's minimap, whose tooltip
	# then shows in every shot. Park it in the bottom-right corner, outside the
	# window unless that fills the screen. It must wait for the window: Xvfb
	# resets the pointer when its last client leaves.
	local sw sh
	read -r sw sh < <(onx xdotool getdisplaygeometry) && [[ "$sw" =~ ^[0-9]+$ && "$sh" =~ ^[0-9]+$ ]] ||
		{ kill_gui; die "could not read the display size"; }
	onx xdotool mousemove --screen 0 "$((sw - 1))" "$((sh - 1))" || { kill_gui; die "could not park the pointer"; }
	# Until the app logs the connect or the failure, FIRST_FRAMES at most (a
	# settings-only session logs neither), then a moment for samples to draw.
	for ((i = 0; i < FIRST_FRAMES * 10; i++)); do
		grep -qF -e 'UI: connected to' -e 'UI: error:' "$LOG" 2>/dev/null && break
		sleep 0.1
	done
	sleep "$FIRST_SAMPLES"
	echo "launched dmm-gui ${args[*]} on $disp (pid $pid)"
	echo "WID=$wid"
	echo "log: $LOG"
}

cmd_shot() {
	require import convert
	local out="${1:-}" root="${2:-}" size w geom X Y WIDTH HEIGHT
	[ -n "$out" ] || die "usage: shot <out.png> [--root]"
	# A plain .png path only: ImageMagick would take "txt:/path" or a ".json"
	# suffix as a coder and write any file the user can, with no prompt, and
	# the crop reads the file back, where "@list", globs and "%d" expand.
	[[ "$out" =~ ^[A-Za-z0-9_./][A-Za-z0-9_./-]*$ ]] || die "shot needs a plain .png path"
	case "$out" in
	*.png) ;;
	*) die "shot writes .png only" ;;
	esac
	case "$root" in "" | --root) ;; *) die "usage: shot <out.png> [--root]" ;; esac
	[ ! -L "$out" ] || die "refusing symlink $out"
	onx import -window root "$out" || die "import failed — is the private display up?"
	[ -f "$out" ] || die "no screenshot written to $out"
	# Cropped to the app's window unless --root: the rest of the display is
	# black. The crop is of the root capture, not the window alone, so a
	# dialog drawn over the app stays in; --root keeps what lies outside it,
	# such as a second viewport. With no app running, the whole display.
	w="$(state_get wid)"
	if [ -z "$root" ] && [[ "$w" =~ ^[0-9]+$ ]] && alive_as "$(state_get gui.pid)" dmm-gui; then
		geom="$(onx xdotool getwindowgeometry --shell "$w" 2>/dev/null)" || geom=""
		X="$(sed -n 's/^X=\([0-9]\{1,\}\)$/\1/p;T;q' <<<"$geom")"
		Y="$(sed -n 's/^Y=\([0-9]\{1,\}\)$/\1/p;T;q' <<<"$geom")"
		WIDTH="$(sed -n 's/^WIDTH=\([0-9]\{1,\}\)$/\1/p;T;q' <<<"$geom")"
		HEIGHT="$(sed -n 's/^HEIGHT=\([0-9]\{1,\}\)$/\1/p;T;q' <<<"$geom")"
		if [ -n "$X" ] && [ -n "$Y" ] && [ -n "$WIDTH" ] && [ -n "$HEIGHT" ]; then
			convert "$out" -crop "${WIDTH}x${HEIGHT}+${X}+${Y}" +repage "$out" ||
				die "cropping $out to the window failed"
		fi
	fi
	size="$(stat -c %s "$out")"
	[ "$size" -ge "$MIN_PNG_BYTES" ] ||
		die "screenshot $out is ${size}B (< ${MIN_PNG_BYTES}B) — capture failed"
	echo "wrote $out (${size} bytes)"
}

cmd_key() {
	require xdotool
	local chord="${1:-}" wid key m i
	[ -n "$chord" ] || die "usage: key <chord>   e.g. ctrl+shift+c, ctrl+o, space"
	[[ "$chord" =~ ^[A-Za-z0-9_]+(\+[A-Za-z0-9_]+)*$ ]] || die "chord must be keysyms joined by '+', e.g. ctrl+shift+c"
	wid="$(need_wid)"
	local parts=() mods=() cmd=()
	IFS='+' read -r -a parts <<<"$chord"
	key="${parts[-1]}"
	# xdotool reads a word it knows as a command, which ends the key chain:
	# `key exec` would run a program, `key selectwindow` wait for ever.
	case "${key,,}" in
	exec | type | sleep | key | keydown | keyup | search | selectwindow | behave | behave_screen_edge | \
		click | set_* | get* | window* | mouse* | set_desktop* | *desktop*)
		die "'$key' is an xdotool command, not a key" ;;
	esac
	for m in "${parts[@]:0:${#parts[@]}-1}"; do
		case "${m,,}" in
		ctrl | control) mods+=(ctrl) ;;
		shift) mods+=(shift) ;;
		alt) mods+=(alt) ;;
		super | meta | cmd) mods+=(super) ;;
		*) die "unknown modifier '$m' in '$chord' (ctrl, shift, alt, super)" ;;
		esac
	done
	onx xdotool windowactivate --sync "$wid" >/dev/null 2>&1 || true # no WM on Xvfb; focus is what matters
	onx xdotool windowfocus --sync "$wid" || die "could not focus window $wid"
	# Hold the modifiers across a frame: egui reads its modifier snapshot when the
	# frame runs, so a chord released within a millisecond can arrive bare. A bare
	# key needs no hold: egui reads the press from the event itself.
	for m in ${mods[@]+"${mods[@]}"}; do cmd+=(keydown "$m"); done
	cmd+=(key "$key")
	((${#mods[@]} == 0)) || cmd+=(sleep "$CHORD_HOLD")
	for ((i = ${#mods[@]} - 1; i >= 0; i--)); do cmd+=(keyup "${mods[i]}"); done
	onx timeout "$INPUT_TIMEOUT" xdotool "${cmd[@]}" || {
		# A chain that failed mid-way can leave a modifier held, turning every
		# later key and typed note on this display into shortcuts.
		onx xdotool keyup ctrl shift alt super >/dev/null 2>&1 || true
		die "xdotool failed to send '$chord'"
	}
	echo "sent $chord to window $wid"
}

cmd_type() {
	require xdotool
	local text="${1:-}" wid
	# Plain text only, as keystrokes into the app: no newline (it would press
	# Return), no leading '-' (xdotool would read an option), no '/' (a path is
	# never a note, and a save dialog would take one), and bounded.
	local re='^[A-Za-z0-9 .,:;()%+=_-]{1,200}$'
	[ $# -eq 1 ] || die "usage: type <text>   (one quoted argument)"
	[[ "$text" =~ $re ]] || die "type takes 1-200 letters, digits, spaces and .,:;()%+=_-"
	[[ "$text" != -* ]] || die "type text must not start with '-'"
	wid="$(need_wid)"
	onx xdotool windowactivate --sync "$wid" >/dev/null 2>&1 || true # no WM on Xvfb; focus is what matters
	onx xdotool windowfocus --sync "$wid" || die "could not focus window $wid"
	onx timeout "$INPUT_TIMEOUT" xdotool type --clearmodifiers --delay 20 -- "$text" ||
		die "xdotool failed to type into window $wid"
	echo "typed ${#text} characters into window $wid"
}

# Capture the display until two captures in a row are identical, `seconds` at
# most: a key, click or resize has been drawn once nothing moves any more.
cmd_settle() {
	require import convert
	local limit="${1:-5}" prev="$STATE/settle-$$-a.png" cur="$STATE/settle-$$-b.png" i delta
	[[ "$limit" =~ ^[1-9][0-9]?$ ]] || die "usage: settle [seconds]   (1-99, default 5)"
	need_display >/dev/null
	# Removed first: import writes through a link planted at either name.
	rm -f "$prev" "$cur"
	onx import -window root "$prev" || die "import failed — is the private display up?"
	for ((i = 0; i < limit * 5; i++)); do
		sleep "$SETTLE_POLL"
		onx import -window root "$cur" || die "import failed — is the private display up?"
		# The largest channel difference, not `compare -metric AE`: ImageMagick
		# 7.1.2 reports AE as a fraction, 0.004 for one pixel one level off.
		delta="$(convert "$prev" "$cur" -alpha off -compose difference -composite \
			-separate -evaluate-sequence max -format '%[max]' info:)"
		if [ "$delta" = 0 ]; then
			rm -f "$prev" "$cur"
			echo "settled"
			return 0
		fi
		mv "$cur" "$prev"
	done
	rm -f "$prev" "$cur"
	die "still changing after ${limit}s — a live device redraws every sample; shoot without settling"
}

# Wait for `text` to appear in the app's log, `seconds` at most.
cmd_wait_log() {
	local text="${1:-}" limit="${2:-30}" i
	local re='^[A-Za-z0-9 .,:;()_-]{1,80}$'
	[[ "$text" =~ $re ]] && [[ "$limit" =~ ^[1-9][0-9]?$ ]] ||
		die "usage: wait-log <text> [seconds]   (letters, digits, spaces and .,:;()_-; 1-99 s)"
	for ((i = 0; i < limit * 10; i++)); do
		if grep -qF -- "$text" "$LOG" 2>/dev/null; then
			echo "found '$text' in the log"
			return 0
		fi
		alive_as "$(state_get gui.pid)" dmm-gui || die "dmm-gui exited before '$text' reached the log: $LOG"
		sleep 0.1
	done
	die "no '$text' in $LOG within ${limit}s"
}

cmd_click() {
	require xdotool
	local x="${1:-}" y="${2:-}" side="${3:-left}" btn wid
	[[ "$x" =~ ^[0-9]+$ ]] && [[ "$y" =~ ^[0-9]+$ ]] || die "usage: click <x> <y> [left|right]   (window-relative pixels)"
	case "$side" in
	left) btn=1 ;;
	right) btn=3 ;;
	*) die "usage: click <x> <y> [left|right]   (window-relative pixels)" ;;
	esac
	wid="$(need_wid)"
	# Hold the button across a frame, as a hand does: a press and release that
	# land in the same egui frame register as a click but never as the button
	# being down, which is what the minimap pans on.
	onx xdotool mousemove --window "$wid" "$x" "$y" mousedown "$btn" sleep "$CHORD_HOLD" mouseup "$btn" || {
		# A chain that failed mid-way can leave the button held, silently turning
		# every later click on this display into a drag.
		onx xdotool mouseup "$btn" >/dev/null 2>&1 || true
		die "click at $x,$y failed"
	}
	echo "clicked $x,$y ($side) in window $wid"
}

cmd_wheel() {
	require xdotool
	local x="${1:-}" y="${2:-}" dir="${3:-down}" mod="${4:-}" wid btn
	local usage="usage: wheel <x> <y> [up|down] [ctrl]   (window-relative pixels)"
	[[ "$x" =~ ^[0-9]+$ ]] && [[ "$y" =~ ^[0-9]+$ ]] || die "$usage"
	case "$dir" in
	up) btn=4 ;;
	down) btn=5 ;;
	*) die "$usage — direction is 'up' or 'down'" ;;
	esac
	[ -z "$mod" ] || [ "$mod" = ctrl ] || die "$usage — the only modifier is 'ctrl'"
	wid="$(need_wid)"
	onx xdotool mousemove --window "$wid" "$x" "$y" || die "could not move the pointer to $x,$y"
	if [ "$mod" = ctrl ]; then
		# Hold Ctrl across a frame as cmd_key does: egui reads its modifier snapshot
		# when the frame runs, so a chord released within a millisecond arrives bare.
		onx xdotool keydown ctrl sleep "$CHORD_HOLD" click "$btn" sleep "$CHORD_HOLD" keyup ctrl || {
			# A chain that failed mid-way can leave Ctrl held, silently tainting
			# every later key, click and shot on this display.
			onx xdotool keyup ctrl >/dev/null 2>&1 || true
			die "ctrl+wheel $dir at $x,$y failed"
		}
	else
		onx xdotool click "$btn" || die "wheel $dir at $x,$y failed"
	fi
	echo "sent ${mod:+ctrl+}wheel $dir at $x,$y in window $wid"
}

cmd_resize() {
	require xdotool
	local w="${1:-}" h="${2:-}" wid geom gw gh
	[[ "$w" =~ ^[1-9][0-9]*$ ]] && [[ "$h" =~ ^[1-9][0-9]*$ ]] ||
		die "usage: resize <width> <height>   (positive integers, pixels at 1x)"
	wid="$(need_wid)"
	onx timeout "$RESIZE_TIMEOUT" xdotool windowsize --sync "$wid" "$w" "$h" ||
		die "could not resize window $wid to ${w}x${h}"
	# No WM on Xvfb, so the app's MinInnerSize hint is not enforced; give the app a
	# frame to re-grow a window below its own minimum and report what it settled on.
	sleep "$CHORD_HOLD"
	geom="$(onx xdotool getwindowgeometry --shell "$wid")" || die "could not read the geometry of window $wid"
	gw="$(printf '%s\n' "$geom" | sed -n 's/^WIDTH=\([0-9]\{1,\}\)$/\1/p')"
	gh="$(printf '%s\n' "$geom" | sed -n 's/^HEIGHT=\([0-9]\{1,\}\)$/\1/p')"
	[ -n "$gw" ] && [ -n "$gh" ] || die "xdotool reported no size for window $wid"
	echo "window $wid is ${gw}x${gh} (asked ${w}x${h})"
}

cmd_stop() {
	kill_gui
	local pid
	pid="$(state_get xvfb.pid)"
	if alive_as "$pid" Xvfb; then
		kill "$pid" 2>/dev/null || true
		echo "stopped Xvfb (pid $pid) on $(state_get display)"
	else
		echo "nothing running"
	fi
	rm -f "$STATE/display" "$STATE/xvfb.pid"
}

cmd_status() {
	local d xp gp w
	d="$(state_get display)" xp="$(state_get xvfb.pid)"
	gp="$(state_get gui.pid)" w="$(state_get wid)"
	echo "state dir: $STATE"
	echo "display:   ${d:-none} (Xvfb pid ${xp:-none}, $(alive "$xp" && echo running || echo down))"
	echo "dmm-gui:   pid ${gp:-none} ($(alive "$gp" && echo running || echo down)), window id ${w:-none}"
	echo "log:       $LOG"
}

cmd_selftest() {
	require Xvfb xdotool import convert
	local png="$STATE/selftest.png" colors rc=0
	cmd_start
	cmd_run --device mock
	cmd_shot "$png"
	if python3 -c "import PIL" >/dev/null 2>&1; then
		colors="$(python3 -c 'import sys;from PIL import Image;print(len(Image.open(sys.argv[1]).convert("RGB").getcolors(1 << 24) or []))' "$png")"
	else
		colors="$(identify -format %k "$png")"
	fi
	[ "$colors" -gt "$MIN_COLORS" ] || rc=1
	cmd_stop
	[ "$rc" = 0 ] || die "screenshot has only $colors unique colours (<= $MIN_COLORS) — the window did not render"
	echo "$png: $colors unique colours"
	echo "selftest OK"
}

sub="${1:-}"
shift || true
case "$sub" in
start | run | shot | key | type | click | wheel | resize | settle | stop | status | selftest) "cmd_$sub" "$@" ;;
wait-log) cmd_wait_log "$@" ;;
*) die "usage: $(basename "$0") {start|run [dmm-gui args...]|shot <out.png> [--root]|key <chord>|type <text>|click <x> <y> [left|right]|wheel <x> <y> [up|down] [ctrl]|resize <width> <height>|settle [seconds]|wait-log <text> [seconds]|stop|status|selftest}" ;;
esac
