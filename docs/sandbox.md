# Game sandbox

Vertex starts Minecraft inside a sandbox by default. The game, and every mod loaded into it, can reach only what the sandbox
grants. The code is the `sandbox` crate; it is applied in one place, `launch_instance`
(`crates/installation/src/process_control.rs`).

## What a mod can and cannot reach

Granted: the instance's own folder, the worlds shared between instances, the Java runtime, the system's libraries, the GPU, the
display (Wayland or X11), and what the instance's capabilities add.

Not reachable (Linux and macOS): other programs' data: browsers, Discord and other chat clients, password managers, keyrings,
SSH and cloud keys, Steam's login files, other Minecraft launchers' accounts, the launcher's own accounts, other instances.
`crates/sandbox/src/catalog.rs` lists the places the tests check.

Capabilities (a toggle each, per launcher and per instance): sound, microphone, game controllers, virtual reality, Bluetooth and
USB devices, camera. New instances start with sound and controllers. The instance settings suggest more when the mods folder
holds a known mod (Vivecraft, voice chat); a suggestion is never applied without the user pressing the button.

## Graphics and compute APIs

The GPU is reached through its device nodes, so OpenGL, Vulkan, OpenCL, CUDA and ROCm work wherever the host supports them: the
policy grants `/dev/dri`, `/dev/nvidia*`, `/dev/kfd`, `/dev/accel`, `/dev/dxg`, the vendor and loader folders under `/usr`, `/etc`
and `/opt`, `/dev/shm` (the runtimes' shared memory) and the system's device database. Shader and kernel caches go inside the
instance. Checked on Linux with an AMD card: OpenGL (GLX and EGL on Wayland), Vulkan, and an OpenCL kernel compiled and run inside
the sandbox. NVIDIA/CUDA is granted the same way but not tested here. macOS has no file restriction on frameworks (Metal, OpenCL).
On Windows the container may not expose CUDA or OpenCL devices, one more reason it is experimental and off.

## What it does not stop

- The game needs the Minecraft access token, so a mod can still use it. The token is on the game's command line; on Linux other
  processes' command lines are hidden from the game (see below), but the game itself has it.
- The network is open unless the instance is set to "On, without network" (Linux 6.7+ for TCP; older kernels keep the network).
- On X11, any program can read keystrokes and screens; use Wayland for a real boundary.
- A mod can destroy the instance's own folder and anything in a folder the user added as an "extra folder".

## Per system

- **Linux**: Landlock (kernel 5.13+), applied by the game's own process before it runs; no helper program and no user namespace.
  Everything not granted is "permission denied". `/proc` is limited to the system-wide files and the game's own `/proc/<pid>`, so
  other processes' command lines and environments cannot be read (programs the game starts later do not get their own `/proc`
  entry). Caches and temporary files are redirected into `<instance>/.vertexlauncher/scratch`. Without Landlock the launch stops
  with an explanation unless "Run without the sandbox when this system cannot sandbox" is on.
  **Sockets:** connecting to other programs' sockets (the session bus and the keyring behind it, the ssh agent, Discord's IPC) is
  only blocked on Landlock version 9 (Linux 6.19 and newer); on older kernels the launch log warns that the game can still
  reach them. Display, sound and name-resolution sockets are granted explicitly.
- **macOS**: a Seatbelt profile through `sandbox-exec`: other programs' data denied, writes limited to the granted folders.
  *Not yet run on a Mac.*
- **Windows**: an AppContainer with a job object. *Experimental and off by default*: set `VERTEX_SANDBOX_WINDOWS=1` to try it.
  It has not been run on Windows. VR and raw device access cannot be given to a container, so an instance that needs them runs
  unsandboxed there (the launch log says so). Until the backend is verified, the "run without the sandbox when this system cannot
  sandbox" setting defaults to on for Windows, so launches keep working.
- **Flatpak**: the Flatpak manifests grant the host filesystem and all devices, so Flatpak's own sandbox protects nothing; the
  game's Landlock sandbox still applies if the container allows the Landlock system calls (the settings screen says if not).

## When something does not work

When a game ends, the launcher's console gets a warning if the sandbox blocked anything during that run: `Instance X attempted to
read /a/b and use the network and was blocked by the sandbox rules.`, followed by one line per blocked action saying what would
allow it (`if this is expected, turn on "Camera" in the Game Sandbox settings`, `... add /a under "Extra read-only folders" ...`,
or that it is another program's private data and stays blocked on purpose).

Instance settings > Game Sandbox > "Check for blocked access" reads the last run's logs (`latest.log`, the launch log, the newest
crash report), lists the folders a mod was refused, and offers "Allow reading" or "Allow reading and changing" for each (kept in
the instance's own sandbox settings). Another program's private data (the catalog) is listed as blocked on purpose and has no
button. Settings > Game Sandbox > "Test the sandbox" runs a short check of what mods rely on (writing in the instance, system
libraries, the GPU, shared memory, and that your files stay closed).

Performance: `cargo run --release -p sandbox --example bench` compares file opens, file writes and process starts with and
without the sandbox; on Linux the ratio is 1.01 to 1.02.

## Switching it off

Per instance: Instance settings, "Game Sandbox", "Use sandbox settings for this instance only", mode Off.
For everything, as a testing escape hatch: `VERTEX_SANDBOX=off`.

## Checking a launch

The launch log (`<instance>/logs/launch_*.log`) has a `[vertexlauncher] Sandbox:` line: on, off, or unavailable and why.
`cargo run -p sandbox --example confine -- <instance> <java> audio,controllers -- <command>` runs any command under the policy
for an instance folder with this machine's real layout.
