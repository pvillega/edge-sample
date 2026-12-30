# Edge Sample

A small Cloudflare Worker, written in May 2019, that fits a simple linear regression to data posted to it and returns predictions. The maths is Rust, compiled to WebAssembly (WASM) with [wasm-pack](https://github.com/wasm-bindgen/wasm-pack); a short JavaScript handler receives the HTTP request and calls into it.

It accompanies the blog post [WebAssembly, Rust, and Edge Computing](https://perevillega.com/posts/2019-05-07-webassembly-rust-edge-computing/) (7 May 2019), which covers the wider context of Workers compared with AWS Lambda. The repository is archived and kept as a record of what Rust on Workers looked like in 2019. **The build instructions are from 2019 and no longer work as written**; see [Building it in 2019](#building-it-in-2019).

## What it does

Send a POST request with training points and the `x` values you want predictions for:

```json
{
  "input": [{"x": 1, "y": 1}, {"x": 2, "y": 2}],
  "predict": [1, 2]
}
```

The Worker fits the line `y = intercept + coeficient * x` by least squares (the covariance of `x` and `y` divided by the variance of `x`) and answers with JSON:

```json
{"coeficient":1,"intercept":0,"accuracy":0,"y_predictions":[1,2]}
```

| Field | Meaning |
| --- | --- |
| `coeficient` | Slope of the fitted line. The field name keeps its original spelling. |
| `intercept` | Value of `y` where the line crosses `x = 0`. |
| `accuracy` | Root mean squared error of the fit on the training points, in the units of `y`. Lower is better, and 0 means every point lies on the line. |
| `y_predictions` | Predicted `y` for each value in `predict`, in the same order. |

The Rust code works in 32-bit floats, so results carry about seven significant digits. A body that is not JSON, or lacks `input` or `predict`, gets status 404 with the JavaScript error text. Input with fewer than two distinct `x` values has zero variance, and every number in the response comes back as `null`.

## How the Rust code reaches Workers

Two machines are involved: the developer's, which builds and uploads, and Cloudflare's edge, which runs the Worker.

On the developer's machine:

1. `wrangler build` runs `wasm-pack build --target no-modules`. Wrangler was then version 0.1, written in Rust. wasm-pack compiles the crate for `wasm32-unknown-unknown` and runs wasm-bindgen, which emits the `.wasm` binary and a JavaScript glue file that defines a global `wasm_bindgen` function.
2. `wrangler preview` or `wrangler publish` concatenates that glue with [`worker/worker.js`](worker/worker.js) into `worker/generated/script.js` and uploads it together with the `.wasm` file. [`worker/metadata_wasm.json`](worker/metadata_wasm.json) tells Cloudflare to hand the `.wasm` file to the script as a compiled `WebAssembly.Module` in a global named `wasm`.

On Cloudflare's edge, for each request, in a V8 isolate in the data centre nearest the caller:

3. `worker.js` handles the `fetch` event. It instantiates the module with `wasm_bindgen(wasm)`, parses the body, and splits `input` into separate `x` and `y` arrays.
4. The wasm-bindgen glue copies the three arrays into WASM memory, where Rust receives them as `Box<[f32]>`. `linear_regression` in [`src/lib.rs`](src/lib.rs) fits the model with the `linreg` and `math` modules and computes the predictions.
5. In 2019 wasm-bindgen had no simple way to return a struct holding a `Vec` to JavaScript, so `lib.rs` converts the result with serde (`JsValue::from_serde`). `worker.js` turns that object into the JSON response.

The code splits along the same line:

| Path | Role |
| --- | --- |
| [`src/lib.rs`](src/lib.rs) | The `#[wasm_bindgen]` entry point and the response type. The only Rust file that knows about WASM. |
| [`src/linreg`](src/linreg), [`src/math`](src/math) | Mean, variance, covariance, fit, predict and error. Plain Rust taken from [this blog post](https://web.archive.org/web/20241116065303/https://www.cheesyprogrammer.com/2018/12/13/simple-linear-regression-from-scratch-in-rust/), with no WASM-specific code. |
| [`worker/worker.js`](worker/worker.js) | HTTP handling in JavaScript. |
| [`worker/metadata_wasm.json`](worker/metadata_wasm.json) | Binds the uploaded `.wasm` file to the global `wasm`. |
| `src/utils.rs`, `tests/web.rs`, `.travis.yml` | Left over from Cloudflare's [rustwasm-worker-template](https://github.com/cloudflare/rustwasm-worker-template), which `wrangler generate` used. See [Known issues](#known-issues). |

## Why Rust and WASM instead of plain JavaScript

In 2019 Workers ran JavaScript, or WebAssembly loaded from JavaScript, under a strict CPU budget per request: 5 ms on the free plan and 50 ms on paid plans. The blog post gives two reasons for writing the logic in Rust:

- Compiled code should get more computation out of that budget than JavaScript.
- WebAssembly looked like a "write once, run anywhere" target, so existing Rust code could run at the edge, and the project was a chance to evaluate the stack.

The code bears out the second reason. The `linreg` and `math` modules were copied in as ordinary Rust and compile to WASM unchanged; only `lib.rs` needed WASM-aware types.

The code never tested the first reason. The repository has no JavaScript version or benchmark to compare against, and the "under 5 ms" note below times the whole request. The regression itself is a few passes over the input, around a thousand floating-point operations for the 150-point example, which V8 runs in microseconds as plain JavaScript. Each request also pays costs a JavaScript version would not: `worker.js` creates a new WebAssembly instance on every request, the arrays are copied into WASM memory, and the result goes through serde, a JSON string and `JSON.parse` before `worker.js` serialises it again. For a workload this small, the WASM version is probably no faster than plain JavaScript and may be slower. Rust pays off on Workers when the computation outweighs the cost of crossing between JavaScript and WASM, or when you want to reuse an existing Rust codebase. Read this sample as a test of the toolchain, not as a performance win.

## What has changed since 2019

The project stays as it was in 2019. If you build something similar today:

- Wrangler is now a JavaScript CLI that you run with `npx wrangler`. The Rust Wrangler used here became [wrangler-legacy](https://github.com/cloudflare/wrangler-legacy) and is deprecated; `cargo install wrangler` still installs its final 1.x release.
- [workers-rs](https://github.com/cloudflare/workers-rs) (the `worker` crate) lets you write the whole Worker in Rust, including the request handler, with `#[event(fetch)]`. Its `worker-build` tool generates the JavaScript shim that `worker.js` and `metadata_wasm.json` provide by hand here. Start with `cargo generate cloudflare/workers-rs`, then `npx wrangler dev` and `npx wrangler deploy`. See [Cloudflare's Rust guide](https://developers.cloudflare.com/workers/languages/rust/).
- Workers now use ES modules and can import `.wasm` files directly. The `addEventListener('fetch', …)` format and the upload metadata file used here are legacy.
- CPU limits are much looser: 10 ms per request on the free plan, and 30 seconds by default, up to 5 minutes, on paid plans ([limits](https://developers.cloudflare.com/workers/platform/limits/)).
- In wasm-bindgen, `JsValue::from_serde` is deprecated in favour of the `serde-wasm-bindgen` crate, and `wee_alloc` is no longer maintained.

## Building it in 2019

These steps worked in May 2019 and **no longer work as written**. The pinned `Cargo.lock` uses wasm-bindgen 0.2.43, which current Rust refuses to compile, and the Wrangler commands below belong to the pre-1.0 Rust CLI.

Requirements, as of 2019:

- Install [wasm-pack](https://wasm-bindgen.github.io/wasm-pack/installer/).
- Install Wrangler with `cargo install wrangler` (obsolete; see above).

Commands, as of 2019:

- Build: `wrangler build`
- Preview in Chrome: `wrangler preview`
- Preview with a request body: `wrangler preview post '{"input":[{"x":1,"y":1},{"x":2,"y":2}],"predict":[1,2]}'`
- Run tests: `wasm-pack test --node`
- Test in headless Safari: `wasm-pack test --headless --safari`

The template also included [`wasm-bindgen`](https://github.com/wasm-bindgen/wasm-bindgen) for communication between WebAssembly and JavaScript, [`console_error_panic_hook`](https://github.com/rustwasm/console_error_panic_hook) for logging Rust panics to the console, and [`wee_alloc`](https://github.com/rustwasm/wee_alloc), a small allocator that is declared but turned off by default.

## Known issues

These were in the code in 2019 and are left as they were:

- The `assert_delta!` macro in `src/math/macros.rs` never fails for real numbers, because `x - y < d || y - x < d` is always true. The `linreg` unit tests therefore pass whatever the result. The results are right, as the larger example below reproduces exactly, but those tests would not catch a mistake. The `math` tests use `assert_eq!` and do check their values.
- `tests/web.rs` does not compile: `extern crate edge-sample;` uses a dash, which Rust does not allow in a crate name. It holds only the template's placeholder test.
- `.travis.yml` is the template's own CI configuration and tests generating a project from the template, not this crate.
- `pulldown-cmark` is an unused dependency left from Cloudflare's Markdown tutorial, and `set_panic_hook` is never called, so a Rust panic reaches the caller as a bare `unreachable` error.

## Example with more data

This larger request posts 150 points, the sepal length (`x`) and sepal width (`y`) of the flowers in the [Iris dataset](https://en.wikipedia.org/wiki/Iris_flower_data_set), and asks for predictions at 4.5 and 6.5. In 2019 it ran in under 5 ms on Workers, inside the free plan's limit at the time.

Request, as a 2019 Wrangler command:

```sh
wrangler preview post '{"input":[{"x":5.1,"y":3.5},{"x":4.9,"y":3.0},{"x":4.7,"y":3.2},{"x":4.6,"y":3.1},{"x":5.0,"y":3.6},{"x":5.4,"y":3.9},{"x":4.6,"y":3.4},{"x":5.0,"y":3.4},{"x":4.4,"y":2.9},{"x":4.9,"y":3.1},{"x":5.4,"y":3.7},{"x":4.8,"y":3.4},{"x":4.8,"y":3.0},{"x":4.3,"y":3.0},{"x":5.8,"y":4.0},{"x":5.7,"y":4.4},{"x":5.4,"y":3.9},{"x":5.1,"y":3.5},{"x":5.7,"y":3.8},{"x":5.1,"y":3.8},{"x":5.4,"y":3.4},{"x":5.1,"y":3.7},{"x":4.6,"y":3.6},{"x":5.1,"y":3.3},{"x":4.8,"y":3.4},{"x":5.0,"y":3.0},{"x":5.0,"y":3.4},{"x":5.2,"y":3.5},{"x":5.2,"y":3.4},{"x":4.7,"y":3.2},{"x":4.8,"y":3.1},{"x":5.4,"y":3.4},{"x":5.2,"y":4.1},{"x":5.5,"y":4.2},{"x":4.9,"y":3.1},{"x":5.0,"y":3.2},{"x":5.5,"y":3.5},{"x":4.9,"y":3.1},{"x":4.4,"y":3.0},{"x":5.1,"y":3.4},{"x":5.0,"y":3.5},{"x":4.5,"y":2.3},{"x":4.4,"y":3.2},{"x":5.0,"y":3.5},{"x":5.1,"y":3.8},{"x":4.8,"y":3.0},{"x":5.1,"y":3.8},{"x":4.6,"y":3.2},{"x":5.3,"y":3.7},{"x":5.0,"y":3.3},{"x":7.0,"y":3.2},{"x":6.4,"y":3.2},{"x":6.9,"y":3.1},{"x":5.5,"y":2.3},{"x":6.5,"y":2.8},{"x":5.7,"y":2.8},{"x":6.3,"y":3.3},{"x":4.9,"y":2.4},{"x":6.6,"y":2.9},{"x":5.2,"y":2.7},{"x":5.0,"y":2.0},{"x":5.9,"y":3.0},{"x":6.0,"y":2.2},{"x":6.1,"y":2.9},{"x":5.6,"y":2.9},{"x":6.7,"y":3.1},{"x":5.6,"y":3.0},{"x":5.8,"y":2.7},{"x":6.2,"y":2.2},{"x":5.6,"y":2.5},{"x":5.9,"y":3.2},{"x":6.1,"y":2.8},{"x":6.3,"y":2.5},{"x":6.1,"y":2.8},{"x":6.4,"y":2.9},{"x":6.6,"y":3.0},{"x":6.8,"y":2.8},{"x":6.7,"y":3.0},{"x":6.0,"y":2.9},{"x":5.7,"y":2.6},{"x":5.5,"y":2.4},{"x":5.5,"y":2.4},{"x":5.8,"y":2.7},{"x":6.0,"y":2.7},{"x":5.4,"y":3.0},{"x":6.0,"y":3.4},{"x":6.7,"y":3.1},{"x":6.3,"y":2.3},{"x":5.6,"y":3.0},{"x":5.5,"y":2.5},{"x":5.5,"y":2.6},{"x":6.1,"y":3.0},{"x":5.8,"y":2.6},{"x":5.0,"y":2.3},{"x":5.6,"y":2.7},{"x":5.7,"y":3.0},{"x":5.7,"y":2.9},{"x":6.2,"y":2.9},{"x":5.1,"y":2.5},{"x":5.7,"y":2.8},{"x":6.3,"y":3.3},{"x":5.8,"y":2.7},{"x":7.1,"y":3.0},{"x":6.3,"y":2.9},{"x":6.5,"y":3.0},{"x":7.6,"y":3.0},{"x":4.9,"y":2.5},{"x":7.3,"y":2.9},{"x":6.7,"y":2.5},{"x":7.2,"y":3.6},{"x":6.5,"y":3.2},{"x":6.4,"y":2.7},{"x":6.8,"y":3.0},{"x":5.7,"y":2.5},{"x":5.8,"y":2.8},{"x":6.4,"y":3.2},{"x":6.5,"y":3.0},{"x":7.7,"y":3.8},{"x":7.7,"y":2.6},{"x":6.0,"y":2.2},{"x":6.9,"y":3.2},{"x":5.6,"y":2.8},{"x":7.7,"y":2.8},{"x":6.3,"y":2.7},{"x":6.7,"y":3.3},{"x":7.2,"y":3.2},{"x":6.2,"y":2.8},{"x":6.1,"y":3.0},{"x":6.4,"y":2.8},{"x":7.2,"y":3.0},{"x":7.4,"y":2.8},{"x":7.9,"y":3.8},{"x":6.4,"y":2.8},{"x":6.3,"y":2.8},{"x":6.1,"y":2.6},{"x":7.7,"y":3.0},{"x":6.3,"y":3.4},{"x":6.4,"y":3.1},{"x":6.0,"y":3.0},{"x":6.9,"y":3.1},{"x":6.7,"y":3.1},{"x":6.9,"y":3.1},{"x":5.8,"y":2.7},{"x":6.8,"y":3.2},{"x":6.7,"y":3.3},{"x":6.7,"y":3.0},{"x":6.3,"y":2.5},{"x":6.5,"y":3.0},{"x":6.2,"y":3.4},{"x":5.9,"y":3.0}],"predict":[4.5,6.5]}'
```

Response:

```json
{"coeficient":-0.057268277,"intercept":3.3886375,"accuracy":0.42955422,"y_predictions":[3.1309304,3.0163937]}
```

## Credits and license

The linear regression code comes from [Simple linear regression from scratch in Rust](https://web.archive.org/web/20241116065303/https://www.cheesyprogrammer.com/2018/12/13/simple-linear-regression-from-scratch-in-rust/), archived because the original site is offline. The project skeleton comes from Cloudflare's [rustwasm-worker-template](https://github.com/cloudflare/rustwasm-worker-template).

This code is open source software licensed under the Apache 2.0 License.
