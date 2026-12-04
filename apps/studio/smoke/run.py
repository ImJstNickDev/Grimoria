"""Launch an installed Studio package and check its launcher and the shared UI."""

import argparse
from contextlib import contextmanager
from functools import partial
from hashlib import sha256
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
from queue import Empty, Queue
import shutil
import signal
import subprocess
import tempfile
from threading import Thread
import time

from artifact import ARTIFACTS

FIXTURE_VERSION = "9.8.7-smoke"
FIXTURE_REVISION = "0123456789abcdef0123456789abcdef01234567"


class FixtureServer(ThreadingHTTPServer):
    # The renderer and the service worker open loopback connections in the same burst.
    request_queue_size = 128

    def get_request(self):
        connection, address = super().get_request()
        print(f"{time.time():.6f} :{self.server_port} <{address[1]} accepted", flush=True, file=self.trace)
        return connection, address


class Server(SimpleHTTPRequestHandler):
    # Let Chromium reuse loopback sockets while the service worker installs the web shell.
    protocol_version = "HTTP/1.1"
    extensions_map = {**SimpleHTTPRequestHandler.extensions_map, ".js": "text/javascript"}

    def log_message(self, message, *args):
        print(f"{time.time():.6f} :{self.server.server_port} <{self.client_address[1]} {message % args}",
              flush=True, file=self.server.trace)

    def handle_one_request(self):
        try:
            super().handle_one_request()
        except ConnectionError as error:
            self.log_message("response aborted for %s: %r", getattr(self, "requestline", ""), error)

    def log_request(self, code="-", size="-"):
        self.log_message('"%s" %s: headers', self.requestline, code)

    def do_GET(self):
        self.log_message("request: %s", self.requestline)
        self.serve_get()
        self.log_message("response complete: %s", self.requestline)

    def respond(self, status, content_type, body):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def serve_get(self):
        if self.path == "/":
            if self.server.frontend_status == 302:
                self.send_response(302)
                self.send_header("Location", "/login")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            if self.server.frontend_status == 404:
                self.send_error(404)
                return
            if self.server.frontend_status == "blank":
                page = b'<meta name="application-name" content="Grimoria"><div id="app"></div><script type="module" src="/blank.js"></script>'
                self.respond(200, "text/html; charset=utf-8", page)
                return
            # The worker verifies the exact bytes emitted by the web build.
            index = (Path(self.directory) / "index.html").read_bytes()
            self.respond(200, "text/html; charset=utf-8", index)
        elif self.path == "/api/v1/status":
            status = {
                "protocolVersion": 1,
                "correlationId": "e566fd10-0116-410e-bf8c-f27aabfcb57f",
                "release": {"version": FIXTURE_VERSION, "revision": FIXTURE_REVISION},
            }
            self.respond(200, "application/json", json.dumps(status).encode("utf-8"))
        elif self.path == "/blank.js" and self.server.frontend_status == "blank":
            self.respond(200, "text/javascript", b"")
        else:
            super().do_GET()

    def do_POST(self):
        if self.path != "/smoke-webview":
            self.send_error(404)
            return
        result = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        result["requestUserAgent"] = self.headers.get("User-Agent", "")
        self.server.webview_results.put(result)
        self.respond(200, "text/plain", b"ok")


@contextmanager
def fixture(handler, trace, frontend_status=200):
    with FixtureServer(("127.0.0.1", 0), handler) as server:
        server.trace = trace
        server.frontend_status = frontend_status
        server.origin = f"http://127.0.0.1:{server.server_port}/"
        server.webview_results = Queue()
        print(f"{time.time():.6f} :{server.server_port} listening backlog={server.request_queue_size}",
              flush=True, file=trace)
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield server
        finally:
            server.shutdown()
            thread.join()


def executable(platform, asset, temporary):
    if platform == "linux":
        asset.chmod(asset.stat().st_mode | 0o111)
        return asset
    installation = temporary / "studio"
    # NSIS consumes the unquoted tail after /D= as the installation directory.
    command = subprocess.list2cmdline([str(asset), "/S"]) + f" /D={installation}"
    subprocess.run(command, check=True, timeout=180)
    app = installation / "grimoria-studio.exe"
    if not app.is_file():
        raise RuntimeError(f"NSIS did not install {app}; installed files: {list(installation.glob('*'))}")
    return app


def stop(process, platform):
    if platform == "linux":
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            return
    elif process.poll() is None:
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(process.pid)], check=False, timeout=30)
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=10)


def check_launcher(process, result_path, version, revision, restore, expected_theme):
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Studio exited before completing smoke: {process.returncode}")
        try:
            result = json.loads(result_path.read_text(encoding="utf-8"))
        except (FileNotFoundError, json.JSONDecodeError):
            time.sleep(0.1)
            continue
        break
    else:
        raise TimeoutError("The local Studio window did not finish its retry flow")

    print(f"Local Studio window: {result}", flush=True)
    if "error" in result:
        raise RuntimeError(result["error"])
    if not result.get("beforeUnloadArmed"):
        raise RuntimeError("The client did not arm a beforeunload listener with user activation")
    if result.get("build") != f"Studio {version} · revisione {revision}":
        raise RuntimeError("The running Studio build did not identify the expected revision/version")
    if result.get("theme") != expected_theme:
        raise RuntimeError(f"Expected profile theme {expected_theme}, got {result.get('theme')}")
    if not result.get("onlyClientVisible"):
        raise RuntimeError("Studio kept another window visible after connecting")
    connected = f"Server {FIXTURE_VERSION} · revisione {FIXTURE_REVISION}"
    if restore:
        if result.get("restored") != connected:
            raise RuntimeError("Studio did not reconnect using the saved address")
        return
    if not result.get("invalidAddress", "").startswith("Indica l’origine del server"):
        raise RuntimeError("The launcher did not explain how to fix an invalid address")
    if not result.get("unreachableServer", "").startswith("Impossibile raggiungere"):
        raise RuntimeError("The launcher did not explain how to fix an unreachable server")
    if not result.get("redirect", "").startswith("La pagina web reindirizza"):
        raise RuntimeError("The launcher did not explain the redirect from a proxy")
    if not result.get("unavailableClient", "").startswith("L’API risponde, ma la pagina web"):
        raise RuntimeError("The launcher did not report a missing frontend despite a valid status API")
    if not result.get("brokenClient", "").startswith("Il client web di Grimoria non si è avviato"):
        raise RuntimeError("The launcher accepted a page whose entry module did not start the UI")
    if result.get("connected") != connected:
        raise RuntimeError("The launcher did not recover and render the server version")
    for key in ("onlyLauncherVisible", "retainedClient", "cancelled", "replacedClient"):
        if not result.get(key):
            raise RuntimeError(f"Switching server failed the window lifecycle check: {key}")
    if result.get("reconnected") != connected:
        raise RuntimeError("Studio did not reconnect after returning from the editor")


def check_client(results, studio_version, phase):
    try:
        result = results.get(timeout=40)
    except Empty as error:
        raise TimeoutError(f"The shared client did not report from its Studio WebView at {phase}") from error
    print(f"Shared Studio WebView ({phase}): {result}", flush=True)
    if result.get("version") != FIXTURE_VERSION or result.get("revision") != FIXTURE_REVISION:
        raise RuntimeError("The shared client did not render the requested server release")
    if result.get("ipc") != "undefined" or result.get("node") != ["undefined"] * 3:
        raise RuntimeError("The shared client exposed native launcher IPC or Node.js")
    if result.get("colorScheme") != "dark":
        raise RuntimeError("The launcher preference overrode the shared client's default theme")
    token = f"GrimoriaStudio/{studio_version}"
    if any(token not in result.get(key, "").split() for key in ("userAgent", "requestUserAgent")):
        raise RuntimeError("The remote browser session did not identify itself as the expected Studio version")
    if not result.get("serviceWorkerActive"):
        raise RuntimeError(f"The service worker did not control the Studio WebView at {phase}")
    if result.get("install") or result.get("installHelpVisible") or result.get("offlinePromise"):
        raise RuntimeError("Studio displayed PWA installation or offline availability messaging")
    if not result.get("popupDenied"):
        raise RuntimeError("The shared client was allowed to open a popup")


def launch_environment(args, directory):
    environment = os.environ.copy()
    if args.platform == "windows":
        environment["ELECTRON_NO_ATTACH_CONSOLE"] = "1"
        return environment

    home = directory / "home"
    profile_paths = {
        "HOME": home,
        "XDG_CONFIG_HOME": home / "config",
        "XDG_CACHE_HOME": home / "cache",
        "XDG_DATA_HOME": home / "data",
        "XDG_STATE_HOME": home / "state",
        "XDG_RUNTIME_DIR": home / "runtime",
        "TMPDIR": directory / "tmp",
    }
    for name, location in profile_paths.items():
        location.mkdir(mode=0o700)
        environment[name] = str(location)
    environment["XDG_SESSION_TYPE"] = "x11"
    environment.pop("WAYLAND_DISPLAY", None)
    environment.pop("HYPRLAND_INSTANCE_SIGNATURE", None)
    if args.directory:
        # Exercise the shipped AppRun with a PATH that has no unshare.
        commands = directory / "bin"
        commands.mkdir()
        for name in ("bash", "true", "fusermount3"):
            if program := shutil.which(name):
                (commands / name).symlink_to(Path(program).resolve())
        environment["PATH"] = str(commands)
        # Hosted smoke runners have no user FUSE mount.
        for name in ("APPDIR", "APPIMAGE", "APPIMAGE_EXIT_AFTER_INSTALL", "ELECTRON_DISABLE_SANDBOX"):
            environment.pop(name, None)
        environment["APPIMAGE_EXTRACT_AND_RUN"] = "1"
    return environment


def check_appimage_rejects_unsandboxed_launch(app, directory, environment):
    probes = [
        (["--no-sandbox"], environment, "--no-sandbox"),
        ([], {**environment, "ELECTRON_DISABLE_SANDBOX": "0"}, "ELECTRON_DISABLE_SANDBOX=0"),
    ]
    for flags, env, bypass in probes:
        with tempfile.TemporaryFile() as output:
            process = subprocess.Popen(
                [app, "--ozone-platform=x11", *flags],
                cwd=directory,
                env=env,
                start_new_session=True,
                stdout=output,
                stderr=subprocess.STDOUT,
            )
            try:
                status = process.wait(timeout=30)
            finally:
                stop(process, "linux")
            output.seek(0)
            diagnostic = output.read().decode("utf-8", errors="replace")
        if status != 1 or "Grimoria Studio richiede la sandbox di Chromium." not in diagnostic.splitlines():
            raise RuntimeError(f"AppRun did not reject {bypass}: exit {status}, output {diagnostic!r}")
        print(f"AppRun rejected {bypass} before starting Electron", flush=True)


@contextmanager
def launch(server, unavailable, redirected, broken, args, app, directory, environment, profile, label, restore=False,
           expected_theme="light"):
    result_path = directory / f"{label}.json"
    flags = [f"--user-data-dir={profile}"]
    if args.platform == "linux":
        flags.append("--ozone-platform=x11")

    log_directory = args.diagnostics or directory
    chromium_log = log_directory / f"{label}-chromium.log"
    if args.diagnostics:
        flags.append(f"--log-net-log={log_directory / f'{label}-netlog.json'}")
    if args.platform == "windows":
        flags += ["--enable-logging=file", f"--log-file={chromium_log}"]
    output = log_directory / f"{label}.log"
    with output.open("wb") as log:
        process = subprocess.Popen(
            # Electron's Windows entrypoint rejects positional arguments after a URL
            # unless the app's arguments follow the native option delimiter.
            [app, *flags, "--", "--smoke", server.origin, unavailable.origin, redirected.origin, broken.origin, result_path],
            cwd=directory,
            env=environment,
            start_new_session=args.platform == "linux",
            stdout=log,
            stderr=subprocess.STDOUT,
        )
        failed = True
        try:
            print(f"Studio smoke: {label}, fixture {server.origin}", flush=True)
            check_launcher(process, result_path, args.version, args.revision, restore, expected_theme)
            phases = ("first opening", "reload") if restore else ("first opening", "replacement", "reload")
            for phase in phases:
                check_client(server.webview_results, args.version, phase)
            yield
            result_path.with_suffix(".json.close").touch()
            if process.wait(timeout=10) != 0:
                raise RuntimeError("Studio did not exit cleanly when closing the launcher")
            print("Closing the client exited Studio with a beforeunload handler", flush=True)
            failed = False
        finally:
            # Give Chromium a normal shutdown to flush its NetLog even when a client assertion fails.
            if result_path.exists() and process.poll() is None:
                result_path.with_suffix(".json.close").touch()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    pass
            stop(process, args.platform)
            print(output.read_text(encoding="utf-8", errors="replace"), end="", flush=True)
            if failed and chromium_log.is_file():
                print(chromium_log.read_text(encoding="utf-8", errors="replace"), end="", flush=True)


def profile_snapshot(profile):
    return {
        file.relative_to(profile): sha256(file.read_bytes()).digest()
        for file in profile.rglob("*") if file.is_file() and not file.is_symlink()
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", required=True, choices=ARTIFACTS)
    package = parser.add_mutually_exclusive_group(required=True)
    package.add_argument("--directory", type=Path, help="directory containing the release artifact")
    package.add_argument("--binary", type=Path, help="run an unbundled local build during development")
    parser.add_argument("--web", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--diagnostics", type=Path, help="directory for Chromium and HTTP fixture logs")
    parser.add_argument("--cold-runs", type=int, default=1, help="number of launches with a fresh profile")
    args = parser.parse_args()
    if args.cold_runs < 1:
        parser.error("--cold-runs must be at least one")
    if args.diagnostics:
        args.diagnostics = args.diagnostics.resolve()
        args.diagnostics.mkdir(parents=True, exist_ok=True)

    if not (args.web / "index.html").is_file():
        raise FileNotFoundError(f"Build the shared client before smoke: {args.web / 'index.html'}")
    handler = partial(Server, directory=args.web.resolve())
    with tempfile.TemporaryDirectory(prefix="grimoria-studio-") as temporary:
        directory = Path(temporary).resolve()
        if args.binary:
            app = args.binary.resolve(strict=True)
        else:
            asset = (args.directory / ARTIFACTS[args.platform]).resolve(strict=True)
            app = executable(args.platform, asset, directory)
        environment = launch_environment(args, directory)
        profile = directory / "first profile"
        other_profile = directory / "second profile"
        log_directory = args.diagnostics or directory
        with (log_directory / "fixture.log").open("w", encoding="utf-8") as trace:
            try:
                with (fixture(handler, trace) as server, fixture(handler, trace) as other,
                      fixture(handler, trace, 404) as unavailable, fixture(handler, trace, 302) as redirected,
                      fixture(handler, trace, "blank") as broken):
                    other_profile.mkdir()
                    (other_profile / "server-url").write_text(other.origin, encoding="utf-8")
                    for index in range(1, args.cold_runs + 1):
                        cold_profile = profile if index == 1 else directory / f"cold profile {index}"
                        with launch(server, unavailable, redirected, broken, args, app, directory, environment,
                                    cold_profile, f"first-run-{index}"):
                            if index == 1:
                                with launch(other, unavailable, redirected, broken, args, app, directory, environment,
                                            other_profile, "concurrent", restore=True, expected_theme="dark"):
                                    pass
                        if (cold_profile / "server-url").read_text(encoding="utf-8") != server.origin:
                            raise RuntimeError("Studio did not keep the previously verified address")
                    with launch(server, unavailable, redirected, broken, args, app, directory, environment,
                                profile, "restart", restore=True):
                        pass
                    snapshot = profile_snapshot(profile)
                    with launch(other, unavailable, redirected, broken, args, app, directory, environment,
                                other_profile, "isolated", restore=True, expected_theme="dark"):
                        pass
                    if profile_snapshot(profile) != snapshot:
                        raise RuntimeError("Starting another Studio profile changed the first profile")
                    if args.platform == "linux" and (directory / "home/config/dev.grimoria.studio").exists():
                        raise RuntimeError("Studio used the default Linux profile despite an explicit profile path")
            except Exception:
                print(Path(trace.name).read_text(encoding="utf-8"), end="", flush=True)
                raise
        if args.platform == "linux" and args.directory:
            check_appimage_rejects_unsandboxed_launch(app, directory, environment)


if __name__ == "__main__":
    main()
