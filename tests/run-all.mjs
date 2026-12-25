// Builds the plugin and runs every test: the same as `node tests/run.mjs full`.
process.argv.splice(2, 0, "full");
await import("./run.mjs");
