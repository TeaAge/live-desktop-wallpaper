// Runs a Rust test binary compiled for wasm32-wasip1 under Node's WASI.
// Lets you run `windmill-core` unit tests on machines without a native linker:
//   cargo test -p windmill-core --release --target wasm32-wasip1 --no-run
//   node tools/run-wasi-tests.mjs <path-to-test.wasm>
import { readFileSync } from 'node:fs';
import { WASI } from 'node:wasi';
import process from 'node:process';

const file = process.argv[2];
if (!file) {
  console.error('usage: node tools/run-wasi-tests.mjs <test.wasm> [test args]');
  process.exit(2);
}
const wasi = new WASI({ version: 'preview1', args: ['test', '--test-threads=1', ...process.argv.slice(3)], env: {}, returnOnExit: true });
const module = await WebAssembly.compile(readFileSync(file));
const instance = await WebAssembly.instantiate(module, wasi.getImportObject());
process.exitCode = wasi.start(instance);
