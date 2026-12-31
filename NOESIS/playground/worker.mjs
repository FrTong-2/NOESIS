import {execute} from "./engine.mjs";
let engine;
self.onmessage = async ({data}) => {
  try {
    engine ??= fetch("./noesis.wasm").then(response => {
      if (!response.ok) throw Error("Cannot load NOESIS (" + response.status + ")");
      return response.arrayBuffer();
    }).then(bytes => WebAssembly.compile(bytes));
    const result = execute(await engine, data.code, data.args, data.optimize);
    postMessage(result);
  } catch (err) {
    engine = undefined;
    postMessage({error: err.message});
  }
};
