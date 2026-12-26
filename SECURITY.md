# Security policy

English | [日本語](SECURITY.ja.md)

## Supported versions

Only the latest release is supported. Fixes are released as a new patch version (such as v0.1.1).

## Reporting a vulnerability

Do not report vulnerabilities in public issues. Use GitHub's [private vulnerability reporting](https://github.com/hiromimie/evoeditor/security/advisories/new) instead.

Please include the following in your report. Reports may be written in English or Japanese.

- The affected version and environment (OS and its version, terminal)
- Steps to reproduce (if there is a file that reproduces it, how to create that file)
- The expected impact

We will reply as soon as we can to confirm that we received it. Please do not disclose the details until a fix has been released.

## What this editor takes particular care about

- The content of an opened file (control characters, bidirectional text control characters, and so on) must not be able to rewrite the terminal display or the clipboard.
- A failure partway through saving must not lose the original file.
- By default, the editor does not communicate over the network.

## Verifying downloads

Each release includes `SHA256SUMS`, a list of the SHA-256 hashes of the distributed files, and its minisign signature `SHA256SUMS.minisig` (since v0.5.0). Editor updates (`--update` or the "Update" command) verify this signature with the following public key before replacing the executable.

```
untrusted comment: minisign public key 467FBD94B197EF9B
RWSb75exlL1/RgN9JB8RW3WkLsa/DKC3f7o4O5m8Ij8ygdsqttbSfBiw
```

To verify by hand, run:

```
minisign -Vm SHA256SUMS -P RWSb75exlL1/RgN9JB8RW3WkLsa/DKC3f7o4O5m8Ij8ygdsqttbSfBiw
```
