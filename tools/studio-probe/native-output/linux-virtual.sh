#!/usr/bin/env bash
set -euo pipefail

probe_dir=$(cd -- "$(dirname -- "$0")" && pwd)
cd -- "$probe_dir"
if [[ ${1-} != --private ]]; then
  cargo +1.98.0 build --locked --target-dir "$probe_dir/target" >&2
  # Short path to stay within the Unix socket pathname limit.
  fixture=$(mktemp -d /tmp/gno.XXXXXX)
  trap 'rm -rf -- "$fixture"' EXIT

  # Isolate all launched test processes, including D-Bus and WirePlumber.
  unset PULSE_SINK PULSE_SOURCE PIPEWIRE_CONFIG_DIR PIPEWIRE_CONFIG_NAME PIPEWIRE_MODULE_DIR
  export HOME="$fixture/home"
  export XDG_RUNTIME_DIR="$fixture/run" XDG_CONFIG_HOME="$fixture/config"
  export XDG_DATA_HOME="$fixture/data" XDG_CACHE_HOME="$fixture/cache" XDG_STATE_HOME="$fixture/state"
  export PIPEWIRE_RUNTIME_DIR="$XDG_RUNTIME_DIR" PULSE_RUNTIME_PATH="$XDG_RUNTIME_DIR/pulse"
  export PIPEWIRE_REMOTE=pipewire-0 PULSE_SERVER="unix:$PULSE_RUNTIME_PATH/native"
  export ALSA_CONFIG_PATH="$fixture/alsa.conf" LC_ALL=C
  export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$fixture/no-system-bus"
  mkdir -m 700 -- "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME"

  export GRIMORIA_NATIVE_PARENT_MOUNT_NS
  GRIMORIA_NATIVE_PARENT_MOUNT_NS=$(readlink /proc/self/ns/mnt)
  unshare --user --map-current-user --keep-caps --mount --propagation private --net -- dbus-run-session -- "$probe_dir/linux-virtual.sh" --private "$fixture"
  exit
fi
if [[ -z ${GRIMORIA_NATIVE_PARENT_MOUNT_NS-} || $(readlink /proc/self/ns/mnt) == "$GRIMORIA_NATIVE_PARENT_MOUNT_NS" ]]; then
  printf 'The fixture requires a private mount namespace.\n' >&2
  exit 1
fi
if [[ -d /dev/snd ]]; then
  mount -t tmpfs -o size=1m,mode=755 tmpfs /dev/snd
fi
probe="$probe_dir/target/debug/grimoria-native-output"
fixture=$2
services=()
cleanup() {
  for service in "${services[@]}"; do kill "$service" 2>/dev/null || true; done
  for service in "${services[@]}"; do wait "$service" 2>/dev/null || true; done
}
trap cleanup EXIT

pipewire >"$fixture/pipewire.log" 2>&1 &
services+=("$!")
pipewire-pulse >"$fixture/pulse.log" 2>&1 &
services+=("$!")
wireplumber --profile=policy >"$fixture/wireplumber.log" 2>&1 &
services+=("$!")
for _ in {1..50}; do
  if pactl info >/dev/null 2>&1; then break; fi
  sleep 0.1
done
if ! pactl info >/dev/null 2>&1; then
  cat "$fixture/pipewire.log" "$fixture/pulse.log" "$fixture/wireplumber.log" >&2
  exit 1
fi

pactl load-module module-null-sink sink_name=grimoria_native_program >/dev/null
pactl load-module module-null-sink sink_name=grimoria_native_monitor >/dev/null
sinks=$(pactl list short sinks | cut -f 2 | sort)
if [[ $sinks != $'grimoria_native_monitor\ngrimoria_native_program' ]]; then
  printf 'Private Pulse server exposed unexpected sinks:\n%s\n' "$sinks" >&2
  exit 1
fi

write_alsa_config() {
  # Only these two PCM names exist in this ALSA config. The second can be
  # pointed at Program to simulate a driver or runtime aliasing both devices.
  cat >"$ALSA_CONFIG_PATH" <<CONFIG
defaults.namehint.showall on
pcm_type.pulse { lib "libasound_module_pcm_pulse.so" }
pcm.grimoria_program {
  type pulse
  server "$PULSE_SERVER"
  device "grimoria_native_program"
  hint { show on description "Grimoria Program (virtual)" }
}
pcm.grimoria_monitor {
  type pulse
  server "$PULSE_SERVER"
  device "$1"
  hint { show on description "Grimoria Monitor (virtual)" }
}
CONFIG
}

capture() {
  local scenario=$1 program_pid monitor_pid
  parec --device=grimoria_native_program.monitor --rate=48000 --channels=1 --format=s16le --latency-msec=50 --raw >"$fixture/$scenario-program.raw" &
  program_pid=$!
  services+=("$program_pid")
  parec --device=grimoria_native_monitor.monitor --rate=48000 --channels=1 --format=s16le --latency-msec=50 --raw >"$fixture/$scenario-monitor.raw" &
  monitor_pid=$!
  services+=("$monitor_pid")
  for _ in {1..50}; do
    if [[ $(pactl list short source-outputs | wc -l) == 2 ]]; then break; fi
    sleep 0.1
  done
  [[ $(pactl list short source-outputs | wc -l) == 2 ]]
  sleep 0.3
  timeout 12s "$probe" --play 'alsa:grimoria_program' 'alsa:grimoria_monitor' >&2
  sleep 0.6
  kill "$program_pid" "$monitor_pid"
  wait "$program_pid" "$monitor_pid" 2>/dev/null || true
  services=("${services[@]:0:3}")
}

write_alsa_config grimoria_native_monitor
device_list=$("$probe" --list)
printf '%s\n' "$device_list" >&2
if [[ $(cut -f 1 <<<"$device_list" | sort) != $'alsa:grimoria_monitor\nalsa:grimoria_program' ]]; then
  printf 'Private ALSA configuration exposed unexpected devices.\n' >&2
  exit 1
fi
if "$probe" --play 'alsa:grimoria_program' 'alsa:grimoria_program' >"$fixture/same.log" 2>&1; then
  printf 'The fixture accepted the same endpoint for both streams.\n' >&2
  exit 1
fi
grep -q 'Program and Monitor require distinct device IDs' "$fixture/same.log"
capture separate
write_alsa_config grimoria_native_program
capture aliased

node --input-type=module - "$fixture" <<'JS'
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { measureRoutes } from '../measure.mjs';

const directory = process.argv[2];
function measure(scenario) {
  const { program, monitor, sampleRate, markerThreshold, resolutionMs } = measureRoutes(
    readFileSync(join(directory, `${scenario}-program.raw`)),
    readFileSync(join(directory, `${scenario}-monitor.raw`)),
  );
  const roomTone = program.markers.program;
  const headphoneTone = monitor.markers.monitor;
  let status = 'unconfirmed';
  if (!program.sampledMs || !monitor.sampledMs) status = 'missing';
  else if (program.markers.monitor.blocksDetected || monitor.markers.program.blocksDetected) status = 'bleed';
  else if (roomTone.blocksDetected >= 20 && headphoneTone.blocksDetected >= 20 &&
    roomTone.gaps === 0 && headphoneTone.gaps === 0 &&
    Math.abs(roomTone.onsetMs - headphoneTone.onsetMs) <= 300) status = 'isolated';
  return { status, program, monitor, sampleRate, markerThreshold, resolutionMs };
}
const separate = measure('separate');
const aliased = measure('aliased');
console.log(JSON.stringify({ sameDeviceRejected: true, separate, aliased }, null, 2));
assert.equal(separate.status, 'isolated');
assert.equal(aliased.status, 'bleed');
assert.ok(aliased.program.markers.program.blocksDetected >= 20);
assert.ok(aliased.program.markers.monitor.blocksDetected >= 20);
assert.equal(aliased.monitor.markers.program.blocksDetected, 0);
assert.equal(aliased.monitor.markers.monitor.blocksDetected, 0);
JS
