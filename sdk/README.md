# Trackit Extension SDK v1

An extension is either a directory used in Developer Mode or a ZIP archive
renamed to `.trackit-extension`.

```text
my-extension.trackit-extension
├── manifest.json
└── commands
    └── hello.js
```

`manifest.json`:

```json
{
  "$schema": "../sdk/manifest.schema.json",
  "manifestVersion": 1,
  "id": "dev.example.hello",
  "name": "Hello Trackit",
  "version": "1.0.0",
  "minTrackitVersion": "0.1.0",
  "permissions": [],
  "commands": [{
    "id": "hello",
    "title": "Say hello",
    "description": "A minimal local extension",
    "keywords": ["example"],
    "icon": "H",
    "handler": "commands/hello.js"
  }]
}
```

`commands/hello.js`:

```js
function run(input) {
  return { message: "Hello from a restricted QuickJS extension", input };
}
```

Handlers have no DOM, Node.js, filesystem, network, process, clipboard, or
environment access. Memory is capped by the host, handlers are confined to
their bundle directory, and all declared permissions begin revoked.

## About `permissions`

The `permissions` array is **reserved and not yet enforceable**. The QuickJS
runtime an extension handler executes in has no host bindings at all — there is
no capability for a permission to gate. Trackit does validate that the names you
declare are known, and requires each to be granted before it will run your
handler, but granting one currently unlocks nothing extra.

Declare what your extension will eventually need, and treat it as forward
compatibility rather than as a live capability request. Until host adapters
exist, compose native actions in Workflow Studio, where dangerous blocks are
gated by per-workflow capability grants the user controls.
