---
workspace: moneymq

layouts:
  panes:
    - type: claude
      color: gray
      skills: ["*"]

    - type: custom
      name: shell
      notes:
        - "Free shell for commands"
        - "$ cargo build"
        - "$ cargo test"

    - type: custom
      name: sandbox
      command: "moneymq sandbox"
      color: green

  grids:
    default:
      type: tmux
      claude:
        col: 0
        row: 0
        width: 50
      shell:
        col: 1
        row: 0
        height: 40
      sandbox:
        col: 1
        row: 1
        height: 60

    # Two-column layout without sandbox
    dev:
      type: tmux
      claude:
        col: 0
        row: 0
      shell:
        col: 1
        row: 0
        color: yellow
---

# moneymq

Open payment engine for stablecoins. Build, test and deploy stablecoin payments right from your laptop.

## Overview

MoneyMQ is a Rust-based payment engine that enables:
- Local payment stack development with product catalogs and billing rules
- Native x402 protocol support for payment-gated API endpoints
- Embedded MCP runtime for AI agent integration
- Yield strategies for idle stablecoin liquidity

## Getting Started

```bash
# Start local payment environment
moneymq sandbox

# Build from source
cargo build

# Run tests
cargo test
```

## Architecture

Rust workspace with multiple crates:
- `crates/cli` - Command-line interface (default member)
- `crates/core` - Core payment logic and API endpoints
- `crates/mcp` - MCP server integration
- `crates/sdk` - SDK for integrations
- `crates/drivers/stripe` - Stripe driver
- `crates/drivers/kit` - Driver kit

TypeScript examples in `examples/`:
- `examples/surfpool` - Surfpool integration example
- `examples/x402` - x402 protocol example
- `examples/agent-buyer` - Agent buyer demo
- `examples/agent-seller` - Agent seller demo

## Key Files

- `Cargo.toml` - Workspace configuration
- `crates/cli/src/` - CLI implementation
- `crates/core/src/api/` - API endpoints
- `examples/*/moneymq.yaml` - Example configurations
