#!/usr/bin/env bash
set -euo pipefail

probe_dir=$(cd -- "$(dirname -- "$0")" && pwd)
if [[ ${1-} != --private ]]; then
  GRIMORIA_PARENT_NET_NS="$(readlink /proc/self/ns/net)"
  export GRIMORIA_PARENT_NET_NS
  # OBS may bind all interfaces. Only loopback exists in this private network.
  exec unshare --user --map-current-user --keep-caps --net -- "$probe_dir/linux-virtual.sh" --private "$@"
fi
shift
if [[ -z ${GRIMORIA_PARENT_NET_NS-} || $(readlink /proc/self/ns/net) == "$GRIMORIA_PARENT_NET_NS" ]] ||
   [[ $(ip -o link show | wc -l) != 1 ]]; then
  echo 'È richiesto un namespace di rete con la sola interfaccia loopback.' >&2
  exit 1
fi
ip link set lo up
if [[ ${1-} != --dbus ]]; then
  GRIMORIA_VIRTUAL_TEMP=$(mktemp -d "${TMPDIR:-/tmp}/grimoria-virtual.XXXXXX")
  export GRIMORIA_VIRTUAL_TEMP
  trap 'rm -rf -- "$GRIMORIA_VIRTUAL_TEMP"' EXIT
  export XDG_RUNTIME_DIR="$GRIMORIA_VIRTUAL_TEMP/run" XDG_CONFIG_HOME="$GRIMORIA_VIRTUAL_TEMP/config"
  export XDG_DATA_HOME="$GRIMORIA_VIRTUAL_TEMP/data" XDG_CACHE_HOME="$GRIMORIA_VIRTUAL_TEMP/cache"
  export XDG_STATE_HOME="$GRIMORIA_VIRTUAL_TEMP/state"
  export PIPEWIRE_RUNTIME_DIR="$XDG_RUNTIME_DIR" PULSE_RUNTIME_PATH="$XDG_RUNTIME_DIR/pulse"
  export PIPEWIRE_REMOTE=pipewire-0 PULSE_SERVER="unix:$PULSE_RUNTIME_PATH/native"
  export GRIMORIA_PROBE_ISOLATED=1 LC_ALL=C GDK_BACKEND=x11 XDG_SESSION_TYPE=x11 NO_AT_BRIDGE=1
  unset WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE XDG_CURRENT_DESKTOP DESKTOP_SESSION
  mkdir -m 700 -- "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME"
  dbus-run-session -- "$probe_dir/linux-virtual.sh" --private --dbus "$@"
  exit
fi
shift

studio_temp=${GRIMORIA_VIRTUAL_TEMP:?}
studio_services=()
cleanup() {
  for service in "${studio_services[@]}"; do kill "$service" 2>/dev/null || true; done
  for service in "${studio_services[@]}"; do wait "$service" 2>/dev/null || true; done
}
trap cleanup EXIT

pipewire >"$studio_temp/pipewire.log" 2>&1 &
studio_services+=("$!")
wireplumber --profile=policy >"$studio_temp/wireplumber.log" 2>&1 &
studio_services+=("$!")
pipewire-pulse >"$studio_temp/pulse.log" 2>&1 &
studio_services+=("$!")
for ((attempt = 0; attempt < 50; attempt++)); do
  if pactl info >/dev/null 2>&1; then break; fi
  sleep 0.1
done
if ! pactl info >/dev/null 2>&1; then
  cat "$studio_temp/pipewire.log" "$studio_temp/wireplumber.log" "$studio_temp/pulse.log" >&2
  exit 1
fi
pactl load-module module-null-sink sink_name=grimoria_program 'sink_properties=device.description=Grimoria_Program' >/dev/null
pactl load-module module-null-sink sink_name=grimoria_monitor 'sink_properties=device.description=Grimoria_Monitor' >/dev/null
pactl load-module module-null-sink sink_name=grimoria_obs 'sink_properties=device.description=Grimoria_OBS' >/dev/null
# Chromium filters sink monitor sources out of microphone enumeration.
pactl load-module module-remap-source source_name=grimoria_input master=grimoria_program.monitor \
  'source_properties=device.description=Grimoria_Synthetic_Input' >/dev/null
pactl set-default-sink grimoria_program
pactl set-default-source grimoria_input
export PULSE_SINK=grimoria_program PULSE_SOURCE=grimoria_input

xvfb-run -a -n "$((200 + RANDOM % 500))" -s '-screen 0 1280x900x24' node "$probe_dir/probe.mjs" --mode virtual "$@"
