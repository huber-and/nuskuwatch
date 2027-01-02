# Security Policy

## Reporting a Vulnerability

Please report security issues **privately**, not as a public issue:

> **[Report a vulnerability](https://github.com/huber-and/nuskuwatch/security/advisories/new)**

Only the maintainer sees the report. Leave real secrets out of it.
Only the latest version is supported. This is a project of a single maintainer without a support commitment.

## Threat Model

NuskuWatch is a local app, and so is NuskuBoard for the iPad. What follows goes for both. Neither has a server on the internet, and NuskuWatch only opens a port in the local network if
the user connects it with NuskuBoard. What needs protection are the tokens and passwords of the user
and the clusters the user can reach.

**Secrets.** Tokens and passwords are kept in the keychain of the system. They are never written to the configuration and never handed
back to the pages. A secret is stored under the server it was entered for: if the address changes to another one, in the settings or
in the file, it is not sent there.

**Foreign content.** The pages show messages of servers, clusters and Grafana. None of it may run as code. The content security policy
only allows scripts of the app itself.

**Loading a configuration.** NuskuBoard takes over a `config.json` that the user chooses. It is checked like the stored one, and stored
tokens only go to the server they were entered for, whatever the file says.

**Processes.** `kubectl`, `ping` and NabuEdit are started directly, without a shell. Hosts, contexts and names are passed as
single arguments. `kubectl` is only used to read. Any other use is a security issue.

**NuskuBoard.** Only if the user allows it, NuskuWatch listens on port 47631. NuskuBoard tells what its checks found, and both exchange their
entries. To open a page, NuskuBoard names an entry, and NuskuWatch opens the address from its own configuration, or one that a check found on
the Grafana of that entry. Without the code, a caller can only be turned away; a few at a time, so that it does not keep the board out. Everything is encrypted
(AES-256-GCM) with keys for one call, made from a code of 80 random bits and numbers that are used once. The code stays in the keychains.
Secrets and the paths of programs are never exchanged. Whoever has the code can change the entries of both devices. Any way to do so, to
read along or to open something without it is a security issue.

**Certificates.** The TLS check also reads certificates that are not trusted, to say what is wrong with them. No data is sent over
that connection. The same goes for the look whether a cluster answers at all. All other connections check the certificate.

**Updates.** The app only installs updates that carry a valid signature, and only when the user agrees. A way to make it install
anything else is a security issue.

### Out of scope

* Missing notarisation on macOS and the missing certificate on Windows.
* Attacks that need control over the user's account, the configuration, the kubeconfig or the installed programs.
* Vulnerabilities in `kubectl`, Kubernetes, Grafana, NabuEdit or the system's WebView.
