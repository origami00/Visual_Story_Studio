# T04 frontend compatibility probe

Task: DDP-04-ROUND prerequisite T04. Assigned role: G04 compatibility audit owner. Date: 2026-11-18, Asia/Shanghai. Status: `validation`; independent review and dependency-risk disposition remain required. This isolated probe establishes Windows toolchain compatibility for the exercised paths. It does not grant formal DDP-04 admission or production security acceptance.

Base: `ebd054aa106061966b65740096b0b0886437b584`. Assigned branch: `codex/ddp04-round-t04-20261118`. All source changes are confined to `docs/development/audits/t04-frontend-probe/`. No production application, service, database migration, real project, credentials, CI, global installation, Docker, PR, or remote mutation is involved. The fixture uses fresh synthetic credentials, browser IndexedDB, and dynamic IPv4 loopback ports; it closes its own servers and browser. IndexedDB is confined to the disposable Playwright browser context.

## Exact selection and evidence

Official npm metadata was queried for each exact release, including engines, peer dependencies, optional-peer declarations and integrity. These were stable dist-tag releases at inspection time, except the deliberately Node-22-matching type package selected from the released 22.x line. This is a recorded compatibility selection, not a claim that future latest releases remain these versions.

| Package | Exact version | Constraint relevant to this probe |
|---|---|---|
| react | 19.3.1 | Node >=0.10.0 |
| react-dom | 19.3.1 | React ^19.3.1 |
| typescript | 7.0.2 | Node >=16.20.0 |
| vite | 8.3.8 | Node ^20.19.0 or >=22.12.0; optional Node types ^20.19.0 or >=22.12.0 |
| vitest | 5.1.0 | Node ^22.12.0, ^24.0.0 or >=26.0.0; required Vite ^6.4.0, ^7.0.0 or ^8.0.0; optional Node types ^22.0.0 or >=24.0.0 |
| playwright | 1.65.1 | Node >=20; library used with installed Edge, no browser download |
| @types/react | 19.3.0 | Released React 19 type line |
| @types/react-dom | 19.3.0 | @types/react ^19.3.0 |
| @types/node | 22.20.5 | Released Node 22 type line |

Actual host receipt: Node `v22.19.0`, pnpm `11.7.0`, npm `11.12.1`, Windows `win32/x64`, installed Edge `157.0.4341.60`. The default Edge executable is `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`; `T04_EDGE_PATH` can override it for a deliberate reproduction. All direct dependencies and the package manager are pinned in package.json. `pnpm-lock.yaml` freezes transitive versions and integrity. SHA-256 of the lock: `861BF440804DFE9BA12CE3F6D3A3C24399B0E2CEAB1C8BAF77D3A5264D292439`.

## Reproduction

From this directory, using the audited Node/pnpm versions and installed Edge:

```powershell
pnpm install --frozen-lockfile --registry=https://registry.npmjs.org
pnpm typecheck
pnpm test
pnpm build
pnpm browser
pnpm audit --json --registry=https://registry.npmjs.org
```

The initial lock was created with `pnpm install --lockfile-only --registry=https://registry.npmjs.org` (exit 0). Initial frozen install added 47 host-selected packages and succeeded after automatic retries for three transient ETIMEDOUT responses from the official registry. Final frozen replay reported already up to date and did not change the lock. Optional platform dependencies account for differences between host-installed count and audit's 98 dependency entries. There is no mirror substitution, dependency override, audit suppression, browser installation, or build approval bypass.

## Executed results and raw receipts

Raw logs are outside Git at `C:\Users\Lenovo\AppData\Local\Temp\vss-t04-20261118\`. The local `receipt.json` has exact commands, UTC start/end, exit codes and log hashes. `package-metadata.json`, `ghsa.json`, `osv.json`, `picomatch-metadata.log` and `picomatch-patch.log` preserve primary-source queries. These machine-specific raw logs are intentionally not committed. The following final replay was executed against the unchanged candidate source tree before its audit commit; the delivery report supplies the commit and subsequent head verification.

| Command | UTC interval 2026-11-18 | Exit | Result | Raw log SHA-256 |
|---|---|---|---|---|
| pnpm install --frozen-lockfile --registry=https://registry.npmjs.org | 03:51:22.5497143–03:51:23.1135596 | 0 | Frozen replay, already up to date | `3ECC5EF21C05EC3F1479F8AD7458017F56ED240F13AE51EB231C0D135A7C45B2` |
| pnpm typecheck | 03:51:23.1393535–03:51:24.2118183 | 0 | tsc --noEmit, strict, dependency declarations checked | `5A3973F79ED9BECD5F23C4FEFF467513814DE7EA381D75A4D2E339AA8B8EDCA9` |
| pnpm test | 03:51:24.2219081–03:51:25.3038073 | 0 | Vitest 1 file / 8 tests passed | `4BA7C039162238EC8B3D961978A326CC45408C6042BE982B70D4E1F0C74CDB34` |
| pnpm build | 03:51:25.3126904–03:51:26.1912215 | 0 | Vite production build, 16 modules, HTML/CSS/JS emitted | `0121E8412CE99CD583312F3972FA65E1A12FF1AE7B196B94FD7F3ACD91C99DC4` |
| pnpm browser | 03:51:26.1999660–03:51:29.7844429 | 0 | Installed headless Edge, 13 checkpoints, 3 SSE requests, 0 foreign requests, 0 page errors | `66598D5E73D88D9789761898EF18B9885EAD25806B7A0D07096E46EE6E8BC57E` |
| pnpm audit --json --registry=https://registry.npmjs.org | 03:51:29.7956968–03:51:31.0156778 | 1 | One unresolved high development dependency advisory | `C05C6FE0CD4132C10B818A59BE3E468B9F95DE251D3DB3650DC792C890A2AEA4` |

Vitest's eight assertions cover same-origin relative paths, four non-relative/cross-port target refusals, CRLF frame parsing, missing cursors and invalid synthetic payloads.

The real browser executes the built production bundle over temporary same-origin HTTP and checks:

1. Unauthenticated API request returns 401.
2. Tab/Enter operates pairing and focus proceeds to the stream button.
3. Process-memory bearer authorizes a request, synthetic wrong audience returns 403, and CSRF-protected write succeeds.
4. Missing CSRF, foreign/missing Origin, and wrong Host return 403 through direct synthetic transport checks.
5. Cross-port absolute API URL is refused before fetch; `redirect: error` prevents the foreign server receiving a request.
6. The first fetch/SSE event is committed while the HTTP stream is still live.
7. A split frame and a later live event produce accepted total 2 and cursor `g:2`.
8. Injected IndexedDB transaction abort after the state write is queued leaves both accepted state and cursor unchanged.
9. Reconnect uses committed `Last-Event-ID: g:2`, sends no `after`, applies `g:3`; an old-bound `g:0` response returns 410 without overwriting state.
10. A second same-origin tab has a different non-secret cache scope, no cached state and no bearer.
11. localStorage stays empty; sessionStorage holds only a non-secret tab UUID; IndexedDB holds only synthetic state and cursor. Reload loses the bearer while retaining the committed scope state.
12. 200% CSS zoom reflows without horizontal document overflow and keyboard activation remains usable.
13. No uncaught browser page errors.

## Dependency advisory and admission limitation

`pnpm audit` identifies [GHSA-fc5q-39xc-vjpf](https://github.com/advisories/GHSA-fc5q-39xc-vjpf), picomatch repeated-extglob ReDoS, severity high, through the development Vite/Vitest/tinyglobby/fdir graph. The exact selected transitive release is `picomatch 4.0.7`. React production dependencies are not in this advisory path. This is a development-tool exposure; it is not a demonstrated exploit against the production bundle.

The npm audit response describes affected `<=4.0.7` and a patched boundary `>=4.0.8`. Primary-source cross-checks resolve that misleading availability implication:

- [GitHub advisory API](https://api.github.com/advisories/GHSA-fc5q-39xc-vjpf), updated `2026-11-17T15:56:44Z`, reports affected `<= 4.0.7` and `first_patched_version: null`.
- [OSV](https://api.osv.dev/v1/vulns/GHSA-fc5q-39xc-vjpf) reports introduced `0`, last affected `4.0.7`.
- [Official npm metadata](https://registry.npmjs.org/picomatch) lists latest `4.0.7`; every listed published release is <=4.0.7. Exact `npm view picomatch@4.0.8 ... --registry=https://registry.npmjs.org` returned E404.
- Vite 8.3.8 and Vitest 5.1.0 both require picomatch `^4.0.7`, tinyglobby 0.2.17 requires `^4.0.4`, and fdir 6.5.0 accepts `^3 || ^4`. No released unaffected pin exists for these constraints at the recorded query time. Downgrading picomatch also stays inside the affected primary-source range.

The fixture keeps the observed lock and visible failing audit. It does not suppress or falsely clear the finding, install an unpublished patch, or replace the requested stable Vite/Vitest toolchain without review. Security-clean admission is `blocked` pending an available verified fix or a separately recorded risk decision. Compatibility execution remains `validation`. The bounded fixture uses only fixed repository-owned paths and synthetic inputs; it accepts no attacker-selected glob patterns. This bound does not determine production exploitability or substitute for dependency remediation.

## Limits and follow-up

Not executed: remote Windows CI on this head; a second Windows machine; native browser chrome 200% zoom (the automated check uses CSS zoom); screen-reader/WCAG audit; other browsers; full SSE grammar, persisted server replay, generation reset/snapshot recovery, or production bootstrap/launcher/audience authentication; actual Dashboard routes, DDP-03 service integration, ten-page/API/error-state acceptance, performance/load, packaging/Tauri runtime, or a full security scan. These are outside this compatibility fixture and remain with their owning tasks.

The synthetic pair route deliberately lacks a trusted Windows bootstrap because this fixture is not the approved production authentication mechanism. The wrong-audience endpoint is an explicit fixture refusal, not validation of real credential claims. The parser supports only one JSON data line per SSE frame, and the transaction abort is deliberate injection rather than OS crash simulation. Separate tabs are opened independently; duplicate-tab sessionStorage cloning is not tested. This audit creates reproducible compatibility evidence without claiming those production properties.

Changed files: `.gitignore`, `package.json`, `pnpm-lock.yaml`, `tsconfig.json`, `index.html`, `src/protocol.ts`, `src/protocol.test.ts`, `src/main.tsx`, `src/style.css`, `browser.mjs`, and this README. Local commit reference is provided with delivery; no PR is created by this task. Independent G01/G04 review, the advisory disposition, and later same-head Windows CI/production integration are follow-up requirements before broader acceptance.
