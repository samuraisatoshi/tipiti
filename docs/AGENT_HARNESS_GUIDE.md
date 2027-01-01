# Tipiti Agent Harness Guide & Workspace Isolation

Configure Tipiti across LLM agent harnesses so agents use deterministic, verified compression workflows instead of writing ad-hoc scripts.

---

## 1. How Tipiti Works with LLM Agents

Tipiti requires **no custom MCP server**, **no runtime LLM tokens**, and **no extra daemon**. Any harness that can run shell commands integrates natively through three built-in features:

1. **SHA-256-verified embedded docs:** `tipiti help <topic>` prints exact specs offline (`agent`, `yaml`, `profiles`, `crypto`, `mount`, `format`).
2. **Strict schema validator:** `tipiti config init > tipiti.yaml` and `tipiti config check tipiti.yaml` catch typos, tabs, bad ranges, and invalid lossy flags before execution.
3. **Zero silent auto-discovery:** Tipiti never secretly loads a stray `tipiti.yaml` from parent directories — pass `--config <path>` explicitly every time.

---

## 2. Global vs. Per-Project Setup

| Scope | What Goes Here | Why |
| :--- | :--- | :--- |
| **Global** | `tipiti` binary on `PATH` + a short global rule pointing agents to `tipiti help` and `tipiti inspect` | Lets every project reuse one deterministic binary without storing secrets or policies globally. |
| **Per-Project** | Repo-local `./tipiti.yaml` (committed) + pinned hash via `--config-sha256` | Keeps profiles, disk headroom, and safety limits explicit and isolated per workspace. |

Generate and pin a project policy:

```sh
tipiti config init > tipiti.yaml
tipiti config check tipiti.yaml
tipiti config hash tipiti.yaml          # Save the SHA-256 digest for --config-sha256
```

---

## 3. Minimal Rule Snippet (Copy-Paste)

Use this concise snippet in your harness rule file:

```markdown
## Tipiti Archival & Compression
- Never write ad-hoc Python/shell scripts for compressing or archiving large datasets.
- Use `tipiti` on `PATH`; consult `tipiti help agent` / `tipiti help yaml` / `tipiti inspect <file>` before choosing flags.
- Always pass `--config ./tipiti.yaml` (and `--config-sha256 <hex>` in CI) explicitly — never rely on global `TIPITI_*` env vars.
- Run `tipiti verify <archive>` after creating an archive, and bound untrusted extracts with `--max-output`.
- Use a workspace-specific mountpoint (`/tmp/tipiti-mnt-<project>`) and never mix `--profile ultra` with `tipiti mount`.
```

---

## 4. Setup by Harness

### Antigravity (`agy` / IDE)
- **Project:** add the snippet to `AGENTS.md` (or `.gemini/rules/tipiti.md`).
- **Global:** add to your global rules directory only if you want Tipiti available in every workspace.
- **Sandbox note:** `tipiti list`, `inspect`, `search`, `create`, `verify`, and `extract` run inside normal workspaces. `tipiti mount` needs host loopback TCP / OS mount access outside strict sandboxes.

### Claude Code
- **Project:** add the snippet to `CLAUDE.md`.
- **Global:** add to `~/.claude/CLAUDE.md`.
- **Recommended read-only allowlist:** `tipiti --version`, `tipiti probe`, `tipiti help`, `tipiti inspect`, `tipiti list`, `tipiti search`, `tipiti config check`.

### OpenAI Codex CLI
- **Project:** add the snippet to `AGENTS.md`.
- **Global:** add to `~/.codex/AGENTS.md`.

### Cursor & Windsurf
- **Cursor:** place the snippet in `.cursor/rules/tipiti.mdc`.
- **Windsurf:** append the snippet to `.windsurfrules`.

### Gemini CLI
- **Project:** add the snippet to `GEMINI.md`.
- **Global:** add to `~/.gemini/GEMINI.md`.

### CI/CD & Headless Agents (GitHub Actions / Docker)
Pass every policy, digest, and resource bound explicitly:

```sh
tipiti create out.tipiti ./artifacts/ \
  --config ./tipiti.yaml \
  --config-sha256 "$EXPECTED_CFG_SHA256" \
  --threads 4 \
  --disk-headroom 256M
tipiti verify out.tipiti
```

---

## 5. What to Avoid (Preventing Cross-Workspace Leaks)

1. **Do NOT export `TIPITI_CONFIG`, `TIPITI_IDENTITY`, or `TIPITI_PASSPHRASE` globally** in `~/.zshrc`, `~/.bashrc`, or system-wide env files. Doing so silently leaks one client's policy or encryption key into every other project and agent session. Pass `--config`, `--identity`, or `--passphrase-file` explicitly (or use a gitignored per-project env file loaded only inside that shell).
2. **Do NOT reuse one PQC key across unrelated workspaces or clients.** Generate separate keys per trust boundary with `tipiti keygen -o <path>`, keep them outside git repositories, and enforce `chmod 0600`.
3. **Do NOT share a single mountpoint** (like `/tmp/tipiti-mnt`) across concurrent projects. Use project-scoped directories (e.g., `/tmp/tipiti-mnt-<project>`) and unmount when finished (`umount /tmp/tipiti-mnt-<project>`).
4. **Do NOT pass `--profile ultra` for workflows that need `tipiti mount`.** `ultra` is a closed cold-archival mode (`FLAG_NON_NFS`); `tipiti mount` refuses it by design. Use `archival` or `random-db` for mountable archives.
5. **Do NOT pass `--allow-precompressed-archives` blindly** when you want maximum savings on `.zip`, `.tar.gz`, or `.7z` bundles. Unpack the container first so Tipiti can compress the real inner files.

---

## Related Guides

- [Setup Guide & Platform Fixes](SETUP_GUIDE.md) — installation and OS troubleshooting.
- [Best Practices & Prompts](BEST_PRACTICES.md) — natural-language prompt examples (`"tipiti: <request>"`).
- [Strict `tipiti.yaml` Schema](CONFIG_YAML_SPEC.md) — complete config grammar and recipes.

