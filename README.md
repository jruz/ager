# ager

CLI tool for managing [age](https://age-encryption.org/)-encrypted files in a git repo.

Tracks plaintext files listed in `ager.yaml`, encrypts them to `.age` files, and keeps a lockfile with SHA256 hashes to detect changes without decryption.

## Install

```sh
cargo install --path .
```

## Quick start

```sh
# initialize ager in a git repo
ager init

# register and encrypt a file
ager add secrets/api-key.txt

# encrypt changes to monitored files
ager encrypt

# decrypt .age files back to plaintext
ager decrypt

# check encryption status
ager status
```

## Commands

| Command               | Description                                                                  |
| --------------------- | ---------------------------------------------------------------------------- |
| `ager init`           | Initialize ager in the current git repo                                      |
| `ager add PATH`       | Register, encrypt, and gitignore one plaintext file                          |
| `ager encrypt [PATH]` | Encrypt all configured files or one monitored plaintext path                 |
| `ager decrypt [PATH]` | Decrypt all configured files or one monitored plaintext path or `.age` alias |
| `ager status`         | Show encryption status of all entries                                        |

### Select one file

```sh
ager encrypt secrets/api-key.txt
ager decrypt secrets/api-key.txt.age
```

- Omit `PATH` to process all configured entries.
- Selected files must already be listed in `ager.yaml`.
- Paths resolve from the current directory and must stay inside the repository.
- Symlink paths are rejected.
- Decrypt accepts the plaintext name or its `.age` alias.

### Flags

- `ager encrypt --force` — overwrite the `.age` file if both copies changed or no saved state exists
- `ager decrypt --force` — overwrite the local file, discarding local changes

## How it works

- `ager.yaml` lists files to encrypt and an optional identity path
- `ager-lock.yaml` stores this checkout's SHA256 baseline for detecting which copy changed
- On encrypt/decrypt, ager compares current file hashes against the lockfile to determine what changed
- Unecrypted files are added to `.gitignore` automatically
- Commit `.age` files and `ager.yaml`, never plaintext or `ager-lock.yaml`

### Change detection

Both `encrypt` and `decrypt` use a four-way hash comparison:

| Plain        | .age         | encrypt            | decrypt            |
| ------------ | ------------ | ------------------ | ------------------ |
| same         | same         | skip               | skip               |
| changed      | same         | encrypt            | error: run encrypt |
| same         | changed      | error: run decrypt | decrypt            |
| both changed | both changed | error: use --force | error: use --force |

## Config

### ager.yaml

```yaml
identity: /path/to/age/keys.txt # optional, defaults to sops key location
entries:
  - .env
  - secrets/api-key.txt
```

### Identity resolution

1. `identity` field in `ager.yaml` (project-level)
2. `$XDG_CONFIG_HOME/sops/age/keys.txt`
3. `~/.config/sops/age/keys.txt`
