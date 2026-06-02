> [!IMPORTANT]
> Project superseded by https://github.com/solana-foundation/pay

<div align="center">
  <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/txtx/moneymq/main/docs/assets/moneymq-github-hero-dark.png">
      <source media="(prefers-color-scheme: light)" srcset="https://raw.githubusercontent.com/txtx/moneymq/main/docs/assets/moneymq-github-hero-light.png">
      <img alt="MoneyMQ — Open Payment Engine for Stablecoins" style="max-width: 60%;">
  </picture>

  <h3>The local-first, open-source payment engine for stablecoins</h3>
  <p><em>Think of it as Stripe, but for stablecoins — declarative, self-hosted, and yield-bearing.</em></p>

  <p>
    <a href="https://github.com/txtx/moneymq/actions"><img src="https://img.shields.io/github/actions/workflow/status/txtx/moneymq/ci.yml?branch=main&style=flat-square&label=CI" alt="CI"></a>
    <a href="https://github.com/txtx/moneymq/releases"><img src="https://img.shields.io/github/v/release/txtx/moneymq?style=flat-square&label=release" alt="Release"></a>
    <a href="https://crates.io/crates/moneymq"><img src="https://img.shields.io/crates/v/moneymq?style=flat-square" alt="Crates.io"></a>
    <a href="https://github.com/txtx/moneymq/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue?style=flat-square" alt="License"></a>
    <a href="https://discord.gg/rqXmWsn2ja"><img src="https://img.shields.io/discord/1234567890?style=flat-square&label=Discord&color=5865F2" alt="Discord"></a>
  </p>
</div>

---

Build, test, and deploy stablecoin payments right from your laptop. Define invoices, subscriptions, and pay-per-API billing as declarative YAML — then deploy anywhere. Open-source, portable, and x402-ready.

## Key Features

- **Local-first sandbox** — Spin up your entire payment stack locally (products, prices, billing rules, test accounts) without touching external APIs. Billing is code.
- **Native x402 support** — Test, iterate, and deploy x402 payment-gated API endpoints in minutes with an auto-provisioned local sandbox.
- **MCP embedded, agent-ready** — Built-in MCP runtime connects AI agents directly to your payment stack for autonomous payment strategy design and testing.
- **Embedded yield** *(coming soon)* — Idle stablecoin liquidity is automatically routed to yield strategies. Your cashflow earns by default.
- **Stripe-compatible import** — Import existing products, prices, and plans from Stripe. Migrate incrementally.

## MoneyMQ in action

<a href="https://www.youtube.com/playlist?list=PL0FMgRjJMRzPXNmWJsnOzpoPTPMuSlL2j">
  <picture>
    <source srcset="https://raw.githubusercontent.com/txtx/moneymq/main/docs/assets/youtube.png">
    <img alt="MoneyMQ 101 series" style="max-width: 100%;">
  </picture>
</a>

## Installation

**Homebrew (macOS)**
```console
brew install txtx/taps/moneymq
```

**From source**
```console
git clone https://github.com/txtx/moneymq.git && cd moneymq
cargo moneymq-install
```

**Docker**
```console
docker run moneymq/moneymq --version
```

Verify: `moneymq --version`

## Getting Started

```console
# Start a local payment sandbox
moneymq sandbox
```

From there, you can:
- Define products, prices, and plans locally (or import from Stripe)
- Simulate checkout sessions and API metering
- Test x402-gated endpoints before going live

## Architecture

MoneyMQ is a Rust workspace organized into focused crates:

| Crate | Description |
|---|---|
| [`crates/cli`](crates/cli) | Command-line interface |
| [`crates/core`](crates/core) | Core payment logic and API endpoints |
| [`crates/mcp`](crates/mcp) | Embedded MCP server runtime |
| [`crates/sdk`](crates/sdk) | SDK for integrations |
| [`crates/stream`](crates/stream) | Event streaming |
| [`crates/studio`](crates/studio) | Studio UI |
| [`crates/types`](crates/types) | Shared type definitions |
| [`crates/drivers/stripe`](crates/drivers/stripe) | Stripe driver |
| [`crates/drivers/kit`](crates/drivers/kit) | Driver toolkit |

**Examples:** [`examples/surfpool`](examples/surfpool) · [`examples/x402`](examples/x402) · [`examples/agent-buyer`](examples/agent-buyer) · [`examples/agent-seller`](examples/agent-seller)

## Community

- **Discord** — [Join the conversation](https://discord.gg/rqXmWsn2ja)
- **X / Twitter** — [Release updates](https://x.com/txtx_sol)
- **Issues** — [Help wanted](https://github.com/txtx/moneymq/issues?q=is%3Aissue+state%3Aopen+label%3A%22help+wanted%22)

## Contributing

We welcome contributions of all kinds. Here's how to get started:

1. Check out issues labeled [`good first issue`](https://github.com/txtx/moneymq/issues?q=is%3Aissue+state%3Aopen+label%3A%22good+first+issue%22) or [`help wanted`](https://github.com/txtx/moneymq/issues?q=is%3Aissue+state%3Aopen+label%3A%22help+wanted%22)
2. Fork the repo, create a branch, and open a pull request
3. Join [Discord](https://discord.gg/rqXmWsn2ja) for questions and discussion

Please read our [Code of Conduct](CODE_OF_CONDUCT.md) before contributing.

## Security

MoneyMQ handles payment logic — security is a first-class concern.

If you discover a security vulnerability, please report it responsibly via [security@txtx.io](mailto:security@txtx.io). **Do not open a public issue for security vulnerabilities.**

## License

MoneyMQ is licensed under the [Apache License 2.0](LICENSE).
