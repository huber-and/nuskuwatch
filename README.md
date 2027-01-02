<img src="docs/icon.svg" width="96" alt="NuskuWatch logo: a shield with a flame">

# NuskuWatch

Watches servers and systems from the menu bar of macOS or the notification area of Windows. The icon shows the worst state;
a click shows what is behind it.

- **Direct checks.** HTTP(S) with the expected status, a text or a JSON value and a limit for slow answers, TCP ports, the
  time left on TLS certificates, and ping.
- **Kubernetes.** Whether the Deployments, StatefulSets and DaemonSets of a namespace have the replicas they want. It goes through your
  installed `kubectl` and only reads.
- **Grafana.** The state of the alert rules Grafana manages, filtered by folder, rule group and label.
- **Log lines.** Counts the lines a LogQL query finds in Loki, through the same Grafana, and warns from a number you choose.
- **Logs.** A button opens the log of a workload, or a local log file, in
  [NabuEdit](https://github.com/huber-and/nabuedit), at the moment the trouble began.
- **Notifications** when something fails and when it recovers. They can be muted for an hour.

Built with [Tauri 2](https://tauri.app). The user interface is in German or English.

## Where the name comes from

**NuskuWatch** is named after **Nusku**, the Mesopotamian god of light and fire, who keeps watch at night. His symbol is the
**lamp**. Its flame, on the shield of a guard, became the logo.

## Made with Claude Code

This app was written entirely with [Claude Code](https://claude.com/claude-code), Anthropic's coding agent: the code, the tests,
the build and this documentation.

## States

| State | Meaning |
|---|---|
| OK | Everything is as it should be |
| Warning | Slow answer, certificate about to expire, fewer replicas than wanted, pending alert, too many log lines |
| Down | Failed several times in a row, twice unless the settings say otherwise |
| Unknown | The source itself cannot be asked: Grafana or the cluster is out of reach, or a sign-in is missing |
| Paused | Not checked |

A lost VPN therefore makes clusters and Grafana *unknown* and not *down*. Direct checks cannot tell the difference: for
them, an unreachable server is down. Every state has a shape of its own, so the icon can be read without colours.

## Using it

- **Click** the icon for the list, with problems first. A click on an entry opens its address, in Grafana the
  alert rules or the log lines, unless you give it a link of its own.
- **Open the app again**, for example with Spotlight, to see the list when the icon is hidden.
- **A chart next to a name** opens the Grafana dashboard you gave that system in the settings, in a window of its own: its
  lines, single values and log lines for the last hour or the time you choose with − and +, as often as the dashboard refreshes.
- **Right-click** it to check now, mute notifications, switch *Start at login* on or off, open the settings or quit.
- In the settings, *Test* tries an entry before you save it.

## Installing

Download the installer from the [releases](https://github.com/huber-and/nuskuwatch/releases). For Windows, take `x64` for Intel and AMD
processors and `arm64` for ARM devices, including Windows in a virtual machine on a Mac with Apple silicon.

On macOS, drag NuskuWatch to *Applications* before you open it. Started from elsewhere, it may not be able to update itself or to
start at login.

The builds are not notarised or signed with a certificate, so the system warns on first start:

- **macOS:** try to open the app once, then allow it under *System Settings › Privacy & Security › Open Anyway*.
- **Windows:** in the SmartScreen dialog choose *More info › Run anyway*.

## Updates

NuskuWatch asks once whether it may look for a new version on GitHub, at the start and then once a day. The general settings can
change that and also look at once. A new version is offered above the list. It is downloaded and installed only when you
agree, and only if its signature is valid. The app then starts again.

## Good to know

- **Windows** often hides new icons behind the arrow of the notification area. Drag the icon out, or turn it on in the taskbar settings.
- **Passwords and tokens** are kept in the keychain of the system, not in the configuration. If the address of an entry moves to another server,
  its secret has to be entered again. After an update, macOS may ask again whether NuskuWatch may use the keychain, because the
  app has no Apple certificate.
- **Grafana** needs the token of a service account with the role *Viewer*. NuskuWatch reads the rules from an address that Grafana's
  own pages use, `/api/prometheus/grafana/api/v1/rules`. Paused rules do not count.
- **Log lines** are counted by Loki. Only the newest three are fetched, and only when the limit is reached. The service account needs the right to query the data
  source; without data source permissions in Grafana, *Viewer* has it. If the computer slept or was offline, or NuskuWatch was not running, the next check looks at the time in between, up to a day, in pieces as long as the time of the check. What it finds there stays visible for an hour, or until you confirm it with ✓. How far each log was read is kept in `logs.json` next to the configuration, without any log lines.
- **The link of a log entry** opens the lines in Grafana Explore. It asks for 100 of them, up to the time of what was found. *Format in the link* is LogQL that is added to the query there, such as
  `| logfmt | line_format "{{.msg}}"`; the count does not use it. *Columns in Grafana* names labels, also those the format
  finds, and shows the lines as a table: the time, a column for each label, the line.
- **kubectl** is searched in the `PATH` and the usual folders, unless the settings name it. If a context asks for a sign-in, NuskuWatch leaves it alone until you choose *Check Now*,
  so that no login windows open in the background.
- **The log of a Loki entry** opens in NabuEdit with *Log* and grows there every five seconds until you close its tab. It begins at what was found,
  followed by the last hour. It shows all lines of these logs, not only those that count, with the format of the link. At most 200 lines come at a time; where some are left out, a line says so. NuskuWatch does not write them to disk. This needs a NabuEdit that knows `--log -`.
- **Logs of workloads** need a NabuEdit that knows `--log`. NabuEdit uses the kubeconfig of its own settings, so the context has to exist there too.
- **Ping:** many servers do not answer it although they work.
- Each Grafana instance and each namespace is asked once per interval, however many entries use it.
- The configuration is `config.json` in the app's config folder. It holds no secrets and can be shared. But only take over one from somebody you trust: it says which servers are asked and which programs NuskuWatch starts. If it is damaged, NuskuWatch says so and does not overwrite it.
- What went wrong inside the app is in `nuskuwatch.log` in the same folder, or `nuskuboard.log` on the iPad. It is a small file without secrets and log lines, and the general settings show where it is.
- There is no telemetry. The app only contacts what you enter, and GitHub if you let it look for new versions.

## NuskuBoard for the iPad

A dashboard for an iPad on the wall, from iPadOS 17 on. It does the same checks **by itself** and needs no NuskuWatch on a computer.
Problems are large and on top, everything else is a tile below.

Each entry has a symbol in the colour of its state. It follows the kind of check until you choose one in the entry.

Each group, such as Prod or Test, has a tab. They take turns every 20 seconds; the settings change that. A tap on a tab
keeps it for a minute, ⏸ for good. Problems of all groups stay on top.

Within a group, checks with the same **system** are shown together, such as the address, the certificate and the log of an
application. NuskuWatch does the same in its list. An address that is **turned off on purpose** is a problem when it answers.
What a log check finds stays for an hour, or until you confirm it with **Seen**; the settings change that. The settings follow the same order: groups and systems can be moved and renamed as a whole.

- It checks while it is in front, and the screen stays on. iPadOS stops it in the background. *Guided Access* keeps it in front.
- A system can name a Grafana dashboard. A tap on it shows the charts of that dashboard: lines and single values from Prometheus and the log lines of Loki, for the last hour or the time you choose with − and +, as often as the dashboard refreshes. The token needs no more than the role *Viewer*.
- Kubernetes is not possible on an iPad. Everything else is.
- *Settings › Load configuration* takes over the `config.json` of NuskuWatch. Send it with AirDrop and save it in *Files*. It holds no
  secrets, so the tokens have to be entered on the iPad once. They are kept in its keychain.
- If nothing answers at all, the dashboard says that the connection is missing and keeps showing what it knew.

### Together with NuskuWatch

Turn on *Connect with NuskuBoard* in NuskuWatch under *Settings › General*. It then shows a name and a code to type into the general settings of NuskuBoard once.
Both have to be in the same network, and a firewall has to let NuskuWatch accept connections on port 47631. From then on:

- **NuskuBoard checks for both.** NuskuWatch takes over what it finds within seconds, with its own notifications. If the board is silent for two minutes, NuskuWatch
  checks by itself until the board is back. It always checks workloads of Kubernetes by itself. The list says at the bottom who checks, and the symbol of the other device at the top of both apps whether they are connected.
- **Seen** and *Check now* work on both.
- **Both have the same entries, Grafana instances, interval, failures and time for log findings.** A change on one device reaches the other one. If both were changed meanwhile, or when they are
  connected for the first time, the board wins, and a new board without entries takes those of NuskuWatch. Whenever a device takes over the configuration of the other one, it keeps its old one in the folder `before-sync`: the last ten, and the first one of each of the last ten days; the general settings say when that was.
  Tokens and passwords do not travel. Enter them on both devices.
- **Pages open on the computer:** the button with the screen opens the page of a problem, or the dashboard behind the charts, in the browser there.

One NuskuWatch belongs to one NuskuBoard. *New code* in NuskuWatch makes room for another one.

Update both apps together. If their versions do not fit, both say so and each goes on by itself.

### Installation

It is not in the App Store and not in the releases. To install it, you need a Mac with Xcode, an Apple developer account,
and CocoaPods. Xcode has to be the active developer directory (`sudo xcode-select -s /Applications/Xcode.app`).

1. Connect the iPad with a cable, turn on *Settings › Privacy & Security › Developer Mode*, and pair it in *Device Hub* of Xcode.
2. Register the iPad in your developer account. Running any app on it from Xcode does that.
3. Build and install:

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cd apps/ipad
export APPLE_DEVELOPMENT_TEAM=<your team ID>
npm run tauri ios init
npm run tauri ios build -- --export-method debugging
xcrun devicectl list devices
xcrun devicectl device install app --device <identifier> src-tauri/gen/apple/build/arm64/NuskuBoard.ipa
```

The app runs for as long as its provisioning profile is valid, which is a year. After that, build and install it again.

## Development

Requires Node.js, Rust, and the [prerequisites of Tauri](https://tauri.app/start/prerequisites/).

```bash
npm install
npm run tauri dev     # the app
npm run dev           # only the pages, in a browser with a stand-in for the backend
npm run dev --workspace apps/ipad   # the same for the iPad
npm test
cargo test            # after npm run build
npm run tauri build   # installers
```

To release, set the version in `package.json` and `src-tauri/Cargo.toml` of both `apps/desktop` and `apps/ipad`, renew both lock files, and push a tag such as `v0.1.0`.
GitHub Actions attaches the installers to a draft release. Publishing the draft offers it to the installed apps. Updates are signed in a job of its own that builds nothing: the private key and its password are the secrets `TAURI_SIGNING_PRIVATE_KEY` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` of the environment `release`, which needs an approval and only takes tags such as `v*`. The public key is in `apps/desktop/src-tauri/tauri.conf.json`. Without the same private key, installed
apps accept no further updates. A build without a public key does not look for any.

In a debug build, `NUSKUWATCH_TRIAL=<folder>` uses the `config.json` of that folder and keeps secrets in memory only.

## License

[Apache License 2.0](LICENSE). The licences of the software it contains are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
